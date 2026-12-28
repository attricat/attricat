use super::{
    AppState, RequestTiming,
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::http::openapi::JsonResponse;
use crate::{
    constants::{DEFAULT_PAGE_SIZE, DEFAULT_PREVIEW_RELATIONSHIP_ITEMS},
    model::{
        RecordIdentity, RecordPreviewPage, RecordPreviewResponse,
        RelationshipTreeFacetChildrenRequest, RelationshipTreeFacetChildrenResponse,
        ResolvedRecordPreviewResponse, SearchRecordsRequest, SystemTagFacetRequest,
        SystemTagFacetResponse,
    },
    repository::{
        DEFAULT_SYSTEM_TAG_FACET_LIMIT, MAX_LOADED_FILTER_MATCHES, MAX_SEARCH_FILTERS,
        MAX_SYSTEM_TAG_FACET_LIMIT, RecordMatching, RelationshipFacetHop, ResolvedRecordFilters,
        SearchPageRequest, SearchPhase, SearchScopeError, SearchScopeRequest, valid_connection_key,
    },
};
use attricat_domain::permissions::Permission;
use attricat_domain::states::ExportStatus;
use attricat_domain::value_type::ValueType;
use attricat_validation::predicate::MAX_TAG_LENGTH;
use attricat_validation::saved_search;
use axum::{
    Json,
    extract::{Extension, State},
    response::IntoResponse,
};
use serde::Deserialize;
use std::time::Instant;
use tracing::Instrument;
use uuid::Uuid;

/// How many items `field` asks for: at most `max`, which the deployment sets,
/// and `default` or the most it allows when the request does not say.
fn page_limit(
    field: &str,
    requested: Option<u32>,
    default: u32,
    max: u32,
) -> Result<u32, ApiError> {
    let limit = requested.unwrap_or(default.min(max));
    if limit == 0 || limit > max {
        return Err(ApiError::invalid_input(format!(
            "{field} must be between 1 and {max}"
        )));
    }
    Ok(limit)
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewQuery {
    relationship_depth: Option<u8>,
    relationship_limit: Option<u32>,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ResolvedPreviewQuery {
    context_id: Uuid,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct HierarchyQuery {
    context_id: Uuid,
    field: String,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListPreviewsQuery {
    blueprint: String,
    related_from: Uuid,
    relationship: String,
    limit: Option<u32>,
    cursor: Option<Uuid>,
}
pub(super) async fn get_preview(
    State(state): State<AppState>,
    principal: super::auth::AuthenticatedPrincipal,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PreviewQuery>,
) -> Result<Json<RecordPreviewResponse>, ApiError> {
    let depth = query.relationship_depth.unwrap_or(1);
    let limit = page_limit(
        "relationship_limit",
        query.relationship_limit,
        DEFAULT_PREVIEW_RELATIONSHIP_ITEMS,
        state.max_preview_relationship_items,
    )?;
    if depth > state.max_preview_relationship_depth {
        return Err(ApiError::invalid_input(format!(
            "relationship_depth must not exceed {}",
            state.max_preview_relationship_depth
        )));
    }
    let (record, context) = repository
        .with_authorization_actor(principal.actor())
        .preview(record_id, depth, limit.into())
        .await?
        .ok_or_else(|| ApiError::not_found("record"))?;
    Ok(Json(RecordPreviewResponse {
        record: RecordIdentity {
            id: record.id,
            blueprint_id: record.blueprint_id,
            blueprint_version: record.blueprint_version,
            is_sample: record.is_sample,
        },
        context,
    }))
}
pub(super) async fn get_record_hierarchy(
    State(state): State<AppState>,
    principal: super::auth::AuthenticatedPrincipal,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<HierarchyQuery>,
) -> Result<Json<crate::model::RecordHierarchyResponse>, ApiError> {
    repository
        .with_authorization_actor(principal.actor())
        .hierarchy(
            record_id,
            query.context_id,
            &query.field,
            state.max_preview_relationship_depth,
        )
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("record"))
}
pub(super) async fn get_resolved_preview(
    principal: super::auth::AuthenticatedPrincipal,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<ResolvedPreviewQuery>,
) -> Result<Json<ResolvedRecordPreviewResponse>, ApiError> {
    repository
        .with_authorization_actor(principal.actor())
        .resolved_preview(record_id, query.context_id, 1)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("record"))
}
pub(super) async fn list_previews(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    principal: super::auth::AuthenticatedPrincipal,
    ApiQuery(query): ApiQuery<ListPreviewsQuery>,
) -> Result<Json<RecordPreviewPage>, ApiError> {
    // Labels show linked records' values only to readers of those records.
    let repository = repository.with_authorization_actor(principal.actor());
    let limit = page_limit(
        "limit",
        query.limit,
        DEFAULT_PAGE_SIZE,
        state.max_record_page_size,
    )?;
    Ok(Json(
        repository
            .list_previews(
                &query.blueprint,
                query.related_from,
                &query.relationship,
                limit.into(),
                query.cursor,
            )
            .await?,
    ))
}
pub(super) async fn search_record_previews(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    principal: super::auth::AuthenticatedPrincipal,
    workspace: super::auth::ActiveWorkspace,
    Extension(timing): Extension<RequestTiming>,
    ApiJson(input): ApiJson<SearchRecordsRequest>,
) -> Result<JsonResponse<crate::model::RecordSearchResponse>, ApiError> {
    let response = search_records(&state, repository, principal, workspace, &timing, input).await?;
    let serialization_started = Instant::now();
    let response = Json(response).into_response();
    timing.record("serialize", serialization_started);
    Ok(JsonResponse::new(response))
}

/// Records one step of [`searched_record_ids`] finds. Every step resolves the
/// search again, so pages of the size clients get would spend most of a large
/// search on that.
const SEARCHED_IDS_PAGE_SIZE: u32 = 1_000;

/// Every record a search finds, in its order, or `None` past `max`.
pub(super) async fn searched_record_ids(
    state: &AppState,
    repository: crate::repository::AttricatRepository,
    principal: super::auth::AuthenticatedPrincipal,
    workspace: super::auth::ActiveWorkspace,
    timing: &RequestTiming,
    input: SearchRecordsRequest,
    max: usize,
) -> Result<Option<Vec<uuid::Uuid>>, ApiError> {
    let mut ids = Vec::new();
    let mut cursor = None;
    loop {
        let page = SearchRecordsRequest {
            include_total: false,
            include_blueprint: false,
            include_previews: false,
            page: crate::model::SearchPage {
                size: Some(SEARCHED_IDS_PAGE_SIZE),
                cursor: cursor.take(),
            },
            ..input.clone()
        };
        let response = search_records_page(
            state,
            repository.clone(),
            principal,
            workspace,
            timing,
            page,
            SEARCHED_IDS_PAGE_SIZE,
        )
        .await?;
        ids.extend(response.items.iter().map(|item| item.id));
        if ids.len() > max {
            return Ok(None);
        }
        match response.next_cursor {
            Some(next) => cursor = Some(next),
            None => return Ok(Some(ids)),
        }
    }
}

/// One page of a record search, as `POST /records/search` answers it.
pub(super) async fn search_records(
    state: &AppState,
    repository: crate::repository::AttricatRepository,
    principal: super::auth::AuthenticatedPrincipal,
    workspace: super::auth::ActiveWorkspace,
    timing: &RequestTiming,
    input: SearchRecordsRequest,
) -> Result<crate::model::RecordSearchResponse, ApiError> {
    let max_page_size = state.max_record_page_size;
    search_records_page(
        state,
        repository,
        principal,
        workspace,
        timing,
        input,
        max_page_size,
    )
    .await
}

/// [`search_records`] with pages of up to `max_page_size` records.
async fn search_records_page(
    state: &AppState,
    repository: crate::repository::AttricatRepository,
    principal: super::auth::AuthenticatedPrincipal,
    workspace: super::auth::ActiveWorkspace,
    timing: &RequestTiming,
    input: SearchRecordsRequest,
    max_page_size: u32,
) -> Result<crate::model::RecordSearchResponse, ApiError> {
    let caller = principal.0;
    let code = &input.blueprint.code;
    // Each filter and facet resolves with its own queries, so bound them all;
    // the search scope bounds the attribute and relationship filters.
    if input.relationship_tree_facets.len() > MAX_SEARCH_FILTERS {
        return Err(ApiError::invalid_input(format!(
            "relationship_tree_facets must contain at most {MAX_SEARCH_FILTERS} items"
        )));
    }
    let limit = page_limit(
        "page.size",
        input.page.size,
        DEFAULT_PAGE_SIZE,
        max_page_size,
    )?;
    // The export status filter is a predicate of the page query, so it never
    // materializes the records it matches.
    if let Some(export) = &input.export_status {
        if ExportStatus::parse(&export.status).is_none() {
            return Err(ApiError::invalid_input("unknown export status".to_owned()));
        }
        if export
            .connection
            .as_deref()
            .is_some_and(|connection| !valid_connection_key(connection))
        {
            return Err(ApiError::invalid_input("invalid connection key".to_owned()));
        }
    }
    // Export status is data health: only principals who may read it filter by it.
    if input.export_status.is_some() {
        principal
            .require_workspace_permission(
                &state.repository,
                workspace.0,
                Permission::DataHealthRead,
            )
            .await?;
    }
    // Findings belong to rules: only principals who may read rules filter by
    // them.
    if input.data_quality.is_some()
        && !state
            .repository
            .principal_may(
                principal.actor(),
                workspace.0,
                Permission::RulesRead,
                None,
                None,
            )
            .await?
    {
        return Err(ApiError::data_quality_filter_forbidden(
            Permission::RulesRead.as_str(),
        ));
    }
    // Label-path matching of plain terms and the page's table cells both see
    // only the related records the caller may read.
    let repository = repository.with_authorization_actor(principal.actor());
    let candidate_started = Instant::now();
    let mut scope = repository
        .resolve_search_scope(SearchScopeRequest {
            blueprint: &input.blueprint,
            query: input.query.as_deref(),
            filters: &input.filters,
            relationship_filters: &input.relationship_filters,
            context_code: input
                .context_code
                .as_deref()
                .unwrap_or(super::DEFAULT_CONTEXT_CODE),
            actor: caller,
        })
        .await
        .map_err(search_scope_error)?;
    for facet in input.relationship_tree_facets {
        let (targets, source_path) = resolve_tree_facet_target(
            &repository,
            &scope.search_blueprint,
            &scope.current,
            facet.source_relationship_field.as_deref(),
            facet.hierarchy_field.as_deref(),
            "relationship_tree_facets.",
        )
        .await?;
        let selection = repository
            .resolve_tree_facet_selection(
                scope.current.blueprint.id,
                &source_path,
                &targets,
                facet.hierarchy_field.as_deref(),
                facet.context_id,
                &facet.selected_target_ids,
            )
            .instrument(tracing::info_span!(
                "sql.operation",
                label = "relationship-facet"
            ))
            .await?;
        if let Some(selection) = selection {
            let context = scope.context.clone();
            scope
                .filters
                .get_or_insert_with(|| ResolvedRecordFilters::in_context(context))
                .tree_facets
                .push(selection);
        }
    }
    let mut response = repository
        .search_page(
            &scope,
            SearchPageRequest {
                code,
                system_tags: &input.system_tags,
                outdated: input.outdated,
                export_status: input.export_status.as_ref(),
                data_quality: input.data_quality,
                sort: input.sort.as_ref(),
                cursor: input.page.cursor.as_deref(),
                limit: limit.into(),
                loaded_filter_matches: MAX_LOADED_FILTER_MATCHES,
                include_total: input.include_total,
                include_previews: input.include_previews,
            },
            &|phase| match phase {
                SearchPhase::Candidates => timing.record("candidate", candidate_started),
                SearchPhase::Page(started) => timing.record("page", started),
                SearchPhase::Related(started) => timing.record("related", started),
            },
        )
        .await
        .map_err(search_scope_error)?;
    if !input.include_blueprint {
        response.blueprint = None;
    }
    Ok(response)
}

fn search_scope_error(error: SearchScopeError) -> ApiError {
    match error {
        SearchScopeError::UnknownBlueprint => ApiError::not_found("blueprint"),
        SearchScopeError::Invalid { message, .. } => ApiError::invalid_input(message),
        SearchScopeError::Query { error, .. } => error.into(),
        SearchScopeError::InvalidSort(message) => ApiError::invalid_search_sort(message),
        SearchScopeError::RelationshipSortRequiresSingleVersion => {
            ApiError::relationship_sort_requires_single_version()
        }
        SearchScopeError::Repository(error) => error.into(),
    }
}

/// The IDs of the blueprints whose records are a tree facet's nodes, and the hops its
/// sources reach them by: the source relationship or path's last targets, or
/// `current` itself with no hops when the facet has no source relationship
/// and walks the searched blueprint's own hierarchy. The last hop may link to
/// several blueprints, whose records are then listed together without a
/// hierarchy; a hop another follows needs one. `prefix` names the request
/// field in errors.
async fn resolve_tree_facet_target(
    repository: &crate::repository::AttricatRepository,
    source: &crate::model::BlueprintWithAttributes,
    current: &crate::model::BlueprintWithAttributes,
    source_field: Option<&str>,
    hierarchy_field: Option<&str>,
    prefix: &str,
) -> Result<(Vec<Uuid>, Vec<RelationshipFacetHop>), ApiError> {
    let invalid = |message: &str| ApiError::invalid_input(format!("{prefix}{message}"));
    let (targets, source_path) = match source_field {
        Some(source_field) => {
            // A dotted path follows relationships like table column paths.
            let hops: Vec<_> = source_field.split('.').collect();
            if hops.len() > saved_search::MAX_RELATIONSHIP_HOPS {
                return Err(invalid(
                    "source_relationship_field must follow at most three relationship hops",
                ));
            }
            let mut target = source.clone();
            let mut targets = Vec::new();
            let mut source_path = Vec::with_capacity(hops.len());
            for (index, hop) in hops.iter().enumerate() {
                let relationship = target
                    .attributes
                    .iter()
                    .find(|a| a.code == *hop)
                    .filter(|a| a.value_type == ValueType::Relationship)
                    .ok_or_else(|| {
                        invalid("source_relationship_field must be a relationship attribute")
                    })?;
                let target_codes = relationship.declared_target_codes();
                if target_codes.is_empty() {
                    return Err(invalid("source_relationship_field has no target blueprint"));
                }
                if target_codes.len() > 1 && index + 1 < hops.len() {
                    return Err(invalid(
                        "source_relationship_field cannot continue past a relationship to several blueprints",
                    ));
                }
                if !saved_search::browse_path_hop(
                    relationship.value_type,
                    Some(&target_codes[0]),
                    relationship.cardinality,
                    hops.len(),
                ) {
                    return Err(invalid(
                        "source_relationship_field path hops must have cardinality \"one\"",
                    ));
                }
                let field = relationship.code.clone();
                targets = Vec::with_capacity(target_codes.len());
                for code in &target_codes {
                    targets.push(
                        repository
                            .get_blueprint_by_code(code)
                            .instrument(tracing::info_span!(
                                "sql.operation",
                                label = "blueprint-load"
                            ))
                            .await?
                            .ok_or_else(|| ApiError::not_found("target blueprint"))?,
                    );
                }
                // Only a hop another follows continues in its one target.
                if index + 1 < hops.len() {
                    target = targets[0].clone();
                }
                source_path.push(RelationshipFacetHop {
                    field,
                    target_blueprint_ids: targets.iter().map(|t| t.blueprint.id).collect(),
                });
            }
            (targets, source_path)
        }
        None if hierarchy_field.is_none() => {
            return Err(invalid(
                "hierarchy_field is required without source_relationship_field",
            ));
        }
        None => (vec![current.clone()], Vec::new()),
    };
    if let Some(hierarchy_field) = hierarchy_field {
        let [target] = targets.as_slice() else {
            return Err(invalid(
                "hierarchy_field needs a relationship to a single blueprint",
            ));
        };
        let hierarchy = target
            .attributes
            .iter()
            .find(|a| a.code == hierarchy_field)
            .ok_or_else(|| invalid("hierarchy_field is not an attribute"))?;
        if hierarchy.value_type != ValueType::Relationship
            || hierarchy.target_blueprint_code.as_deref() != Some(&target.blueprint.code)
        {
            return Err(invalid(
                "hierarchy_field must be a self-targeting relationship",
            ));
        }
    }
    Ok((
        targets.iter().map(|target| target.blueprint.id).collect(),
        source_path,
    ))
}

pub(super) async fn relationship_tree_facet_children(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    principal: super::auth::AuthenticatedPrincipal,
    ApiJson(input): ApiJson<RelationshipTreeFacetChildrenRequest>,
) -> Result<Json<RelationshipTreeFacetChildrenResponse>, ApiError> {
    // Labels show linked records' values only to readers of those records.
    let repository = repository.with_authorization_actor(principal.actor());
    if input.blueprint.code.is_empty() {
        return Err(ApiError::invalid_input(
            "blueprint.code must not be empty".to_owned(),
        ));
    }
    let max_nodes = state.max_relationship_facet_nodes;
    if input.include_ids.len() as u64 > u64::from(max_nodes) {
        return Err(ApiError::invalid_input(format!(
            "include_ids must not name more than {max_nodes} nodes"
        )));
    }
    let source = repository
        .get_blueprint_by_code(&input.blueprint.code)
        .await?
        .ok_or_else(|| ApiError::not_found("blueprint"))?;
    let published = match input.blueprint.version {
        Some(v) if v == source.blueprint.version => Some(source.clone()),
        Some(v) => Some(
            repository
                .get_published_blueprint_by_code_and_version(&input.blueprint.code, v)
                .await?
                .ok_or_else(|| ApiError::not_found("blueprint"))?,
        ),
        None => None,
    };
    let version = published.as_ref().map(|b| b.blueprint.version);
    let (targets, source_path) = resolve_tree_facet_target(
        &repository,
        &source,
        &source,
        input.source_relationship_field.as_deref(),
        input.hierarchy_field.as_deref(),
        "",
    )
    .await?;
    let query = input
        .query
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let search_blueprint = published.unwrap_or_else(|| source.clone());
    // Without a search term, the facet's counts come from its cache. With one, the
    // counting statement tests the terms itself.
    let text_query = match query {
        Some(query) => Some(
            repository
                .resolve_text_query(&search_blueprint, version, query)
                .await
                .map_err(ApiError::from)?,
        ),
        None => None,
    };
    let (filters, global_ids) = match text_query {
        Some((text_terms, global_ids)) => (
            Some(ResolvedRecordFilters::for_text_terms(text_terms)),
            global_ids.map(|ids| ids.into_iter().collect::<Vec<_>>()),
        ),
        None => (None, None),
    };
    let matching = filters.as_ref().map(|filters| RecordMatching {
        ids: global_ids.as_deref(),
        filters: (!filters.is_empty()).then_some(filters),
        broad: false,
    });
    Ok(Json(
        repository
            .relationship_tree_facet_children(
                source.blueprint.id,
                version,
                matching,
                &source_path,
                &targets,
                input.hierarchy_field.as_deref(),
                input.context_id,
                input.parent_id,
                input.cursor,
                &input.selected_target_ids,
                &input.include_ids,
                state.max_relationship_facet_nodes.into(),
            )
            .instrument(tracing::info_span!(
                "sql.operation",
                label = "relationship-facet"
            ))
            .await?,
    ))
}

pub(super) async fn system_tag_facet(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<SystemTagFacetRequest>,
) -> Result<Json<SystemTagFacetResponse>, ApiError> {
    let limit = input.limit.unwrap_or(DEFAULT_SYSTEM_TAG_FACET_LIMIT);
    if limit == 0 || limit > MAX_SYSTEM_TAG_FACET_LIMIT {
        return Err(ApiError::invalid_input(format!(
            "limit must be between 1 and {MAX_SYSTEM_TAG_FACET_LIMIT}"
        )));
    }
    let prefix = input
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty());
    if prefix.is_some_and(|prefix| prefix.len() > MAX_TAG_LENGTH) {
        return Err(ApiError::invalid_input(format!(
            "prefix must not be longer than {MAX_TAG_LENGTH} bytes"
        )));
    }
    let blueprint = repository
        .get_blueprint_by_code(&input.blueprint.code)
        .await?
        .ok_or_else(|| ApiError::not_found("blueprint"))?;
    Ok(Json(
        repository
            .system_tag_facet(
                blueprint.blueprint.id,
                input.blueprint.version,
                prefix,
                limit,
            )
            .instrument(tracing::info_span!(
                "sql.operation",
                label = "system-tag-facet"
            ))
            .await?,
    ))
}

/// The distinct IDs of a lookup that names between 1 and `max` records, sorted.
pub(super) fn distinct_record_ids(
    mut record_ids: Vec<Uuid>,
    max: usize,
) -> Result<Vec<Uuid>, ApiError> {
    record_ids.sort_unstable();
    record_ids.dedup();
    if record_ids.is_empty() || record_ids.len() > max {
        return Err(ApiError::invalid_input(format!(
            "record_ids must contain between 1 and {max} distinct IDs"
        )));
    }
    Ok(record_ids)
}

/// Most records one publication status lookup may name.
const MAX_RECORD_PUBLICATION_IDS: usize = 100;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RecordPublicationsRequest {
    record_ids: Vec<Uuid>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct RecordPublicationsResponse {
    items: Vec<RecordPublications>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct RecordPublications {
    record_id: Uuid,
    publications: Vec<crate::model::RecordPublicationStatus>,
}

/// Channel publication statuses of several records, such as the rows of an
/// Explorer page. Unreadable, deleted and unknown IDs are omitted alike.
pub(super) async fn record_publications(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    super::auth::AuthenticatedPrincipal(caller, _): super::auth::AuthenticatedPrincipal,
    super::auth::ActiveWorkspace(workspace): super::auth::ActiveWorkspace,
    ApiJson(input): ApiJson<RecordPublicationsRequest>,
) -> Result<Json<RecordPublicationsResponse>, ApiError> {
    let mut record_ids = distinct_record_ids(input.record_ids, MAX_RECORD_PUBLICATION_IDS)?;
    let readable = repository
        .authorized_record_ids(caller, workspace, Permission::RecordsRead, &record_ids)
        .await?;
    record_ids.retain(|id| readable.contains(id));
    let mut statuses = repository
        .publication_statuses_by_record(&record_ids)
        .await?;
    Ok(Json(RecordPublicationsResponse {
        items: record_ids
            .into_iter()
            .filter_map(|record_id| {
                statuses
                    .remove(&record_id)
                    .map(|publications| RecordPublications {
                        record_id,
                        publications,
                    })
            })
            .collect(),
    }))
}

/// Most records one label lookup may name.
const MAX_RECORD_LABEL_IDS: usize = 100;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DefaultValuesRequest {
    blueprint_id: Uuid,
    blueprint_version: i64,
    /// The context the relationship is written in; the default context when
    /// absent.
    #[serde(default)]
    context_id: Option<Uuid>,
    /// The relationship attribute the form links.
    relationship: String,
    target_record_id: Uuid,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct DefaultValuesResponse {
    values: Vec<crate::model::DefaultValuePreview>,
    /// The suffix paths of the layouts and table columns that start with the
    /// relationship, by path, as they read from the target. Omitted when
    /// none has a value.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    suffix_values: serde_json::Map<String, serde_json::Value>,
}

/// The values `default_from` attributes would copy, and the suffix values
/// the layouts and table columns would show, when the form's relationship
/// links to the target, read with the caller's permissions.
pub(super) async fn default_values(
    principal: super::auth::AuthenticatedPrincipal,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<DefaultValuesRequest>,
) -> Result<Json<DefaultValuesResponse>, ApiError> {
    let repository = repository.with_authorization_actor(principal.actor());
    let (values, suffix_values) = tokio::try_join!(
        repository.preview_defaults_from(
            input.blueprint_id,
            input.blueprint_version,
            input.context_id,
            &input.relationship,
            input.target_record_id,
        ),
        repository.preview_suffixes_from(
            input.blueprint_id,
            input.blueprint_version,
            input.context_id,
            &input.relationship,
            input.target_record_id,
        ),
    )?;
    Ok(Json(DefaultValuesResponse {
        values,
        suffix_values,
    }))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RecordLabelsRequest {
    record_ids: Vec<Uuid>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct RecordLabelsResponse {
    items: Vec<crate::model::RecordLabel>,
}

/// Names records that other views only know by ID. Unreadable, deleted and
/// unknown IDs are omitted alike, so the response does not reveal which exist.
pub(super) async fn record_labels(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    principal @ super::auth::AuthenticatedPrincipal(caller, _): super::auth::AuthenticatedPrincipal,
    super::auth::ActiveWorkspace(workspace): super::auth::ActiveWorkspace,
    ApiJson(input): ApiJson<RecordLabelsRequest>,
) -> Result<Json<RecordLabelsResponse>, ApiError> {
    // Labels show linked records' values only to readers of those records.
    let repository = repository.with_authorization_actor(principal.actor());
    let mut record_ids = distinct_record_ids(input.record_ids, MAX_RECORD_LABEL_IDS)?;
    let readable = repository
        .authorized_record_ids(caller, workspace, Permission::RecordsRead, &record_ids)
        .await?;
    record_ids.retain(|id| readable.contains(id));
    Ok(Json(RecordLabelsResponse {
        items: repository.record_labels(&record_ids).await?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unstated_limit_stays_within_the_deployments_maximum() {
        let limit = |requested, max| page_limit("limit", requested, 20, max).ok();
        assert_eq!(limit(None, 100), Some(20));
        assert_eq!(limit(None, 5), Some(5));
        assert_eq!(limit(Some(5), 5), Some(5));
        assert_eq!(limit(Some(6), 5), None);
        assert_eq!(limit(Some(0), 5), None);
    }
}

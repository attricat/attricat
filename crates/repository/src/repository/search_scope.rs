//! Resolves a record search request into the blueprint, context and matching
//! records it covers. The records API and the agent's search tools share it so
//! filters, relationship paths and `@me` mean the same thing in both.
use attricat_domain::value_type::ValueType;
use attricat_validation::predicate::MAX_TAG_LENGTH;
use std::collections::{HashMap, HashSet};

use attricat_validation::saved_search::{
    CONTAINED_RECORDS_FIELD, FIELD_PATH_SEPARATOR, FilterConditionError, MAX_RELATIONSHIP_HOPS,
    MAX_SELECTED_IDS, SYSTEM_TAG_SORT_PREFIX, filter_condition_value, system_tag_sort,
};
use thiserror::Error;
use tracing::Instrument;
use uuid::Uuid;

use super::relationship_paths::{PathWalkError, ResolvedPath};
use super::reverse_hops::{ResolvedReverseHop, contained_relationships, owning_relationship};
use super::{
    AttricatRepository, RecordMatching, RecordRelationshipFilter, RecordSearchFilter,
    RecordSearchSort, RelationshipFilterPath, RepositoryError, ResolvedRecordFilters, ReverseHop,
    SEARCH_FILTER_EQ_ANY, SearchContext,
};
use crate::model::{BlueprintWithAttributes, RelationshipFilter, SearchBlueprint, SearchFilter};
use attricat_domain::model::Attribute;
use attricat_domain::states::RelationshipMatch;
use attricat_validation::relationship_path::PathError;

/// What a search resolves a relationship path for, which decides its error.
#[derive(Clone, Copy)]
enum PathUse {
    Filter,
    Sort,
}

/// Attribute filters, and separately relationship filters, a search may apply.
pub const MAX_SEARCH_FILTERS: usize = 20;

/// Why a search request could not be resolved into a scope.
#[derive(Debug, Error)]
pub enum SearchScopeError {
    /// No blueprint has the requested code.
    #[error("blueprint was not found")]
    UnknownBlueprint,
    /// The request is malformed. `blueprint` is the blueprint a field path
    /// failed to resolve against, so callers can say which fields it offers.
    #[error("{message}")]
    Invalid {
        message: String,
        blueprint: Option<Box<BlueprintWithAttributes>>,
    },
    /// The sort can't apply to this search, which a client can't always tell
    /// beforehand: its column or channel may be gone from a saved link.
    #[error("{0}")]
    InvalidSort(String),
    /// A related-value sort over every version matched records of several
    /// versions, whose relationship paths may differ.
    #[error("related-value sorting requires results from one blueprint version")]
    RelationshipSortRequiresSingleVersion,
    /// The text query failed against the searched blueprint.
    #[error("{error}")]
    Query {
        error: RepositoryError,
        blueprint: Box<BlueprintWithAttributes>,
    },
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

fn invalid_sort(message: impl Into<String>) -> SearchScopeError {
    SearchScopeError::InvalidSort(message.into())
}

fn invalid(message: impl Into<String>) -> SearchScopeError {
    SearchScopeError::Invalid {
        message: message.into(),
        blueprint: None,
    }
}

fn invalid_in(message: impl Into<String>, blueprint: &BlueprintWithAttributes) -> SearchScopeError {
    SearchScopeError::Invalid {
        message: message.into(),
        blueprint: Some(Box::new(blueprint.clone())),
    }
}

pub struct SearchScopeRequest<'a> {
    pub blueprint: &'a SearchBlueprint,
    pub query: Option<&'a str>,
    pub filters: &'a [SearchFilter],
    pub relationship_filters: &'a [RelationshipFilter],
    pub context_code: &'a str,
    /// The person `@me` filters on assignment attributes match, with their teams.
    pub actor: Uuid,
}

/// A search's blueprint, context and matching records.
pub struct SearchScope {
    /// The latest revision of the searched blueprint.
    pub current: BlueprintWithAttributes,
    /// The requested version, or `None` to search every version.
    pub selected: Option<i64>,
    /// The revision filters and the query resolve against.
    pub search_blueprint: BlueprintWithAttributes,
    pub context: SearchContext,
    /// The records global `*:` terms reach; `None` without any.
    pub matching_ids: Option<Vec<Uuid>>,
    /// `None` when nothing else narrows the blueprint.
    pub filters: Option<ResolvedRecordFilters>,
}

impl SearchScope {
    /// What narrows this search: its matching IDs and its filters together.
    pub fn matching(&self) -> RecordMatching<'_> {
        RecordMatching {
            ids: self.matching_ids.as_deref(),
            filters: self.filters.as_ref(),
            broad: false,
        }
    }
}

impl AttricatRepository {
    pub async fn resolve_search_scope(
        &self,
        request: SearchScopeRequest<'_>,
    ) -> Result<SearchScope, SearchScopeError> {
        let code = &request.blueprint.code;
        if code.is_empty() {
            return Err(invalid("blueprint.code must not be empty"));
        }
        for (field, len) in [
            ("filters", request.filters.len()),
            ("relationship_filters", request.relationship_filters.len()),
        ] {
            if len > MAX_SEARCH_FILTERS {
                return Err(invalid(format!(
                    "{field} must contain at most {MAX_SEARCH_FILTERS} items"
                )));
            }
        }
        let current = self
            .get_blueprint_by_code(code)
            .instrument(tracing::info_span!(
                "sql.operation",
                label = "blueprint-load"
            ))
            .await?
            .ok_or(SearchScopeError::UnknownBlueprint)?;
        let (selected, search_blueprint) = match request.blueprint.version {
            // The latest published revision is the requested one.
            Some(version) if version == current.blueprint.version => {
                (Some(version), current.clone())
            }
            Some(version) => {
                let published = self
                    .get_published_blueprint_by_code_and_version(code, version)
                    .instrument(tracing::info_span!(
                        "sql.operation",
                        label = "blueprint-load"
                    ))
                    .await?
                    .ok_or(RepositoryError::NotFound("blueprint"))?;
                (Some(published.blueprint.version), published)
            }
            None => (None, current.clone()),
        };
        let context = self
            .search_context(request.context_code)
            .await?
            .ok_or_else(|| invalid("context_code is not a context"))?;
        let mut filters = Vec::with_capacity(request.filters.len());
        for filter in request.filters {
            filters.push(
                self.resolve_search_filter(&search_blueprint, filter, request.actor)
                    .await?,
            );
        }
        let mut relationship_filters = Vec::with_capacity(request.relationship_filters.len());
        for filter in request.relationship_filters {
            relationship_filters.push(
                self.resolve_relationship_filter(&search_blueprint, filter)
                    .await?,
            );
        }
        // Filters and text terms run inside each statement. Only global `*:` terms
        // materialize record IDs, under their budgets.
        let query = request
            .query
            .map(str::trim)
            .filter(|query| !query.is_empty());
        let (text_terms, global_ids) = match query {
            Some(query) => self
                .resolve_text_query(&search_blueprint, selected, query)
                .instrument(tracing::info_span!(
                    "sql.operation",
                    label = "search-resolve"
                ))
                .await
                .map_err(|error| SearchScopeError::Query {
                    error,
                    blueprint: Box::new(search_blueprint.clone()),
                })?,
            None => (Vec::new(), None),
        };
        let matching_ids = global_ids.map(|ids| ids.into_iter().collect());
        let filters = ResolvedRecordFilters {
            filters,
            relationship_filters,
            text_terms,
            ..ResolvedRecordFilters::in_context(context.clone())
        };
        Ok(SearchScope {
            current,
            selected,
            search_blueprint,
            context,
            matching_ids,
            filters: (!filters.is_empty()).then_some(filters),
        })
    }

    /// Resolves a relationship path of the `label` request field against
    /// `blueprint`. A conflict keeps its own error code; any other failure
    /// names the field and, when the failing segment resolved against one
    /// blueprint, offers that blueprint's fields.
    async fn resolve_scope_path(
        &self,
        blueprint: &BlueprintWithAttributes,
        path: &str,
        parts: &[&str],
        label: &str,
        path_use: PathUse,
    ) -> Result<ResolvedPath, SearchScopeError> {
        self.resolve_scope_path_from(
            (&blueprint.blueprint.code, &blueprint.attributes),
            path,
            parts,
            label,
            path_use,
        )
        .await
    }

    /// [`Self::resolve_scope_path`] from a blueprint's code and attributes,
    /// such as the blueprint a reverse hop reaches.
    async fn resolve_scope_path_from(
        &self,
        (source_code, source_attributes): (&str, &[Attribute]),
        path: &str,
        parts: &[&str],
        label: &str,
        path_use: PathUse,
    ) -> Result<ResolvedPath, SearchScopeError> {
        let error = match self
            .resolve_relationship_path(path, parts, source_code, source_attributes)
            .await
        {
            Ok(resolved) => return Ok(resolved),
            Err(error) => error,
        };
        let (error, frontier) = match error {
            PathWalkError::Repository(error) => return Err(error.into()),
            PathWalkError::Path { error, frontier } => (error, frontier),
        };
        if let PathError::Conflict(conflict) = error {
            return Err(RepositoryError::RelationshipPathConflict(conflict).into());
        }
        let message = format!("{label} {error}");
        Err(match path_use {
            PathUse::Sort => invalid_sort(message),
            PathUse::Filter => SearchScopeError::Invalid {
                message,
                blueprint: self.fields_hint(&frontier).await?.map(Box::new),
            },
        })
    }

    /// The blueprint whose fields an invalid path's error offers: the one the
    /// failing segment resolved against, when there was one.
    async fn fields_hint(
        &self,
        frontier: &[String],
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        match frontier {
            [code] => self.get_blueprint_by_code(code).await,
            _ => Ok(None),
        }
    }

    /// The reverse hop a filter path of at least two parts starts with: its
    /// first part names no relationship of `blueprint`, nor the blueprint
    /// itself, but a blueprint whose records link to it.
    async fn filter_reverse_hop(
        &self,
        blueprint: &BlueprintWithAttributes,
        field: &str,
        parts: &[&str],
    ) -> Result<Option<ResolvedReverseHop>, SearchScopeError> {
        let [first, _, ..] = parts else {
            return Ok(None);
        };
        // Ignoring case, as the blueprint names are matched, so a miscased
        // relationship is reported rather than read as a reverse hop.
        let names_relationship = blueprint.attributes.iter().any(|attribute| {
            attribute.code.eq_ignore_ascii_case(first)
                && attribute.value_type == ValueType::Relationship
        });
        let names_blueprint = first.eq_ignore_ascii_case(&blueprint.blueprint.code)
            || first.eq_ignore_ascii_case(&blueprint.blueprint.name);
        if names_relationship || names_blueprint {
            return Ok(None);
        }
        Ok(self
            .resolve_reverse_hop(&blueprint.blueprint.code, field, first)
            .await?)
    }

    /// The searchable reusable attribute `leaf` attached to records of the
    /// latest revision of the blueprint `code`.
    async fn linking_reusable_attribute(
        &self,
        code: &str,
        leaf: &str,
    ) -> Result<Option<crate::model::ReusableAttribute>, SearchScopeError> {
        let Some(blueprint) = self.get_blueprint_by_code(code).await? else {
            return Ok(None);
        };
        Ok(self
            .attached_reusable_attribute_for_blueprint(
                blueprint.blueprint.id,
                blueprint.blueprint.version,
                leaf,
            )
            .await?
            .filter(|attribute| attribute.searchable))
    }

    /// Resolves an attribute filter's field path, operator and value against
    /// `blueprint`. `actor` is who `@me` matches, with their teams.
    pub async fn resolve_search_filter(
        &self,
        blueprint: &BlueprintWithAttributes,
        filter: &SearchFilter,
        actor: Uuid,
    ) -> Result<RecordSearchFilter, SearchScopeError> {
        let parts: Vec<_> = filter.field.split('.').collect();
        if parts.len() > MAX_RELATIONSHIP_HOPS + 1 || parts.iter().any(|part| part.is_empty()) {
            return Err(invalid(
                "filters.field may contain at most three relationship hops and a scalar or file leaf",
            ));
        }
        let leaf = parts[parts.len() - 1];
        let reverse = self
            .filter_reverse_hop(blueprint, &filter.field, &parts)
            .await?;
        let (relationship_path, attribute_code, value_type, reusable, value_schema) = if let Some(
            ResolvedReverseHop { source, .. },
        ) =
            &reverse
        {
            // The rest of the path starts from the linking blueprint.
            let rest = &parts[1..];
            if let [leaf] = rest {
                match source
                    .attributes
                    .iter()
                    .find(|attribute| attribute.code == *leaf)
                {
                    Some(attribute) => (
                        Vec::new(),
                        attribute.code.clone(),
                        attribute.value_type,
                        false,
                        attribute.value_schema.clone(),
                    ),
                    // A searchable reusable attribute attached to the
                    // linking blueprint's records.
                    None => {
                        let attribute = self
                                .linking_reusable_attribute(&source.code, leaf)
                                .await?
                                .ok_or_else(|| SearchScopeError::Invalid {
                                    message: format!(
                                        "filters.field leaf '{leaf}' is not a searchable attribute of '{}'",
                                        source.code
                                    ),
                                    blueprint: None,
                                })?;
                        (
                            Vec::new(),
                            format!("{}:{}", attribute.namespace, attribute.code),
                            attribute.value_type,
                            true,
                            attribute.value_schema,
                        )
                    }
                }
            } else {
                let resolved = self
                    .resolve_scope_path_from(
                        (&source.code, &source.attributes),
                        &filter.field,
                        rest,
                        "filters.field",
                        PathUse::Filter,
                    )
                    .await?;
                (
                    resolved.hops.relationships,
                    resolved.leaf.code,
                    resolved.leaf.value_type,
                    false,
                    resolved.leaf.value_schema,
                )
            }
        } else if parts.len() == 1 {
            match blueprint
                .attributes
                .iter()
                .find(|attribute| attribute.code == leaf)
            {
                Some(attribute) => (
                    Vec::new(),
                    attribute.code.clone(),
                    attribute.value_type,
                    false,
                    attribute.value_schema.clone(),
                ),
                None => {
                    let attribute = self
                        .attached_reusable_attribute_for_blueprint(
                            blueprint.blueprint.id,
                            blueprint.blueprint.version,
                            leaf,
                        )
                        .await?
                        .filter(|attribute| attribute.searchable)
                        .ok_or_else(|| {
                            invalid_in(
                                format!(
                                    "filters.field leaf '{leaf}' is not a searchable attribute"
                                ),
                                blueprint,
                            )
                        })?;
                    (
                        Vec::new(),
                        format!("{}:{}", attribute.namespace, attribute.code),
                        attribute.value_type,
                        true,
                        attribute.value_schema,
                    )
                }
            }
        } else {
            let resolved = self
                .resolve_scope_path(
                    blueprint,
                    &filter.field,
                    &parts,
                    "filters.field",
                    PathUse::Filter,
                )
                .await?;
            (
                resolved.hops.relationships,
                resolved.leaf.code,
                resolved.leaf.value_type,
                false,
                resolved.leaf.value_schema,
            )
        };
        // "Assigned to me" matches the actor and each of the actor's teams.
        if let Some(value) = self
            .current_user_filter_value(
                value_schema.as_ref(),
                &filter.operator,
                &filter.value,
                actor,
            )
            .await?
        {
            return Ok(RecordSearchFilter {
                field: filter.field.clone(),
                reverse: reverse.map(|resolved| resolved.hop),
                relationship_path,
                leaf_field: attribute_code,
                reusable,
                operator: SEARCH_FILTER_EQ_ANY.to_owned(),
                value_type,
                value,
            });
        }
        let value = filter_condition_value(value_type, &filter.operator, &filter.value).map_err(
            |error| match error {
                FilterConditionError::Operator => invalid(format!(
                    "operator '{}' is not supported for {} attribute '{}'",
                    filter.operator, value_type, filter.field
                )),
                FilterConditionError::Value => invalid(format!(
                    "filters.value is invalid for {} attribute '{}'",
                    value_type, filter.field
                )),
            },
        )?;
        Ok(RecordSearchFilter {
            field: filter.field.clone(),
            reverse: reverse.map(|resolved| resolved.hop),
            relationship_path,
            leaf_field: attribute_code,
            reusable,
            operator: filter.operator.clone(),
            value_type,
            value,
        })
    }

    /// Resolves a relationship filter's one-to-three hop path against
    /// `blueprint`, the first of which may be a reverse hop, and its match
    /// mode.
    pub async fn resolve_relationship_filter(
        &self,
        blueprint: &BlueprintWithAttributes,
        filter: &RelationshipFilter,
    ) -> Result<RecordRelationshipFilter, SearchScopeError> {
        if filter.selected_target_ids.is_empty() {
            return Err(invalid(
                "relationship_filters.selected_target_ids must not be empty",
            ));
        }
        let path: Vec<_> = filter.field.split('.').collect();
        if path.len() > MAX_RELATIONSHIP_HOPS || path.iter().any(|segment| segment.is_empty()) {
            return Err(invalid(
                "relationship_filters.field must contain one to three relationship hops",
            ));
        }
        let match_mode = match filter.match_mode.as_deref() {
            None => RelationshipMatch::default(),
            Some(value) => RelationshipMatch::parse(value).ok_or_else(|| {
                RepositoryError::InvalidRelationshipMatch {
                    field: filter.field.clone(),
                    value: value.to_owned(),
                    allowed: RelationshipMatch::codes(),
                }
            })?,
        };
        let mut selected_target_ids = filter.selected_target_ids.clone();
        // `all` tests each selected record on its own, so it is bounded as
        // saved searches bound their selections.
        if match_mode == RelationshipMatch::All {
            selected_target_ids.sort_unstable();
            selected_target_ids.dedup();
            if selected_target_ids.len() > MAX_SELECTED_IDS {
                return Err(invalid(format!(
                    "relationship_filters.selected_target_ids may list at most {MAX_SELECTED_IDS} records with match all"
                )));
            }
        }
        if filter.field == CONTAINED_RECORDS_FIELD {
            return Ok(RecordRelationshipFilter {
                field: filter.field.clone(),
                paths: self.contained_record_paths(blueprint).await?,
                selected_target_ids,
                match_mode,
            });
        }
        // The last hop matches the selected records directly, so it may link
        // to several blueprints or any; the hops before it continue in the
        // targets their declarations agree on.
        let last = path[path.len() - 1];
        let not_relationship =
            || format!("relationship_filters.field segment '{last}' is not a relationship");
        let reverse = self
            .filter_reverse_hop(blueprint, &filter.field, &path)
            .await?;
        let relationship_path = if let Some(ResolvedReverseHop { source, .. }) = &reverse {
            // The rest of the path starts from the linking blueprint.
            let rest = &path[1..];
            if let [field] = rest {
                if !source.attributes.iter().any(|attribute| {
                    attribute.code == *field && attribute.value_type == ValueType::Relationship
                }) {
                    return Err(SearchScopeError::Invalid {
                        message: not_relationship(),
                        blueprint: self
                            .fields_hint(std::slice::from_ref(&source.code))
                            .await?
                            .map(Box::new),
                    });
                }
                vec![(*field).to_owned()]
            } else {
                let resolved = self
                    .resolve_scope_path_from(
                        (&source.code, &source.attributes),
                        &filter.field,
                        rest,
                        "relationship_filters.field",
                        PathUse::Filter,
                    )
                    .await?;
                if resolved.leaf.value_type != ValueType::Relationship {
                    let codes: Vec<String> = resolved
                        .hops
                        .targets()
                        .iter()
                        .map(|target| target.code.clone())
                        .collect();
                    return Err(SearchScopeError::Invalid {
                        message: not_relationship(),
                        blueprint: self.fields_hint(&codes).await?.map(Box::new),
                    });
                }
                let mut relationship_path = resolved.hops.relationships;
                relationship_path.push(resolved.leaf.code);
                relationship_path
            }
        } else if path.len() == 1 {
            if !blueprint.attributes.iter().any(|attribute| {
                attribute.code == last && attribute.value_type == ValueType::Relationship
            }) {
                return Err(invalid_in(not_relationship(), blueprint));
            }
            vec![last.to_owned()]
        } else {
            let resolved = self
                .resolve_scope_path(
                    blueprint,
                    &filter.field,
                    &path,
                    "relationship_filters.field",
                    PathUse::Filter,
                )
                .await?;
            let targets = resolved.hops.targets();
            if resolved.leaf.value_type != ValueType::Relationship {
                let codes: Vec<String> = targets.iter().map(|target| target.code.clone()).collect();
                return Err(SearchScopeError::Invalid {
                    message: not_relationship(),
                    blueprint: self.fields_hint(&codes).await?.map(Box::new),
                });
            }
            let mut relationship_path = resolved.hops.relationships;
            relationship_path.push(resolved.leaf.code);
            relationship_path
        };
        Ok(RecordRelationshipFilter {
            field: filter.field.clone(),
            paths: vec![RelationshipFilterPath {
                reverse: reverse.map(|resolved| resolved.hop),
                relationship_path,
            }],
            selected_target_ids,
            match_mode,
        })
    }

    /// The paths of a [`CONTAINED_RECORDS_FIELD`] filter on `blueprint`: from
    /// each blueprint whose records are part of its records, back through the
    /// owning relationship, then through each relationship that leads to what
    /// they contain. Through blueprints the reader may not read every record
    /// of, a path matches nothing, as reverse hops do.
    async fn contained_record_paths(
        &self,
        blueprint: &BlueprintWithAttributes,
    ) -> Result<Vec<RelationshipFilterPath>, RepositoryError> {
        let code = &blueprint.blueprint.code;
        let mut paths = Vec::new();
        for owned in self.owned_record_blueprints(code).await? {
            let Some(owning) = owning_relationship(&owned.attributes, code) else {
                continue;
            };
            let hop = ReverseHop {
                blueprint_id: owned.id,
                field: owning.to_owned(),
                readable: self
                    .actor_reads_blueprints(std::iter::once(&owned.id))
                    .await?,
            };
            paths.extend(contained_relationships(&owned, code).map(|attribute| {
                RelationshipFilterPath {
                    reverse: Some(hop.clone()),
                    relationship_path: vec![attribute.code.clone()],
                }
            }));
        }
        Ok(paths)
    }

    /// Resolves a table sort against `blueprint`: a configured table column
    /// (through single-valued relationship hops), `blueprint_version`,
    /// `system_tag:<tag>`, or `publication_status` in an enabled channel.
    pub async fn resolve_search_sort(
        &self,
        blueprint: &crate::model::BlueprintWithAttributes,
        sort: Option<&crate::model::SearchSort>,
        effective_source_version: Option<i64>,
        context: &SearchContext,
    ) -> Result<Option<RecordSearchSort>, SearchScopeError> {
        let Some(sort) = sort else { return Ok(None) };
        let descending = match sort.direction.as_str() {
            "asc" => false,
            "desc" => true,
            _ => {
                return Err(invalid_sort(
                    "sort.direction must be asc or desc".to_owned(),
                ));
            }
        };
        if sort.field == "publication_status" {
            let code = sort.context_code.as_deref().ok_or_else(|| {
                invalid_sort("sort.context_code is required for publication_status".to_owned())
            })?;
            let channel = self
                .list_publication_channels()
                .await?
                .into_iter()
                .find(|channel| channel.context_code == code && channel.enabled)
                .ok_or_else(|| {
                    invalid_sort(
                        "sort.context_code must be an enabled publication channel".to_owned(),
                    )
                })?;
            return Ok(Some(RecordSearchSort {
                field: sort.field.clone(),
                relationship_path: Vec::new(),
                leaf_field: sort.field.clone(),
                leaf_blueprint_ids: vec![blueprint.blueprint.id],
                value_type: ValueType::Integer,
                descending,
                effective_source_version,
                publication_context_id: Some(channel.context_id),
                system_tag: None,
                context: context.clone(),
            }));
        }
        if sort.context_code.is_some() {
            return Err(invalid_sort(
                "sort.context_code is only valid for publication_status".to_owned(),
            ));
        }
        let system_tag = system_tag_sort(&sort.field);
        if sort.field.starts_with(SYSTEM_TAG_SORT_PREFIX) && system_tag.is_none() {
            return Err(invalid_sort(format!(
                "sort.field {SYSTEM_TAG_SORT_PREFIX} must name a tag of 1-{MAX_TAG_LENGTH} bytes"
            )));
        }
        if sort.field == "blueprint_version" || system_tag.is_some() {
            return Ok(Some(RecordSearchSort {
                field: sort.field.clone(),
                relationship_path: Vec::new(),
                leaf_field: sort.field.clone(),
                leaf_blueprint_ids: vec![blueprint.blueprint.id],
                value_type: ValueType::Integer,
                descending,
                effective_source_version,
                publication_context_id: None,
                system_tag: system_tag.map(str::to_owned),
                context: context.clone(),
            }));
        }
        let columns = blueprint
            .blueprint
            .views
            .get("table")
            .and_then(|table| table.get("columns"))
            .and_then(serde_json::Value::as_array)
            .map(|columns| {
                columns
                    .iter()
                    .filter_map(|column| column.get("field").and_then(serde_json::Value::as_str))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if !columns.contains(&sort.field.as_str()) {
            return Err(invalid_sort(format!(
                "sort.field must be a configured table column, blueprint_version, system_tag:<tag> or publication_status; {} table columns: {}",
                blueprint.blueprint.code,
                if columns.is_empty() {
                    "none".to_owned()
                } else {
                    columns.join(", ")
                }
            )));
        }
        let parts: Vec<_> = sort.field.split('.').collect();
        if parts.is_empty() || parts.len() > MAX_RELATIONSHIP_HOPS + 1 {
            return Err(invalid_sort(
                "sort.field may contain at most three relationship hops and a scalar leaf"
                    .to_owned(),
            ));
        }
        let (relationship_path, leaf_field, leaf_blueprint_ids, value_type) = if parts.len() == 1 {
            let value_type = blueprint
                .attributes
                .iter()
                .find(|attribute| attribute.code == parts[0])
                .map(|attribute| attribute.value_type)
                .ok_or_else(|| {
                    invalid_sort("sort.field must resolve to a scalar table column".to_owned())
                })?;
            (
                Vec::new(),
                parts[0].to_owned(),
                vec![blueprint.blueprint.id],
                value_type,
            )
        } else {
            let resolved = self
                .resolve_scope_path(blueprint, &sort.field, &parts, "sort.field", PathUse::Sort)
                .await?;
            if !resolved.hops.single_valued {
                return Err(invalid_sort(
                    "sort.field relationship path must be single-valued".to_owned(),
                ));
            }
            // Every blueprint the path may end in, whether or not it has the
            // leaf, so records ending in each sort with or after the values.
            (
                resolved.hops.relationships.clone(),
                resolved.leaf.code,
                resolved
                    .hops
                    .targets()
                    .iter()
                    .map(|target| target.id)
                    .collect(),
                resolved.leaf.value_type,
            )
        };
        if !value_type.is_scalar() {
            return Err(invalid_sort(
                "sort.field must resolve to a scalar table column".to_owned(),
            ));
        }
        Ok(Some(RecordSearchSort {
            field: sort.field.clone(),
            relationship_path,
            leaf_field,
            leaf_blueprint_ids,
            value_type,
            descending,
            effective_source_version,
            publication_context_id: None,
            system_tag: None,
            context: context.clone(),
        }))
    }
}

/// The scalar table columns a page hydrates, by attribute code.
pub fn table_value_paths(blueprint: &BlueprintWithAttributes) -> HashMap<String, ValueType> {
    blueprint
        .table_path_attributes
        .iter()
        .map(|attribute| (attribute.code.clone(), attribute.value_type))
        .collect()
}

/// The columns of the blueprint's table view, as stored.
fn table_columns(blueprint: &BlueprintWithAttributes) -> impl Iterator<Item = &serde_json::Value> {
    blueprint
        .blueprint
        .views
        .get("table")
        .and_then(|table| table.get("columns"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
}

/// The relationship-path table columns whose values link to the records that
/// hold them (`link: true`). Direct relationship columns already carry their
/// targets' IDs.
pub fn table_linked_paths(blueprint: &BlueprintWithAttributes) -> HashSet<String> {
    table_columns(blueprint)
        .filter(|column| {
            column
                .get("link")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|column| column.get("field").and_then(serde_json::Value::as_str))
        .filter(|field| field.contains(FIELD_PATH_SEPARATOR))
        .map(str::to_owned)
        .collect()
}

/// The `suffix` paths of the blueprint's table columns.
pub fn table_suffix_paths(blueprint: &BlueprintWithAttributes) -> HashSet<String> {
    table_columns(blueprint)
        .filter_map(|column| column.get("suffix").and_then(serde_json::Value::as_array))
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The direct relationships table columns traverse, with their target
/// blueprint codes.
pub fn table_relationship_targets(
    blueprint: &BlueprintWithAttributes,
) -> HashMap<String, Vec<String>> {
    table_columns(blueprint)
        .filter_map(|column| column.get("field").and_then(serde_json::Value::as_str))
        .filter_map(|field| field.split_once('.').map(|(relationship, _)| relationship))
        .filter_map(|relationship| {
            blueprint
                .attributes
                .iter()
                .find(|attribute| attribute.code == relationship)
                .filter(|attribute| attribute.value_type == ValueType::Relationship)
                .map(|attribute| attribute.declared_target_codes())
                .filter(|targets| !targets.is_empty())
                .map(|targets| (relationship.to_owned(), targets))
        })
        .collect()
}

/// Whether a table column renders through an extension, whose cell context
/// carries the row's preview and related records.
pub(super) fn has_extension_table_renderer(blueprint: &BlueprintWithAttributes) -> bool {
    table_columns(blueprint).any(|column| {
        column
            .get("renderer")
            .and_then(|renderer| renderer.get("id"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|id| !id.starts_with("attricat."))
    })
}

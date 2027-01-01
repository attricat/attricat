//! Tools that count, find and search records, and manage saved searches.

use super::*;
use crate::repository::SavedView;
use attricat_blueprint::BlueprintKind;

/// The saved Explorer search `id` of the actor's own.
async fn owned_saved_search(
    repository: &AttricatRepository,
    actor: Uuid,
    id: Uuid,
) -> Result<SavedView, ToolError> {
    Ok(repository
        .get_saved_view(actor, id, false)
        .await?
        .filter(|view| view.owner_user_id == actor && view.kind == EXPLORER_SEARCH_KIND)
        .ok_or(RepositoryError::NotFound("saved search"))?)
}

/// Attribute filters as saved search state stores them.
fn attribute_filters_state(filters: &[crate::model::SearchFilter]) -> Value {
    filters
        .iter()
        .map(|filter| json!({"field":filter.field,"operator":filter.operator,"value":filter.value}))
        .collect()
}

/// Relationship facets as saved search state stores them.
fn relationship_facets_state(facets: &[SavedSearchRelationshipFacet]) -> Value {
    facets
        .iter()
        .map(SavedSearchRelationshipFacet::state)
        .collect()
}

/// Resolves a saved search's filters and facets against the revision it
/// searches: the published `version`, or the blueprint's latest one.
async fn check_saved_search_filters(
    repository: &AttricatRepository,
    actor: Uuid,
    blueprint: &str,
    version: Option<i64>,
    filters: &[crate::model::SearchFilter],
    facets: &[SavedSearchRelationshipFacet],
) -> Result<(), ToolError> {
    let Some(current) = repository.get_blueprint_by_code(blueprint).await? else {
        return Err(unknown_blueprint(repository, blueprint).await);
    };
    let source = if let Some(version) = version {
        repository
            .get_published_blueprint_by_code_and_version(blueprint, version)
            .await?
            .ok_or(RepositoryError::NotFound("published blueprint version"))?
    } else {
        current
    };
    for filter in filters {
        repository
            .resolve_search_filter(&source, filter, actor)
            .await?;
    }
    for facet in facets {
        resolve_agent_relationship_filter(
            repository,
            &source,
            &crate::model::RelationshipFilter {
                field: facet.field.clone(),
                selected_target_ids: facet.selected_ids.clone(),
                match_mode: facet.match_mode.clone(),
            },
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn list_saved_searches(
    repository: &AttricatRepository,
    actor: Uuid,
) -> Result<Value, ToolError> {
    Ok(json!(repository.list_saved_views(actor, "").await?
    .into_iter().filter(|view| view.owner_user_id == actor && view.kind == EXPLORER_SEARCH_KIND)
    .map(|view| json!({"id":view.id,"name":view.name,"description":view.description,"visibility":view.visibility,"blueprint":view.state.get("blueprint"),"updated_at":view.updated_at}))
    .collect::<Vec<_>>()))
}

pub(super) async fn get_saved_search(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let id = parse_uuid(&arguments, "saved_view_id")?;
    let view = owned_saved_search(repository, actor, id).await?;
    Ok(serde_json::to_value(view).expect("saved view serializes"))
}

pub(super) async fn count_records(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint: crate::model::SearchBlueprint,
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        filters: Vec<crate::model::SearchFilter>,
        #[serde(default)]
        relationship_filters: Vec<crate::model::RelationshipFilter>,
        #[serde(default)]
        context_code: Option<String>,
        #[serde(default)]
        group_by: Option<String>,
        #[serde(default)]
        group_limit: Option<usize>,
    }
    let input: Input = decode(arguments)?;
    let group_limit = input.group_limit.unwrap_or(DEFAULT_COUNT_GROUP_LIMIT);
    if !(1..=MAX_COUNT_GROUP_LIMIT).contains(&group_limit) {
        return Err(ToolError::InvalidArguments(format!(
            "group_limit must be between 1 and {MAX_COUNT_GROUP_LIMIT}"
        )));
    }
    let scope = agent_search_scope(
        repository,
        actor,
        &input.blueprint,
        input.query.as_deref(),
        &input.filters,
        &input.relationship_filters,
        input.context_code.as_deref(),
    )
    .await?;
    let SearchScope {
        current,
        selected,
        search_blueprint,
        context,
        ..
    } = &scope;
    let Some(field) = input.group_by else {
        // Like the Explorer, count only so far.
        let count = repository
            .count_matching_records(
                current.blueprint.id,
                *selected,
                scope.matching(),
                SEARCH_TOTAL_COUNT_CAP + 1,
            )
            .await?;
        return Ok(json!({
            "blueprint": current.blueprint.code,
            "total_count": count.min(SEARCH_TOTAL_COUNT_CAP),
            "total_count_capped": count > SEARCH_TOTAL_COUNT_CAP,
        }));
    };
    let relationship_fields = search_blueprint
        .attributes
        .iter()
        .filter(|attribute| attribute.value_type == ValueType::Relationship)
        .collect::<Vec<_>>();
    let Some(attribute) = relationship_fields
        .iter()
        .find(|attribute| attribute.code == field)
    else {
        let available = relationship_fields
            .iter()
            .map(|attribute| attribute.code.as_str())
            .collect::<Vec<_>>();
        return Err(ToolError::InvalidArguments(format!(
            "group_by must be a relationship field of {}; it has: {}",
            current.blueprint.code,
            if available.is_empty() {
                "none".to_owned()
            } else {
                available.join(", ")
            }
        )));
    };
    let target_codes = if attribute.target_blueprint_codes.is_empty() {
        // Without declared targets, the field may link to any record blueprint.
        repository
            .list_blueprints()
            .await?
            .into_iter()
            .filter(|blueprint| blueprint.kind == BlueprintKind::Record.as_str())
            .map(|blueprint| blueprint.code)
            .collect()
    } else {
        attribute.target_blueprint_codes.clone()
    };
    let mut target_blueprint_ids = Vec::new();
    for code in &target_codes {
        if let Some(target) = repository.get_blueprint_by_code(code).await? {
            target_blueprint_ids.push(target.blueprint.id);
        }
    }
    let RelationshipTargetGroups {
        total,
        linked,
        groups,
        truncated,
    } = repository
        .relationship_target_groups(
            current.blueprint.id,
            *selected,
            scope.matching(),
            &field,
            &target_blueprint_ids,
            context.requested_id(),
            actor,
            workspace,
            group_limit as i64,
        )
        .await?;
    let labels = repository
        .record_labels(&groups.iter().map(|(id, _)| *id).collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|label| (label.id, label))
        .collect::<HashMap<_, _>>();
    Ok(json!({
        "blueprint": current.blueprint.code,
        "total_count": total,
        "total_count_capped": false,
        "group_by": field,
        "groups": groups
            .into_iter()
            .map(|(id, count)| {
                let label = labels.get(&id);
                json!({
                    "target_id": id,
                    "blueprint_code": label.map(|label| label.blueprint_code.as_str()),
                    "display": label.map(|label| &label.display),
                    "count": count,
                })
            })
            .collect::<Vec<_>>(),
        "groups_truncated": truncated,
        "ungrouped_count": total - linked,
    }))
}

pub(super) async fn find_records(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        text: String,
        #[serde(default)]
        limit: Option<usize>,
    }
    let input: Input = decode(arguments)?;
    // `:` and `*` are search syntax; a name is matched as plain words.
    let query = input
        .text
        .split(|character: char| character.is_whitespace() || matches!(character, ':' | '*'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return Err(ToolError::InvalidArguments(
            "text must contain at least one word".to_owned(),
        ));
    }
    let limit = input.limit.unwrap_or(DEFAULT_FIND_RECORDS_LIMIT);
    if !(1..=MAX_FIND_RECORDS_LIMIT).contains(&limit) {
        return Err(ToolError::InvalidArguments(format!(
            "limit must be between 1 and {MAX_FIND_RECORDS_LIMIT}"
        )));
    }
    let mut candidates = Vec::new();
    let mut truncated = false;
    for summary in repository.list_blueprints().await? {
        // The list is full and known to be cut short.
        if truncated {
            break;
        }
        if summary.kind != BlueprintKind::Record.as_str() {
            continue;
        }
        // Searches run on a blueprint's latest published revision.
        let Some(blueprint) = repository.get_blueprint_by_code(&summary.code).await? else {
            continue;
        };
        // One past what's left is enough to tell the list was truncated.
        let room = MAX_FIND_RECORDS_CANDIDATES - candidates.len() + 1;
        let ids = repository
            .text_query_record_ids(&blueprint, None, &query, room as i64)
            .await?;
        for id in ids {
            if candidates.len() == MAX_FIND_RECORDS_CANDIDATES {
                truncated = true;
                break;
            }
            candidates.push((
                id,
                blueprint.blueprint.code.clone(),
                blueprint.blueprint.name.clone(),
            ));
        }
    }
    let ids = candidates.iter().map(|(id, _, _)| *id).collect::<Vec<_>>();
    let readable = repository
        .authorized_record_ids(actor, workspace, Permission::RecordsRead, &ids)
        .await?;
    let labels = repository
        .record_labels(
            &ids.into_iter()
                .filter(|id| readable.contains(id))
                .collect::<Vec<_>>(),
        )
        .await?
        .into_iter()
        .map(|label| (label.id, label.display))
        .collect::<HashMap<_, _>>();
    let wanted = query.to_lowercase();
    let mut items = candidates
        .into_iter()
        .filter_map(|(id, blueprint_code, blueprint_name)| {
            let display = labels.get(&id)?;
            let label = display
                .get(DEFAULT_CONTEXT_CODE)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_lowercase();
            // Exact label matches first, then labels that start with the text.
            let rank = if label == wanted {
                0
            } else if label.starts_with(&wanted) {
                1
            } else {
                2
            };
            Some((rank, json!({"id": id, "blueprint_code": blueprint_code, "blueprint_name": blueprint_name, "display": display})))
        })
        .collect::<Vec<_>>();
    items.sort_by_key(|(rank, _)| *rank);
    let total_matches = items.len();
    truncated |= total_matches > limit;
    Ok(json!({
        "items": items.into_iter().take(limit).map(|(_, item)| item).collect::<Vec<_>>(),
        "total_matches": total_matches,
        "truncated": truncated,
    }))
}

pub(super) async fn search_records(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint: crate::model::SearchBlueprint,
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        filters: Vec<crate::model::SearchFilter>,
        #[serde(default)]
        relationship_filters: Vec<crate::model::RelationshipFilter>,
        #[serde(default)]
        system_tags: Vec<String>,
        #[serde(default)]
        outdated: bool,
        #[serde(default)]
        sort: Option<crate::model::SearchSort>,
        #[serde(default)]
        context_code: Option<String>,
        #[serde(default)]
        page: crate::model::SearchPage,
    }

    let input: Input = decode(arguments)?;
    let limit = input.page.size.unwrap_or(DEFAULT_PAGE_SIZE);
    if limit == 0 || limit > DEFAULT_RECORD_PAGE_SIZE {
        return Err(ToolError::InvalidArguments(format!(
            "page.size must be between 1 and {DEFAULT_RECORD_PAGE_SIZE}"
        )));
    }
    let scope = agent_search_scope(
        repository,
        actor,
        &input.blueprint,
        input.query.as_deref(),
        &input.filters,
        &input.relationship_filters,
        input.context_code.as_deref(),
    )
    .await?;
    // Like the Explorer, count only for a first page, and only so far.
    let response = repository
        .search_page(
            &scope,
            SearchPageRequest {
                code: &input.blueprint.code,
                system_tags: &input.system_tags,
                outdated: input.outdated,
                export_status: None,
                data_quality: None,
                sort: input.sort.as_ref(),
                cursor: input.page.cursor.as_deref(),
                limit: limit.into(),
                loaded_filter_matches: MAX_LOADED_FILTER_MATCHES,
                include_total: true,
                include_previews: true,
            },
            &|_| {},
        )
        .await?;
    Ok(serde_json::to_value(response).expect("models serialize"))
}

pub(super) async fn create_saved_search(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        name: String,
        blueprint: String,
        description: Option<String>,
        visibility: Option<String>,
        version: Option<i64>,
        #[serde(default)]
        all_versions: bool,
        query: Option<String>,
        #[serde(default, rename = "attributeFilters")]
        attribute_filters: Vec<crate::model::SearchFilter>,
        #[serde(default, rename = "relationshipFacets")]
        relationship_facets: Vec<SavedSearchRelationshipFacet>,
    }
    let input: Input = decode(arguments)?;
    let name = input.name.trim();
    let blueprint = input.blueprint.trim();
    let visibility = input
        .visibility
        .as_deref()
        .unwrap_or(DEFAULT_SAVED_SEARCH_VISIBILITY);
    if !valid_saved_search_input(SavedSearchInput {
        name,
        description: input.description.as_deref(),
        visibility,
        blueprint,
        query: input.query.as_deref(),
        attribute_filters: &input.attribute_filters,
        relationship_facets: &input.relationship_facets,
    }) || input.version.is_some_and(|v| v <= 0)
        || (input.version.is_some() && input.all_versions)
    {
        return Err(ToolError::InvalidArguments(
            "invalid saved search input".to_owned(),
        ));
    }
    check_saved_search_filters(
        repository,
        actor,
        blueprint,
        input.version,
        &input.attribute_filters,
        &input.relationship_facets,
    )
    .await?;
    let mut state = json!({"blueprint": blueprint});
    if let Some(version) = input.version {
        state["version"] = json!(version);
    }
    if input.all_versions {
        state["allVersions"] = json!(true);
    }
    if let Some(query) = input
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
    {
        state["query"] = json!(query);
    }
    if !input.attribute_filters.is_empty() {
        state["attributeFilters"] = attribute_filters_state(&input.attribute_filters);
    }
    if !input.relationship_facets.is_empty() {
        state["relationshipFacets"] = relationship_facets_state(&input.relationship_facets);
    }
    check_saved_search_state_size(&state)?;
    let view = repository
        .create_saved_view(
            actor,
            Some(name),
            input.description.as_deref(),
            SavedViewVisibility::parse(visibility).expect("valid_saved_search_input checked it"),
            &state,
        )
        .await?;
    Ok(
        json!({"id": view.id, "name": view.name, "url": format!("/explore?savedView={}", view.id), "visibility": view.visibility}),
    )
}

pub(super) async fn update_saved_search(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        saved_view_id: Uuid,
        name: Option<String>,
        description: Option<String>,
        visibility: Option<String>,
        blueprint: Option<String>,
        version: Option<i64>,
        all_versions: Option<bool>,
        query: Option<String>,
        #[serde(rename = "attributeFilters")]
        attribute_filters: Option<Vec<crate::model::SearchFilter>>,
        #[serde(rename = "relationshipFacets")]
        relationship_facets: Option<Vec<SavedSearchRelationshipFacet>>,
    }
    if arguments.as_object().is_none_or(|fields| fields.len() <= 1) {
        return Err(ToolError::InvalidArguments(
            "provide at least one saved search change".to_owned(),
        ));
    }
    let input: Input = decode(arguments)?;
    let existing = owned_saved_search(repository, actor, input.saved_view_id).await?;
    let name = input
        .name
        .as_deref()
        .unwrap_or(existing.name.as_deref().unwrap_or(""))
        .trim();
    let description = input
        .description
        .as_deref()
        .or(existing.description.as_deref());
    let visibility = input
        .visibility
        .as_deref()
        .unwrap_or(existing.visibility.as_str());
    let blueprint = input
        .blueprint
        .as_deref()
        .unwrap_or_else(|| existing.state["blueprint"].as_str().unwrap_or(""))
        .trim()
        .to_owned();
    if !valid_saved_search_input(SavedSearchInput {
        name,
        description,
        visibility,
        blueprint: &blueprint,
        query: input.query.as_deref(),
        attribute_filters: input.attribute_filters.as_deref().unwrap_or_default(),
        relationship_facets: input.relationship_facets.as_deref().unwrap_or_default(),
    }) || input.version.is_some_and(|version| version <= 0)
    {
        return Err(ToolError::InvalidArguments(
            "invalid saved search input".to_owned(),
        ));
    }
    let changes_blueprint = blueprint != existing.state["blueprint"].as_str().unwrap_or("");
    if (changes_blueprint
        || input
            .version
            .is_some_and(|version| existing.state["version"] != json!(version))
        || input.all_versions == Some(true))
        && ((input.attribute_filters.is_none() && existing.state.get("attributeFilters").is_some())
            || (input.relationship_facets.is_none()
                && existing.state.get("relationshipFacets").is_some()))
    {
        return Err(ToolError::InvalidArguments("specify attributeFilters and relationshipFacets when changing blueprint or version to replace or clear old filters".to_owned()));
    }
    let mut state = existing.state.as_object().cloned().unwrap_or_default();
    let mut set = |field: &str, value: Option<Value>| {
        match value {
            Some(value) => state.insert(field.to_owned(), value),
            None => state.remove(field),
        };
    };
    set("blueprint", Some(json!(blueprint)));
    if changes_blueprint {
        // Both belong to the blueprint they were chosen for.
        set("version", None);
        set("sort", None);
    }
    if let Some(version) = input.version {
        set("version", Some(json!(version)));
        set("allVersions", None);
    }
    if let Some(all_versions) = input.all_versions {
        set("allVersions", all_versions.then(|| json!(true)));
        if all_versions {
            set("version", None);
        }
    }
    if let Some(query) = input.query.as_deref().map(str::trim) {
        set("query", (!query.is_empty()).then(|| json!(query)));
    }
    if let Some(filters) = input.attribute_filters.as_deref() {
        set(
            "attributeFilters",
            (!filters.is_empty()).then(|| attribute_filters_state(filters)),
        );
    }
    if let Some(facets) = input.relationship_facets.as_deref() {
        set(
            "relationshipFacets",
            (!facets.is_empty()).then(|| relationship_facets_state(facets)),
        );
    }
    let state = Value::Object(state);
    check_saved_search_filters(
        repository,
        actor,
        &blueprint,
        state.get("version").and_then(Value::as_i64),
        input.attribute_filters.as_deref().unwrap_or_default(),
        input.relationship_facets.as_deref().unwrap_or_default(),
    )
    .await?;
    check_saved_search_state_size(&state)?;
    let view = repository
        .update_saved_view(
            actor,
            input.saved_view_id,
            name,
            description,
            SavedViewVisibility::parse(visibility).expect("valid_saved_search_input checked it"),
            &state,
        )
        .await?
        .ok_or(RepositoryError::NotFound("saved search"))?;
    Ok(
        json!({"id":view.id,"name":view.name,"url":format!("/explore?savedView={}",view.id),"visibility":view.visibility,"state":view.state}),
    )
}

//! Running mutation tools.

use super::*;

pub async fn execute_mutation(
    repository: &AttricatRepository,
    actor: Uuid,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
    use crate::model::{CreateAttributeContext, CreateBlueprint, SearchBlueprint};
    let result = match name {
        "create_blueprint_revision" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                blueprint_id: Uuid,
                definition: String,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .create_blueprint_revision(
                        input.blueprint_id,
                        CreateBlueprint {
                            definition: input.definition,
                        },
                    )
                    .await?,
            )
            .expect("models serialize")
        }
        "publish_blueprint" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                blueprint_id: Uuid,
                version: i64,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .publish_blueprint_revision(input.blueprint_id, input.version)
                    .await?,
            )
            .expect("models serialize")
        }
        "create_blueprint" => {
            let input: CreateBlueprint = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .create_blueprint(input)
                    .await?,
            )
            .expect("models serialize")
        }
        "create_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                blueprint: SearchBlueprint,
                #[serde(default)]
                values: Vec<crate::model::NewAttributeValue>,
                #[serde(default)]
                system_tags: Vec<String>,
                #[serde(default = "empty_object")]
                system_metadata: Value,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .create_record(
                        crate::model::CreateRecordFormRequest {
                            blueprint: input.blueprint,
                            values: input.values,
                            files: Vec::new(),
                            system_tags: input.system_tags,
                            system_metadata: input.system_metadata,
                        },
                        None,
                    )
                    .await?,
            )
            .expect("models serialize")
        }
        "delete_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                expected_updated_at: Option<DateTime<Utc>>,
            }
            let input: Input = decode(arguments)?;
            AttricatMutationService::new(repository)
                .delete_record_checked(input.record_id, input.expected_updated_at)
                .await?;
            json!({"deleted": true})
        }
        "apply_record_batch" => {
            let input: crate::model::RecordBatchRequest = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .apply_record_batch(input, None)
                    .await?,
            )
            .expect("batch results serialize")
        }
        "set_record_values" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                expected_updated_at: Option<DateTime<Utc>>,
                values: Vec<crate::model::NewAttributeValue>,
            }
            let input: Input = decode(arguments)?;
            if input.values.is_empty()
                || input
                    .values
                    .iter()
                    .any(|value| !matches!(value, crate::model::NewAttributeValue::Scalar { .. }))
            {
                return Err(ToolError::InvalidArguments(
                    "values must contain at least one scalar attribute value".to_owned(),
                ));
            }
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .append_values(
                        input.record_id,
                        crate::model::AppendAttributeValues {
                            expected_updated_at: input.expected_updated_at,
                            values: input.values,
                        },
                    )
                    .await?,
            )
            .expect("attribute values serialize")
        }
        "remove_record_values" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                expected_updated_at: Option<DateTime<Utc>>,
                remove_values: Vec<crate::model::AttributeValueSelector>,
            }
            let input: Input = decode(arguments)?;
            if input.remove_values.is_empty()
                || input.remove_values.len() > MAX_REMOVE_VALUES
                || input
                    .remove_values
                    .iter()
                    .any(|value| value.attribute_code.is_empty())
                || input
                    .remove_values
                    .iter()
                    .map(|value| (&value.attribute_code, value.context_id))
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != input.remove_values.len()
            {
                return Err(ToolError::InvalidArguments(format!(
                    "remove_values must contain 1 to {MAX_REMOVE_VALUES} distinct attribute/context selectors"
                )));
            }
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .update_record(
                        input.record_id,
                        crate::model::UpdateRecordFormRequest {
                            expected_updated_at: input.expected_updated_at,
                            values: vec![],
                            relationships: vec![],
                            remove_values: input.remove_values,
                            system_tags: None,
                            system_metadata: None,
                        },
                    )
                    .await?,
            )
            .expect("record serializes")
        }
        "restore_record_value" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                history_id: Uuid,
                expected_updated_at: Option<DateTime<Utc>>,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .restore_value_checked(
                        input.record_id,
                        input.history_id,
                        input.expected_updated_at,
                    )
                    .await?,
            )
            .expect("value serializes")
        }
        "replace_record_relationships" | "remove_record_relationships" => {
            let (record_id, relationships, expected_updated_at) =
                decode_relationship_mutation(arguments, name == "remove_record_relationships")?;
            let updated = AttricatMutationService::new(repository)
                .mutate_relationships_checked(
                    record_id,
                    crate::model::RelationshipMutation { relationships },
                    name == "replace_record_relationships",
                    expected_updated_at,
                )
                .await?;
            serde_json::to_value(updated).expect("relationship values serialize")
        }
        "migrate_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                expected_updated_at: Option<DateTime<Utc>>,
                #[serde(default)]
                values: Vec<crate::model::NewAttributeValue>,
                #[serde(default)]
                relationships: Vec<crate::model::RelationshipTargets>,
                #[serde(default)]
                discard_attributes: Vec<String>,
            }
            let input: Input = decode(arguments)?;
            let preview = repository.preview_record_migration(input.record_id).await?;
            if preview.status != RecordMigrationStatus::Ready
                && input.values.is_empty()
                && input.relationships.is_empty()
                && input.discard_attributes.is_empty()
            {
                json!({
                    "migrated": false,
                    "status": preview.status,
                    "source_version": preview.source_version,
                    "target_version": preview.target.blueprint.version,
                    "issues": preview.issues,
                })
            } else {
                let record = AttricatMutationService::new(repository)
                    .migrate_record_checked(
                        input.record_id,
                        crate::model::MigrateRecordRequest {
                            migration_id: preview.migration_id,
                            expected_target_version: preview.target.blueprint.version,
                            values: input.values,
                            relationships: input.relationships,
                            discard_attributes: input.discard_attributes,
                            remove_values: Vec::new(),
                            files: Vec::new(),
                            removal_policy: None,
                        },
                        input.expected_updated_at,
                    )
                    .await?;
                json!({"migrated": true, "record": record})
            }
        }
        "publish_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                context_id: Uuid,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .publish_record(input.record_id, input.context_id)
                    .await?,
            )
            .expect("publication status serializes")
        }
        "unpublish_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                context_id: Uuid,
            }
            let input: Input = decode(arguments)?;
            AttricatMutationService::new(repository)
                .unpublish_record(input.record_id, input.context_id)
                .await?;
            json!({"unpublished": true})
        }
        "publish_record_to_all_channels" => {
            let record_id = parse_uuid(&arguments, "record_id")?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .publish_record_all_channels(record_id)
                    .await?,
            )
            .expect("publication statuses serialize")
        }
        "link_file" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                attribute_code: String,
                file_id: Uuid,
                context_id: Option<Uuid>,
                expected_updated_at: Option<DateTime<Utc>>,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .link_file_checked(
                        input.record_id,
                        &input.attribute_code,
                        input.context_id,
                        input.file_id,
                        input.expected_updated_at,
                    )
                    .await?,
            )
            .expect("file metadata serializes")
        }
        "create_saved_search" => {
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
            let Some(current) = repository.get_blueprint_by_code(blueprint).await? else {
                return Err(unknown_blueprint(repository, blueprint).await);
            };
            let source = if let Some(version) = input.version {
                repository
                    .get_published_blueprint_by_code_and_version(blueprint, version)
                    .await?
                    .ok_or(RepositoryError::NotFound("published blueprint version"))?
            } else {
                current
            };
            for filter in &input.attribute_filters {
                repository
                    .resolve_search_filter(&source, filter, actor)
                    .await?;
            }
            for facet in &input.relationship_facets {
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
                state["attributeFilters"] = json!(input.attribute_filters.iter().map(|filter| json!({"field":filter.field,"operator":filter.operator,"value":filter.value})).collect::<Vec<_>>());
            }
            if !input.relationship_facets.is_empty() {
                state["relationshipFacets"] = json!(
                    input
                        .relationship_facets
                        .iter()
                        .map(SavedSearchRelationshipFacet::state)
                        .collect::<Vec<_>>()
                );
            }
            check_saved_search_state_size(&state)?;
            let view = repository
                .create_saved_view(
                    actor,
                    Some(name),
                    input.description.as_deref(),
                    visibility,
                    &state,
                )
                .await?;
            json!({"id": view.id, "name": view.name, "url": format!("/?savedView={}", view.id), "visibility": view.visibility})
        }
        "update_saved_search" => {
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
            let existing = repository
                .get_saved_view(actor, input.saved_view_id, false)
                .await?
                .filter(|view| view.owner_user_id == actor && view.kind == EXPLORER_SEARCH_KIND)
                .ok_or(RepositoryError::NotFound("saved search"))?;
            let name = input
                .name
                .as_deref()
                .unwrap_or(existing.name.as_deref().unwrap_or(""))
                .trim();
            let description = input
                .description
                .as_deref()
                .or(existing.description.as_deref());
            let visibility = input.visibility.as_deref().unwrap_or(&existing.visibility);
            let mut state = existing.state.clone();
            let blueprint = input
                .blueprint
                .as_deref()
                .unwrap_or_else(|| state["blueprint"].as_str().unwrap_or(""))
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
            if (blueprint != existing.state["blueprint"].as_str().unwrap_or("")
                || input
                    .version
                    .is_some_and(|version| existing.state["version"] != json!(version))
                || input.all_versions == Some(true))
                && ((input.attribute_filters.is_none()
                    && existing.state.get("attributeFilters").is_some())
                    || (input.relationship_facets.is_none()
                        && existing.state.get("relationshipFacets").is_some()))
            {
                return Err(ToolError::InvalidArguments("specify attributeFilters and relationshipFacets when changing blueprint or version to replace or clear old filters".to_owned()));
            }
            state["blueprint"] = json!(blueprint);
            if let Some(version) = input.version {
                state["version"] = json!(version);
                state.as_object_mut().unwrap().remove("allVersions");
            }
            if let Some(all_versions) = input.all_versions {
                if all_versions {
                    state["allVersions"] = json!(true);
                    state.as_object_mut().unwrap().remove("version");
                } else {
                    state.as_object_mut().unwrap().remove("allVersions");
                }
            }
            if let Some(query) = input.query {
                if query.trim().is_empty() {
                    state.as_object_mut().unwrap().remove("query");
                } else {
                    state["query"] = json!(query.trim());
                }
            }
            if let Some(filters) = input.attribute_filters.as_ref() {
                if filters.is_empty() {
                    state.as_object_mut().unwrap().remove("attributeFilters");
                } else {
                    state["attributeFilters"] = json!(filters.iter().map(|filter| json!({"field":filter.field,"operator":filter.operator,"value":filter.value})).collect::<Vec<_>>());
                }
            }
            if let Some(facets) = input.relationship_facets.as_ref() {
                if facets.is_empty() {
                    state.as_object_mut().unwrap().remove("relationshipFacets");
                } else {
                    state["relationshipFacets"] = json!(
                        facets
                            .iter()
                            .map(SavedSearchRelationshipFacet::state)
                            .collect::<Vec<_>>()
                    );
                }
            }
            let Some(current) = repository.get_blueprint_by_code(&blueprint).await? else {
                return Err(unknown_blueprint(repository, &blueprint).await);
            };
            let source = if let Some(version) = state.get("version").and_then(Value::as_i64) {
                repository
                    .get_published_blueprint_by_code_and_version(&blueprint, version)
                    .await?
                    .ok_or(RepositoryError::NotFound("published blueprint version"))?
            } else {
                current
            };
            if let Some(filters) = input.attribute_filters.as_ref() {
                for filter in filters {
                    repository
                        .resolve_search_filter(&source, filter, actor)
                        .await?;
                }
            }
            if let Some(facets) = input.relationship_facets.as_ref() {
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
            }
            check_saved_search_state_size(&state)?;
            let view = repository
                .update_saved_view(
                    actor,
                    input.saved_view_id,
                    name,
                    description,
                    visibility,
                    &state,
                )
                .await?
                .ok_or(RepositoryError::NotFound("saved search"))?;
            json!({"id":view.id,"name":view.name,"url":format!("/?savedView={}",view.id),"visibility":view.visibility,"state":view.state})
        }
        "update_record_annotations" => {
            let edit = AnnotationEdit::from_arguments(&arguments)?;
            let record_id = parse_uuid(&arguments, "record_id")?;
            let expected_updated_at: Option<DateTime<Utc>> = decode(
                arguments
                    .get("expected_updated_at")
                    .cloned()
                    .unwrap_or(Value::Null),
            )?;
            let service = AttricatMutationService::new(repository);
            let record = match edit {
                AnnotationEdit::Patch(patch) => {
                    service
                        .patch_record_annotations(record_id, &patch, expected_updated_at)
                        .await?
                }
                AnnotationEdit::Replace {
                    system_tags,
                    system_metadata,
                } => {
                    service
                        .update_record(
                            record_id,
                            crate::model::UpdateRecordFormRequest {
                                expected_updated_at,
                                values: vec![],
                                relationships: vec![],
                                remove_values: vec![],
                                system_tags,
                                system_metadata,
                            },
                        )
                        .await?
                }
            };
            serde_json::to_value(record).expect("record serializes")
        }
        "update_context" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                context_id: Uuid,
                parent_id: Uuid,
                data: Value,
            }
            let input: Input = decode(arguments)?;
            if !input.data.is_object() {
                return Err(ToolError::InvalidArguments("data must be an object".into()));
            }
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .update_context(
                        input.context_id,
                        crate::model::UpdateAttributeContext {
                            parent_id: input.parent_id,
                            data: input.data,
                        },
                    )
                    .await?,
            )
            .expect("context serializes")
        }
        "delete_context" => {
            AttricatMutationService::new(repository)
                .delete_context(parse_uuid(&arguments, "context_id")?)
                .await?;
            json!({"deleted":true})
        }
        "duplicate_record" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                #[serde(default)]
                values: Vec<crate::model::NewAttributeValue>,
            }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .duplicate_record(input.record_id, input.values)
                    .await?,
            )
            .expect("record serializes")
        }
        "add_record_comment" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                body: String,
            }
            let input: Input = decode(arguments)?;
            repository
                .create_record_comment(input.record_id, actor, &input.body)
                .await?;
            json!({"commented": true})
        }
        "mark_notifications_read" => {
            let read = arguments
                .get("read")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let updated = repository
                .set_notifications_read(actor, &notification_ids(&arguments)?, read)
                .await?;
            json!({"updated": updated, "read": read})
        }
        "mark_all_notifications_read" => {
            let _: EmptyInput = decode(arguments)?;
            json!({"updated": repository.mark_all_notifications_read(actor, None).await?})
        }
        "delete_notifications" => {
            let deleted = repository
                .delete_notifications(actor, &notification_ids(&arguments)?)
                .await?;
            json!({"deleted": deleted})
        }
        "acknowledge_rule_finding" => serde_json::to_value(
            repository
                .acknowledge_rule_finding(parse_uuid(&arguments, "finding_id")?)
                .await?,
        )
        .expect("finding serializes"),
        "create_context" => {
            let input: CreateAttributeContext = decode(arguments)?;
            serde_json::to_value(
                AttricatMutationService::new(repository)
                    .create_context(input)
                    .await?,
            )
            .expect("models serialize")
        }
        _ => return Err(ToolError::UnknownTool(name.to_owned())),
    };
    Ok(committed_result(result))
}

/// The result of a mutation that has already committed. Reporting one too large
/// to show as a failure would tell the model nothing changed, inviting it to
/// apply the same change again.
pub(super) fn committed_result(result: Value) -> Value {
    bounded(result).unwrap_or_else(|_| {
        json!({
            "applied": true,
            "result_omitted": "The change was saved, but its result is too large to show. Read the affected records if you need their current values."
        })
    })
}

pub(super) fn decode_relationship_mutation(
    arguments: Value,
    removing: bool,
) -> Result<RelationshipMutationInput, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
        relationships: Vec<crate::model::RelationshipTargets>,
    }
    let input: Input = decode(arguments)?;
    if input.relationships.is_empty() || input.relationships.len() > MAX_RELATIONSHIP_SETS {
        return Err(ToolError::InvalidArguments(format!(
            "relationships must contain 1 to {MAX_RELATIONSHIP_SETS} sets"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for relationship in &input.relationships {
        let Some(code) = relationship
            .attribute_code
            .as_deref()
            .filter(|code| !code.is_empty())
        else {
            return Err(ToolError::InvalidArguments(
                "attribute_code is required".into(),
            ));
        };
        if relationship.attribute_id.is_some()
            || relationship.target_record_ids.len() > MAX_RELATIONSHIP_TARGETS
            || (removing && relationship.target_record_ids.is_empty())
            || !seen.insert((code.to_owned(), relationship.context_id))
            || relationship
                .target_record_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != relationship.target_record_ids.len()
        {
            return Err(ToolError::InvalidArguments(format!(
                "relationship sets require unique attribute/context and at most {MAX_RELATIONSHIP_TARGETS} unique targets (nonempty when removing)"
            )));
        }
    }
    Ok((
        input.record_id,
        input.relationships,
        input.expected_updated_at,
    ))
}

/// An unknown blueprint code names the record blueprints that do exist, so
/// the model can correct the call without listing blueprints first.
pub(super) async fn unknown_blueprint(repository: &AttricatRepository, code: &str) -> ToolError {
    let blueprints = match repository.list_blueprints().await {
        Ok(blueprints) => blueprints,
        Err(error) => return error.into(),
    };
    let known = blueprints
        .iter()
        .filter(|blueprint| blueprint.kind == "record")
        .map(|blueprint| format!("{} ({})", blueprint.code, blueprint.name))
        .collect::<Vec<_>>();
    let more = known.len().saturating_sub(MAX_NAMED_BLUEPRINTS);
    let mut listed = known
        .into_iter()
        .take(MAX_NAMED_BLUEPRINTS)
        .collect::<Vec<_>>()
        .join(", ");
    if listed.is_empty() {
        listed = "none".to_owned();
    } else if more > 0 {
        listed.push_str(&format!(", and {more} more (use list_blueprints)"));
    }
    ToolError::InvalidArguments(format!(
        "blueprint '{code}' does not exist; record blueprints: {listed}"
    ))
}

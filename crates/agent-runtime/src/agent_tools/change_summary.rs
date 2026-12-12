//! Human-readable summaries of proposed changes, and the record versions they pin.

use super::*;

/// A concise, durable explanation shown to the approver before any mutation
/// reaches a repository method.
pub fn change_summary(name: &str, arguments: &Value) -> Result<String, ToolError> {
    change_summary_named(name, arguments, &HashMap::new())
}

/// [`change_summary`] with the display names from [`change_names`], so the
/// approver sees what each ID refers to.
pub fn change_summary_named(
    name: &str,
    arguments: &Value,
    names: &HashMap<String, String>,
) -> Result<String, ToolError> {
    let named = |path: &str| -> Result<String, ToolError> {
        Ok(named_id(names, required_string(arguments, path)?))
    };
    match name {
        "create_blueprint" => {
            Ok("Create a blueprint from the supplied YAML definition.".to_owned())
        }
        "create_blueprint_revision" => Ok(format!(
            "Create a new draft revision for blueprint {}.",
            named("blueprint_id")?
        )),
        "publish_blueprint" => Ok(format!(
            "Publish blueprint {} version {}.",
            named("blueprint_id")?,
            arguments
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(|| ToolError::InvalidArguments(
                    "version is required and must be an integer".to_owned()
                ))?
        )),
        "archive_blueprint" => Ok(format!(
            "Archive blueprint {}: stop offering it for new records.",
            named("blueprint_id")?
        )),
        "start_blueprint_migration" => {
            let version = arguments
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(|| {
                    ToolError::InvalidArguments("version is required and must be an integer".into())
                })?;
            let archived = if arguments
                .get("archive_removed_values")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                " Values of attributes the revision removes are archived."
            } else {
                ""
            };
            Ok(format!(
                "Migrate every record of blueprint {} on an older revision to version {version}.{archived}",
                named("blueprint_id")?
            ))
        }
        "restore_blueprint" => Ok(format!(
            "Restore archived blueprint {}.",
            named("blueprint_id")?
        )),
        "create_record" => Ok(format!(
            "Create a record of blueprint {}.",
            required_string(arguments, "blueprint.code")?,
        )),
        "delete_record" => Ok(format!("Delete record {}.", named("record_id")?)),
        "apply_record_batch" => {
            let operations = arguments
                .get("operations")
                .and_then(Value::as_array)
                .filter(|operations| !operations.is_empty())
                .ok_or_else(|| {
                    ToolError::InvalidArguments("operations must be a non-empty array".into())
                })?;
            let steps = operations
                .iter()
                .enumerate()
                .map(|(index, operation)| {
                    let record = operation.get("record_id").and_then(Value::as_str);
                    Ok(match operation.get("op").and_then(Value::as_str) {
                        Some("create") => format!(
                            "{}. create {} record{}",
                            index + 1,
                            required_string(operation, "blueprint.code")?,
                            record.map(|id| format!(" {id}")).unwrap_or_default()
                        ),
                        Some(op @ ("update" | "delete")) => format!(
                            "{}. {op} record {}",
                            index + 1,
                            named_id(names, required_string(operation, "record_id")?)
                        ),
                        _ => {
                            return Err(ToolError::InvalidArguments(
                                "each operation needs op create, update, or delete".into(),
                            ));
                        }
                    })
                })
                .collect::<Result<Vec<_>, ToolError>>()?;
            Ok(format!(
                "Apply {} changes together; all succeed or none do: {}.",
                operations.len(),
                steps.join("; ")
            ))
        }
        "duplicate_record" => Ok(format!("Duplicate record {}.", named("record_id")?)),
        "add_record_comment" => {
            let body = required_string(arguments, "body")?;
            let mut excerpt: String = body.chars().take(COMMENT_SUMMARY_EXCERPT_CHARS).collect();
            if excerpt.len() < body.len() {
                excerpt.push('…');
            }
            Ok(format!(
                "Comment on record {} as the user who started this conversation: \"{excerpt}\"",
                named("record_id")?
            ))
        }
        "mark_notifications_read" => {
            let count = notification_ids(arguments)?.len();
            let state = if arguments.get("read").and_then(Value::as_bool) == Some(false) {
                "unread"
            } else {
                "read"
            };
            Ok(format!(
                "Mark {count} notification{} in your inbox as {state}.",
                if count == 1 { "" } else { "s" }
            ))
        }
        "mark_all_notifications_read" => {
            Ok("Mark all of your unread notifications as read.".to_owned())
        }
        "delete_notifications" => {
            let count = notification_ids(arguments)?.len();
            Ok(format!(
                "Permanently delete {count} notification{} from your inbox.",
                if count == 1 { "" } else { "s" }
            ))
        }
        "acknowledge_rule_finding" => Ok(format!(
            "Acknowledge rule finding {}.",
            required_string(arguments, "finding_id")?
        )),
        "set_record_values" => Ok(format!(
            "Set attribute values on record {}.",
            named("record_id")?
        )),
        crate::bulk_edits::TOOL => crate::bulk_edits::change_summary(arguments),
        crate::extension_actions::RUN_TOOL => crate::extension_actions::change_summary(arguments),
        "update_record_annotations" => Ok(format!(
            "{} on record {}.",
            AnnotationEdit::from_arguments(arguments)?.summary(),
            named("record_id")?
        )),
        "update_context" => Ok(format!(
            "Replace parent and data on context {}.",
            named("context_id")?
        )),
        "delete_context" => Ok(format!("Delete context {}.", named("context_id")?)),
        "remove_record_values" => Ok(format!(
            "Remove {} scalar overrides on record {}.",
            arguments
                .get("remove_values")
                .and_then(Value::as_array)
                .ok_or_else(|| ToolError::InvalidArguments(
                    "remove_values must be an array".into()
                ))?
                .len(),
            named("record_id")?
        )),
        "restore_record_value" => Ok(format!(
            "Restore history entry {} on record {}.",
            required_string(arguments, "history_id")?,
            named("record_id")?
        )),
        "replace_record_relationships" | "remove_record_relationships" => {
            let action = if name == "replace_record_relationships" {
                "Replace"
            } else {
                "Remove"
            };
            let relationships = arguments
                .get("relationships")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    ToolError::InvalidArguments("relationships must be an array".into())
                })?;
            let details = relationships
                .iter()
                .map(|relationship| {
                    let code = relationship
                        .get("attribute_code")
                        .and_then(Value::as_str)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("attribute_code is required".into())
                        })?;
                    let count = relationship
                        .get("target_record_ids")
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            ToolError::InvalidArguments("target_record_ids must be an array".into())
                        })?
                        .len();
                    Ok(format!("{code} ({count} targets)"))
                })
                .collect::<Result<Vec<_>, ToolError>>()?;
            Ok(format!(
                "{action} relationship targets on record {}: {}.",
                named("record_id")?,
                details.join(", ")
            ))
        }
        "migrate_record" => Ok(format!(
            "Upgrade record {} to its latest published blueprint revision.",
            named("record_id")?
        )),
        "publish_record" => Ok(format!(
            "Publish record {} to channel {}.",
            named("record_id")?,
            named("context_id")?,
        )),
        "unpublish_record" => Ok(format!(
            "Unpublish record {} from channel {}.",
            named("record_id")?,
            named("context_id")?,
        )),
        "publish_record_to_all_channels" => Ok(format!(
            "Publish record {} to all enabled channels.",
            named("record_id")?,
        )),
        "link_file" => Ok(format!(
            "Attach file {} to attribute '{}' on record {}.",
            required_string(arguments, "file_id")?,
            required_string(arguments, "attribute_code")?,
            named("record_id")?,
        )),
        "create_context" => Ok(format!(
            "Create attribute context '{}'.",
            required_string(arguments, "code")?
        )),
        "update_saved_search" => Ok(format!(
            "Update saved Explorer search {} ({} specified fields; {} attribute-filter and {} relationship-facet entries supplied).",
            required_string(arguments, "saved_view_id")?,
            arguments
                .as_object()
                .map_or(0, |fields| fields.len().saturating_sub(1)),
            arguments
                .get("attributeFilters")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            arguments
                .get("relationshipFacets")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
        )),
        "create_saved_search" => Ok(format!(
            "Save {} Explorer search '{}' for blueprint '{}' with {} attribute filters and {} relationship facets.",
            arguments
                .get("visibility")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_SAVED_SEARCH_VISIBILITY),
            required_string(arguments, "name")?,
            required_string(arguments, "blueprint")?,
            arguments
                .get("attributeFilters")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            arguments
                .get("relationshipFacets")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
        )),
        _ => Err(ToolError::UnknownTool(name.to_owned())),
    }
}

pub(super) fn named_id(names: &HashMap<String, String>, id: &str) -> String {
    match names.get(id) {
        Some(name) => format!("{name} ({id})"),
        None => id.to_owned(),
    }
}

/// Display names for the record, context and blueprint IDs a proposed
/// mutation names, for [`change_summary_named`]. Only names the initiating
/// user may read are returned; other IDs stay bare.
pub async fn change_names(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    name: &str,
    arguments: &Value,
) -> Result<HashMap<String, String>, RepositoryError> {
    let uuid_at = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<Uuid>().ok())
    };
    let mut record_ids: Vec<Uuid> = uuid_at(arguments, "record_id").into_iter().collect();
    if name == "apply_record_batch" {
        record_ids.extend(
            arguments
                .get("operations")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|operation| operation.get("op").and_then(Value::as_str) != Some("create"))
                .filter_map(|operation| uuid_at(operation, "record_id")),
        );
    }
    record_ids.sort_unstable();
    record_ids.dedup();
    let mut names = HashMap::new();
    let readable = repository
        .authorized_record_ids(actor, workspace, Permission::RecordsRead, &record_ids)
        .await?;
    if !repository
        .principal_token_permits(
            tool_actor(repository, actor),
            workspace,
            Permission::RecordsRead,
        )
        .await?
    {
        record_ids.clear();
    }
    record_ids.retain(|id| readable.contains(id));
    for label in repository.record_labels(&record_ids).await? {
        let display = label
            .display
            .get(DEFAULT_CONTEXT_CODE)
            .and_then(Value::as_str)
            .filter(|display| !display.is_empty());
        names.insert(
            label.id.to_string(),
            match display {
                Some(display) => format!("{} '{display}'", label.blueprint_code),
                None => label.blueprint_code,
            },
        );
    }
    if let Some(context_id) = uuid_at(arguments, "context_id")
        && repository
            .principal_token_permits(
                tool_actor(repository, actor),
                workspace,
                Permission::ContextsRead,
            )
            .await?
        && let Some(context) = repository
            .list_authorized_contexts(actor, workspace)
            .await?
            .into_iter()
            .find(|context| context.id == context_id)
    {
        names.insert(context_id.to_string(), format!("'{}'", context.code));
    }
    if let Some(blueprint_id) = uuid_at(arguments, "blueprint_id")
        && repository
            .principal_may(
                tool_actor(repository, actor),
                workspace,
                Permission::BlueprintsRead,
                None,
                None,
            )
            .await?
        && let Some(blueprint) = repository
            .list_blueprints()
            .await?
            .into_iter()
            .find(|blueprint| blueprint.id == blueprint_id)
    {
        names.insert(blueprint_id.to_string(), format!("'{}'", blueprint.code));
    }
    Ok(names)
}

/// Records the record's current `updated_at` as `expected_updated_at` on a
/// proposed single-record mutation, or on each batch update and delete, that
/// does not already carry one. The approved write then fails with
/// `stale_record` instead of overwriting a change saved while it waited for
/// approval.
pub async fn pin_record_versions(
    repository: &AttricatRepository,
    name: &str,
    arguments: &mut Value,
) -> Result<(), RepositoryError> {
    let targets: Vec<&mut Value> = if VERSION_PINNED_TOOLS.contains(&name) {
        vec![arguments]
    } else if name == "apply_record_batch" {
        arguments
            .get_mut("operations")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .filter(|operation| {
                matches!(
                    operation.get("op").and_then(Value::as_str),
                    Some("update" | "delete")
                )
            })
            .collect()
    } else {
        return Ok(());
    };
    for target in targets {
        let Some(record_id) = target
            .get("record_id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<Uuid>().ok())
        else {
            continue;
        };
        let Some(fields) = target
            .as_object_mut()
            .filter(|fields| !fields.contains_key("expected_updated_at"))
        else {
            continue;
        };
        if let Some(record) = repository.get_record(record_id).await? {
            fields.insert("expected_updated_at".into(), json!(record.updated_at));
        }
    }
    Ok(())
}

//! Tools that read and change records, their values, relationships, files, publications and comments.

use super::*;
use crate::model::SearchBlueprint;

pub(super) async fn get_record_controls(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    struct Input {
        record_id: Uuid,
        context_id: Option<Uuid>,
    }
    let Input {
        record_id,
        context_id,
    } = decode(arguments)?;
    let transitions = repository
        .status_transition_access(record_id, context_id, tool_actor(repository, actor))
        .await?;
    Ok(json!({
        "transitions": transitions,
        "approvals": repository.record_approvals(record_id, None, MAX_RECORD_CONTROL_ITEMS).await?,
        "retention_holds": repository
            .record_retention_holds(record_id, None, MAX_RECORD_CONTROL_ITEMS)
            .await?,
    }))
}

pub(super) async fn get_record_publications(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(
        repository
            .publication_statuses(parse_uuid(&arguments, "record_id")?)
            .await?,
    )
    .expect("publication status serializes"))
}

pub(super) async fn get_record_publication_readiness(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(
        repository
            .publication_readiness(parse_uuid(&arguments, "record_id")?)
            .await?,
    )
    .expect("publication readiness serializes"))
}

pub(super) async fn get_record_changes(
    repository: &AttricatRepository,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
    let (record_id, limit, offset) = history_page_arguments(arguments)?;
    // Keep the same deleted/not-found behavior as the HTTP endpoints.
    repository
        .get_record(record_id)
        .await?
        .ok_or(RepositoryError::NotFound("record"))?;
    Ok(if name == "get_record_changes" {
        let (items, has_more) = repository
            .record_audit_changes_page(record_id, limit, offset)
            .await?;
        json!({"items":items,"next_offset":next_history_offset(has_more, offset, limit)})
    } else {
        let (items, has_more) = repository
            .value_history_page(record_id, limit, offset)
            .await?;
        json!({"items":items,"next_offset":next_history_offset(has_more, offset, limit)})
    })
}

pub(super) async fn get_record_preview_link(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let id = parse_uuid(&arguments, "record_id")?;
    repository
        .get_record(id)
        .await?
        .ok_or(RepositoryError::NotFound("record"))?;
    Ok(json!({"record_id": id, "url": format!("/records/{id}"), "label": "Record preview"}))
}

pub(super) async fn get_record_labels(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_ids: Vec<Uuid>,
    }
    let mut record_ids = decode::<Input>(arguments)?.record_ids;
    record_ids.sort_unstable();
    record_ids.dedup();
    if record_ids.is_empty() || record_ids.len() > MAX_RECORD_LABEL_IDS {
        return Err(ToolError::InvalidArguments(format!(
            "record_ids must contain between 1 and {MAX_RECORD_LABEL_IDS} distinct IDs"
        )));
    }
    let readable = repository
        .authorized_record_ids(actor, workspace, Permission::RecordsRead, &record_ids)
        .await?;
    record_ids.retain(|id| readable.contains(id));
    Ok(json!({"items": repository.record_labels(&record_ids).await?}))
}

pub(super) async fn get_incoming_relationships(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        relationships: Option<Vec<crate::model::IncomingRelationshipSelector>>,
        #[serde(default)]
        page: crate::model::SearchPage,
    }
    let input: Input = decode(arguments)?;
    let limit = input.page.size.unwrap_or(DEFAULT_PAGE_SIZE);
    if limit == 0 || limit > DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE {
        return Err(ToolError::InvalidArguments(format!(
            "page.size must be between 1 and {DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE}"
        )));
    }
    let cursor = input
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            super::super::repository::decode_search_cursor(cursor)
                .ok_or_else(|| ToolError::InvalidArguments("page.cursor is invalid".to_owned()))
        })
        .transpose()?;
    let fields = repository
        .incoming_relationship_fields(input.record_id)
        .await?;
    let selectors = match input.relationships {
        Some(selectors) if selectors.is_empty() || selectors.len() > MAX_SEARCH_FILTERS => {
            return Err(ToolError::InvalidArguments(format!(
                "relationships must contain 1 to {MAX_SEARCH_FILTERS} selectors"
            )));
        }
        Some(selectors) => selectors,
        None => fields
            .iter()
            .map(|field| crate::model::IncomingRelationshipSelector {
                source_blueprint: field.source_blueprint.clone(),
                field: field.field.clone(),
            })
            .collect(),
    };
    let page = if selectors.is_empty() {
        crate::model::IncomingRelationshipsPage {
            items: Vec::new(),
            next_cursor: None,
        }
    } else {
        repository
            .incoming_relationships(input.record_id, selectors, limit.into(), cursor)
            .await?
    };
    Ok(json!({"fields": fields, "items": page.items, "next_cursor": page.next_cursor}))
}

pub(super) async fn get_record_hierarchy(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        field: String,
        context_id: Option<Uuid>,
    }
    let input: Input = decode(arguments)?;
    let context_id = match input.context_id {
        Some(context_id) => context_id,
        None => {
            repository
                .get_context_by_code(DEFAULT_CONTEXT_CODE)
                .await?
                .ok_or(RepositoryError::NotFound("context"))?
                .id
        }
    };
    Ok(serde_json::to_value(
        repository
            .hierarchy(
                input.record_id,
                context_id,
                &input.field,
                DEFAULT_PREVIEW_RELATIONSHIP_DEPTH,
            )
            .await?
            .ok_or(RepositoryError::NotFound("record"))?,
    )
    .expect("hierarchy serializes"))
}

pub(super) async fn list_record_comments(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Before {
        created_at: DateTime<Utc>,
        id: Uuid,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        limit: Option<usize>,
        before: Option<Before>,
    }
    let input: Input = decode(arguments)?;
    let limit = input.limit.unwrap_or(DEFAULT_COMMENT_PAGE);
    if !(1..=MAX_COMMENT_PAGE).contains(&limit) {
        return Err(ToolError::InvalidArguments(format!(
            "limit must be 1-{MAX_COMMENT_PAGE}"
        )));
    }
    let mut comments = repository
        .list_record_comments(
            input.record_id,
            input.before.map(|before| (before.created_at, before.id)),
        )
        .await?;
    let has_more = comments.len() > limit;
    comments.truncate(limit);
    let next_before = has_more
        .then(|| {
            comments
                .last()
                .map(|comment| json!({"created_at": comment.created_at, "id": comment.id}))
        })
        .flatten();
    Ok(json!({
        "items": comments.into_iter().map(|comment| {
            let truncated = comment.body.chars().count() > MAX_COMMENT_BODY_CHARS;
            json!({
                "id": comment.id, "author_user_id": comment.author_user_id,
                "author_display_name": comment.author_display_name,
                "author_kind": comment.author_kind,
                "body": comment.body.chars().take(MAX_COMMENT_BODY_CHARS).collect::<String>(),
                "body_truncated": truncated, "revision": comment.revision,
                "created_at": comment.created_at, "updated_at": comment.updated_at,
            })
        }).collect::<Vec<_>>(),
        "next_before": next_before,
    }))
}

pub(super) async fn get_record_context_preview(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let record_id = parse_uuid(&arguments, "record_id")?;
    let context_id = parse_uuid(&arguments, "context_id")?;
    let preview = repository
        .resolved_preview(record_id, context_id, 1)
        .await?
        .ok_or(RepositoryError::NotFound("record"))?;
    Ok(serde_json::to_value(preview).expect("preview serializes"))
}

pub(super) async fn get_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let id = parse_uuid(&arguments, "record_id")?;
    let (record, values) = AttricatReadService::new(repository)
        .record_with_values(id)
        .await?;
    let mut output = serde_json::to_value(record).expect("models serialize");
    output
        .as_object_mut()
        .expect("record serializes as an object")
        .insert(
            "values".to_owned(),
            serde_json::to_value(values).expect("models serialize"),
        );
    Ok(output)
}

pub(super) async fn view_image(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let file_id = parse_uuid(&arguments, "file_id")?;
    let metadata = repository.file_metadata(file_id).await?;
    if !metadata.mime_type.starts_with("image/") {
        return Err(ToolError::InvalidArguments(
            "file_id must identify an image".to_owned(),
        ));
    }
    Ok(json!({
        "file_id": file_id,
        "filename": metadata.filename,
        "mime_type": metadata.mime_type,
        "message": "The image is attached to this tool result for visual inspection.",
    }))
}

pub(super) async fn read_file(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        file_id: Uuid,
        #[serde(default)]
        section: Option<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        limit: Option<usize>,
    }
    let input: Input = decode(arguments)?;
    let limit = input.limit.unwrap_or(DEFAULT_READ_FILE_CHARS);
    if !(1..=MAX_READ_FILE_CHARS).contains(&limit) {
        return Err(ToolError::InvalidArguments(format!(
            "limit must be between 1 and {MAX_READ_FILE_CHARS}"
        )));
    }
    if input.section.as_ref().is_some_and(|section| {
        section.trim().is_empty() || section.len() > MAX_READ_FILE_SECTION_BYTES
    }) {
        return Err(ToolError::InvalidArguments(format!(
            "section must be 1-{MAX_READ_FILE_SECTION_BYTES} bytes"
        )));
    }
    let metadata = repository.file_metadata(input.file_id).await?;
    let document = is_text_extraction_mime(&metadata.mime_type);
    if !document && !is_readable_text_mime(&metadata.mime_type) {
        return Err(ToolError::InvalidArguments(
            "file_id must identify a UTF-8 text, PDF, Word or Excel file".to_owned(),
        ));
    }
    if !document && input.section.is_some() {
        return Err(ToolError::InvalidArguments(
            "section applies only to PDF, Word and Excel files".to_owned(),
        ));
    }
    if document
        && let Some(extraction) = repository.file_text_extraction(input.file_id).await?
        && extraction.extractor_version >= EXTRACTOR_VERSION
        && let FileTextOutcome::Failed(failure) = extraction.outcome
    {
        return Err(ToolError::Coded {
            code: DOCUMENT_TEXT_UNAVAILABLE,
            message: format!(
                "{} has no readable text ({}).",
                metadata.filename,
                failure.as_str()
            ),
        });
    }
    Ok(json!({
        "file_id": input.file_id,
        "filename": metadata.filename,
        "mime_type": metadata.mime_type,
        "section": input.section,
        "offset": input.offset,
        "limit": limit,
        "message": "The requested text is attached to this tool result.",
    }))
}

pub(super) async fn create_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(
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
    .expect("models serialize"))
}

pub(super) async fn delete_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(json!({"deleted": true}))
}

pub(super) async fn apply_record_batch(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: crate::model::RecordBatchRequest = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .apply_record_batch(input, None)
            .await?,
    )
    .expect("batch results serialize"))
}

pub(super) async fn set_record_values(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(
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
    .expect("attribute values serialize"))
}

pub(super) async fn remove_record_values(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(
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
    .expect("record serializes"))
}

pub(super) async fn restore_record_value(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        history_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .restore_value_checked(input.record_id, input.history_id, input.expected_updated_at)
            .await?,
    )
    .expect("value serializes"))
}

pub(super) async fn replace_record_relationships(
    repository: &AttricatRepository,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(updated).expect("relationship values serialize"))
}

pub(super) async fn migrate_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(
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
        },
    )
}

pub(super) async fn publish_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        context_id: Uuid,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .publish_record(input.record_id, input.context_id)
            .await?,
    )
    .expect("publication status serializes"))
}

pub(super) async fn unpublish_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(json!({"unpublished": true}))
}

pub(super) async fn publish_record_to_all_channels(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let record_id = parse_uuid(&arguments, "record_id")?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .publish_record_all_channels(record_id)
            .await?,
    )
    .expect("publication statuses serialize"))
}

pub(super) async fn link_file(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(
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
    .expect("file metadata serializes"))
}

pub(super) async fn update_record_annotations(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(record).expect("record serializes"))
}

pub(super) async fn duplicate_record(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        #[serde(default)]
        values: Vec<crate::model::NewAttributeValue>,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .duplicate_record(input.record_id, input.values)
            .await?,
    )
    .expect("record serializes"))
}

pub(super) async fn add_record_comment(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(json!({"commented": true}))
}

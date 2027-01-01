//! Tools for blueprints, contexts, reusable attributes and the authoring guide.

use super::*;
use crate::model::{CreateAttributeContext, CreateBlueprint};

pub(super) async fn blueprint_authoring_guide(arguments: Value) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        topic: Option<String>,
    }
    let topic = decode::<Input>(arguments)?
        .topic
        .unwrap_or_else(|| "blueprints".into());
    let (topic, markdown) = AUTHORING_GUIDE_TOPICS
        .iter()
        .find(|(code, _)| *code == topic)
        .ok_or_else(|| {
            ToolError::InvalidArguments(format!(
                "topic must be one of {}",
                AUTHORING_GUIDE_TOPICS.map(|(code, _)| code).join(", ")
            ))
        })?;
    Ok(json!({
        "topic": topic,
        "markdown": markdown,
        "other_topics": AUTHORING_GUIDE_TOPICS.iter()
            .map(|(code, _)| *code).filter(|code| code != topic).collect::<Vec<_>>(),
    }))
}

pub(super) async fn list_blueprints(repository: &AttricatRepository) -> Result<Value, ToolError> {
    Ok(json!(
        repository
            .list_blueprint_listings()
            .await?
            .into_iter()
            .map(|listing| {
                let blueprint = listing.blueprint;
                json!({"id":blueprint.id,"code":blueprint.code,"name":blueprint.name,
        "kind":blueprint.kind,"version":blueprint.version,"status":blueprint.status,
        "listed":explorer_listed(&blueprint.views),
        // An archived blueprint takes no new records.
        "archived":listing.archived_at.is_some(),
        "published_at":blueprint.published_at,"updated_at":blueprint.updated_at})
            })
            .collect::<Vec<_>>()
    ))
}

pub(super) async fn get_blueprint(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        code: String,
        version: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let blueprint = match input.version {
        Some(version) if version > 0 => {
            repository
                .get_blueprint_by_code_and_version(&input.code, version)
                .await?
        }
        Some(_) => {
            return Err(ToolError::InvalidArguments(
                "version must be positive".into(),
            ));
        }
        None => match repository.get_blueprint_by_code(&input.code).await? {
            Some(published) => Some(published),
            None => {
                repository
                    .get_blueprint_by_code_including_drafts(&input.code)
                    .await?
            }
        },
    };
    let Some(blueprint) = blueprint else {
        return Err(match input.version {
            // The blueprint exists; that revision does not.
            Some(_)
                if repository
                    .get_blueprint_by_code_including_drafts(&input.code)
                    .await?
                    .is_some() =>
            {
                RepositoryError::NotFound("blueprint revision").into()
            }
            _ => unknown_blueprint(repository, &input.code).await,
        });
    };
    Ok(serde_json::to_value(blueprint).expect("blueprint serializes"))
}

pub(super) async fn get_blueprint_revision(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let blueprint_id = parse_uuid(&arguments, "blueprint_id")?;
    let version = arguments
        .get("version")
        .and_then(Value::as_i64)
        .filter(|version| *version > 0)
        .ok_or_else(|| ToolError::InvalidArguments("version must be positive".into()))?;
    Ok(serde_json::to_value(
        repository
            .get_blueprint_revision(blueprint_id, version)
            .await?
            .ok_or(RepositoryError::NotFound("blueprint revision"))?,
    )
    .expect("blueprint serializes"))
}

pub(super) async fn list_contexts(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(
        repository
            .list_authorized_contexts(actor, workspace)
            .await?,
    )
    .expect("models serialize"))
}

pub(super) async fn get_workspace_directory(
    repository: &AttricatRepository,
) -> Result<Value, ToolError> {
    Ok(
        serde_json::to_value(repository.workspace_directory().await?)
            .expect("directory serializes"),
    )
}

pub(super) async fn get_context(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(
        repository
            .get_context_by_id(parse_uuid(&arguments, "context_id")?)
            .await?
            .ok_or(RepositoryError::NotFound("context"))?,
    )
    .expect("context serializes"))
}

pub(super) async fn preview_record_migration(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let preview = repository
        .preview_record_migration(parse_uuid(&arguments, "record_id")?)
        .await?;
    Ok(
        json!({"migration_id":preview.migration_id,"source_version":preview.source_version,
        "target_version":preview.target.blueprint.version,"status":preview.status,"issues":preview.issues}),
    )
}

pub(super) async fn list_reusable_attributes(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        code: Option<String>,
        #[serde(default)]
        include_drafts: bool,
    }
    let input: Input = decode(arguments)?;
    let attributes = repository
        .list_reusable_attributes(input.include_drafts)
        .await?;
    Ok(match input.code.as_deref().map(str::trim) {
        Some(code) => {
            let (namespace, code) = match code.split_once(':') {
                Some((namespace, code)) => (Some(namespace), code),
                None => (None, code),
            };
            let revisions: Vec<_> = attributes
                .into_iter()
                .filter(|attribute| {
                    attribute.code == code
                        && namespace.is_none_or(|namespace| attribute.namespace == namespace)
                })
                .collect();
            if revisions.is_empty() {
                return Err(RepositoryError::NotFound("reusable attribute").into());
            }
            json!({"revisions": revisions})
        }
        None => json!({
            "attributes": attributes.into_iter().map(|attribute| json!({
                "id": attribute.id, "definition_id": attribute.definition_id,
                "namespace": attribute.namespace, "code": attribute.code,
                "name": attribute.name, "version": attribute.version,
                "status": attribute.status, "value_type": attribute.value_type,
                "target_blueprint_code": attribute.target_blueprint_code,
                "cardinality": attribute.cardinality,
            })).collect::<Vec<_>>(),
            "groups": repository.list_reusable_attribute_groups().await?,
        }),
    })
}

pub(super) async fn preview_blueprint_migration_impact(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
        version: i64,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        repository
            .safe_blueprint_migration_impact(input.blueprint_id, input.version)
            .await?,
    )
    .expect("migration impact serializes"))
}

/// What happens to stored values of attributes a migration's target removes,
/// when the user chooses to keep them.
const ARCHIVE_REMOVED_VALUES: &str = "archive";

/// Starts migrating every record of a blueprint to a published revision, in
/// the background, as the blueprint page's Migrate compatible records action does.
pub(super) async fn start_blueprint_migration(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
        version: i64,
        #[serde(default)]
        archive_removed_values: bool,
    }
    let input: Input = decode(arguments)?;
    let batch = repository
        .start_safe_blueprint_migration_batch_with_removal_disposition(
            input.blueprint_id,
            input.version,
            input
                .archive_removed_values
                .then_some(ARCHIVE_REMOVED_VALUES),
        )
        .await?;
    let mut result = serde_json::to_value(batch).expect("models serialize");
    result["url"] = json!(links::blueprint_migrations_path(input.blueprint_id));
    Ok(result)
}

pub(super) async fn create_blueprint_revision(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
        definition: String,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .create_blueprint_revision(
                input.blueprint_id,
                CreateBlueprint {
                    definition: input.definition,
                },
            )
            .await?,
    )
    .expect("models serialize"))
}

pub(super) async fn publish_blueprint(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
        version: i64,
    }
    let input: Input = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .publish_blueprint_revision(input.blueprint_id, input.version)
            .await?,
    )
    .expect("models serialize"))
}

/// Archives or restores a record blueprint, as `archive` says.
pub(super) async fn set_blueprint_archived(
    repository: &AttricatRepository,
    arguments: Value,
    archive: bool,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
    }
    let input: Input = decode(arguments)?;
    let service = AttricatMutationService::new(repository);
    let listing = if archive {
        service.archive_blueprint(input.blueprint_id).await?
    } else {
        service.restore_blueprint(input.blueprint_id).await?
    };
    Ok(serde_json::to_value(listing).expect("models serialize"))
}

pub(super) async fn create_blueprint(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: CreateBlueprint = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .create_blueprint(input)
            .await?,
    )
    .expect("models serialize"))
}

pub(super) async fn update_context(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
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
    Ok(serde_json::to_value(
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
    .expect("context serializes"))
}

pub(super) async fn delete_context(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    AttricatMutationService::new(repository)
        .delete_context(parse_uuid(&arguments, "context_id")?)
        .await?;
    Ok(json!({"deleted":true}))
}

pub(super) async fn create_context(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: CreateAttributeContext = decode(arguments)?;
    Ok(serde_json::to_value(
        AttricatMutationService::new(repository)
            .create_context(input)
            .await?,
    )
    .expect("models serialize"))
}

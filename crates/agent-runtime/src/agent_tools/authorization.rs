//! Who may run a tool on what: the tool actor, search scopes and file access.

use super::*;

/// Resolves a search for the tools that search and count. Relationship filter
/// selections are bounded as in saved searches.
pub(crate) async fn agent_search_scope(
    repository: &AttricatRepository,
    actor: Uuid,
    blueprint: &crate::model::SearchBlueprint,
    query: Option<&str>,
    filters: &[crate::model::SearchFilter],
    relationship_filters: &[crate::model::RelationshipFilter],
    context_code: Option<&str>,
) -> Result<SearchScope, ToolError> {
    for filter in relationship_filters {
        check_selected_ids(filter)?;
    }
    let scope = repository
        .resolve_search_scope(SearchScopeRequest {
            blueprint,
            query,
            filters,
            relationship_filters,
            context_code: context_code.unwrap_or(DEFAULT_CONTEXT_CODE),
            actor,
        })
        .await;
    match scope {
        Err(SearchScopeError::UnknownBlueprint) => {
            Err(unknown_blueprint(repository, &blueprint.code).await)
        }
        scope => Ok(scope?),
    }
}

/// Whether a run's initiator may read a file: their own conversation
/// attachment, or a file on a record they can read.
pub(crate) async fn agent_may_read_file(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    file_id: Uuid,
) -> Result<bool, RepositoryError> {
    if !repository
        .principal_token_permits(
            tool_actor(repository, actor),
            workspace,
            Permission::RecordsRead,
        )
        .await?
    {
        return Ok(false);
    }
    if repository
        .is_own_conversation_attachment(file_id, actor)
        .await?
    {
        return Ok(true);
    }
    authorize_file_read(
        repository,
        &AllowFileAccess,
        actor,
        workspace,
        file_id,
        |file_id, record_id, blueprint_id| FileAccessOperation::AgentRead {
            file_id,
            record_id,
            blueprint_id,
        },
    )
    .await
}

pub(crate) fn tool_actor(repository: &AttricatRepository, user_id: Uuid) -> AuthorizationActor {
    repository
        .authorization_actor()
        .unwrap_or(AuthorizationActor {
            user_id,
            token_id: None,
        })
}

pub(super) async fn read_authorized(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    name: &str,
    arguments: &Value,
) -> Result<bool, ToolError> {
    let (permission, target_id, target_code) = match name {
        // This is static product documentation, not workspace catalog data.
        "blueprint_authoring_guide" => return Ok(true),
        // Every active member has an inbox, and the tools read only theirs.
        "list_notifications" | "get_notification" => {
            return Ok(repository.is_active_principal(actor, workspace).await?);
        }
        "list_blueprints"
        | "get_blueprint"
        | "get_blueprint_revision"
        | "list_reusable_attributes" => (Permission::BlueprintsRead, None, None),
        // Like the HTTP label route, each ID is authorized when the tool runs
        // and unreadable records are omitted.
        "get_record_labels" => {
            return Ok(repository
                .principal_token_permits(
                    tool_actor(repository, actor),
                    workspace,
                    Permission::RecordsRead,
                )
                .await?);
        }
        "data_health_summary" | "data_health_details" => (Permission::DataHealthRead, None, None),
        // Compiling a draft reads no workspace data; it needs the same access
        // as reading the definitions it imitates.
        "validate_rule_definition" => (Permission::RulesRead, None, None),
        "validate_workflow_definition" => (Permission::WorkflowsRead, None, None),
        "preview_blueprint_migration_impact" => (Permission::BlueprintsRead, None, None),
        "get_app_link" => (
            links::decode_app_link(arguments)?.page.permission(),
            None,
            None,
        ),
        "list_rule_findings" | "get_rule_definition" | "list_rule_runs" => {
            (Permission::RulesRead, None, None)
        }
        "list_workflow_runs" | "get_workflow_definition" | "get_workflow_run" => {
            (Permission::WorkflowsRead, None, None)
        }
        "list_extension_operation_runs"
        | "get_extension_operation_run"
        | "list_blueprint_connector_jobs" => (Permission::ExtensionsManage, None, None),
        // Like the HTTP failure lists: they name records and carry the
        // extension's error text, so they also need workspace-wide
        // records.read.
        "list_extension_run_failures" | "list_extension_delivery_failures" => {
            for permission in [Permission::ExtensionsRead, Permission::RecordsRead] {
                if !repository
                    .principal_may(
                        tool_actor(repository, actor),
                        workspace,
                        permission,
                        None,
                        None,
                    )
                    .await?
                {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        // Each record, and a run's whole selection, is authorized when the
        // tool runs; the run itself needs a token that may read records.
        crate::extension_actions::LIST_TOOL | crate::extension_actions::RUN_STATUS_TOOL => {
            return Ok(repository
                .principal_token_permits(
                    tool_actor(repository, actor),
                    workspace,
                    Permission::RecordsRead,
                )
                .await?);
        }
        "list_contexts" => (Permission::ContextsRead, None, Some("__context_list__")),
        "get_workspace_directory" => (Permission::RecordsRead, None, None),
        "get_context" => (
            Permission::ContextsRead,
            Some(parse_uuid(arguments, "context_id")?),
            None,
        ),
        "get_record"
        | "get_record_context_preview"
        | "get_record_changes"
        | "get_value_history"
        | "get_record_preview_link"
        | "get_record_publications"
        | "get_record_publication_readiness"
        | "get_record_controls"
        | "get_incoming_relationships"
        | "get_record_hierarchy"
        | "list_record_comments" => (
            Permission::RecordsRead,
            Some(parse_uuid(arguments, "record_id")?),
            None,
        ),
        // HTTP migration previews require record write authority even though
        // the preview itself is non-mutating.
        "preview_record_migration" => (
            Permission::RecordsWrite,
            Some(parse_uuid(arguments, "record_id")?),
            None,
        ),
        "view_image" | "read_file" => {
            let file_id = parse_uuid(arguments, "file_id")?;
            return Ok(agent_may_read_file(repository, actor, workspace, file_id).await?);
        }
        // Match the HTTP search endpoint: collection searches require a
        // workspace-wide records.read grant, rather than exposing partial
        // results for a scoped grant.
        "search_records"
        | "find_records"
        | "count_records"
        | "list_saved_searches"
        | "get_saved_search" => (Permission::RecordsRead, None, None),
        _ => return Err(ToolError::UnknownTool(name.to_owned())),
    };
    Ok(repository
        .principal_may(
            tool_actor(repository, actor),
            workspace,
            permission,
            target_id,
            target_code,
        )
        .await?)
}

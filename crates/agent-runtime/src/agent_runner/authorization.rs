//! Who may approve and run the agent's mutations, and how they are audited.

use super::*;

/// Changes to a conversation's record that its auto-approval applies without
/// asking: values, relationships, tags and metadata, files and comments.
/// Deleting, publishing and schema upgrades still ask, as does anything
/// that creates or changes another record.
const AUTO_APPROVABLE_TOOLS: [&str; 8] = [
    "set_record_values",
    "remove_record_values",
    "restore_record_value",
    "replace_record_relationships",
    "remove_record_relationships",
    "update_record_annotations",
    "link_file",
    "add_record_comment",
];

/// Whether the conversation's auto-approval applies `name` with
/// `arguments` in a run started by `actor`: the switch must be theirs and
/// the change must stay within the conversation's record.
pub(super) fn auto_approves(
    conversation: &crate::repository::Conversation,
    actor: Uuid,
    name: &str,
    arguments: &Value,
) -> bool {
    conversation.auto_approve_user_id == Some(actor)
        && AUTO_APPROVABLE_TOOLS.contains(&name)
        && conversation.record_id.is_some_and(|record_id| {
            arguments
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse::<Uuid>().ok())
                == Some(record_id)
        })
}

/// What authorizes a mutating tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToolAuthorization {
    /// A permission, checked on the target when the tool names one.
    Permission(Permission, Option<Uuid>),
    /// Notification tools change only the initiating user's own inbox, so
    /// they need active membership rather than a grant.
    OwnNotifications,
}

impl ToolAuthorization {
    /// The audited authorization scope.
    fn audit_scope(self) -> Value {
        match self {
            Self::Permission(permission, _) => json!({"permission": permission}),
            Self::OwnNotifications => json!({"scope": "own_notifications"}),
        }
    }

    fn target_id(self) -> Option<Uuid> {
        match self {
            Self::Permission(_, target_id) => target_id,
            Self::OwnNotifications => None,
        }
    }
}

pub(super) fn mutation_authorization(name: &str, arguments: &Value) -> Option<ToolAuthorization> {
    let (permission, target_id) = match name {
        "create_blueprint" | "create_blueprint_revision" => (Permission::BlueprintsWrite, None),
        // Like the HTTP batch route, starting a batch takes blueprints.publish.
        "publish_blueprint"
        | "archive_blueprint"
        | "restore_blueprint"
        | "start_blueprint_migration" => (Permission::BlueprintsPublish, None),
        "create_record" | "link_file" => (Permission::RecordsWrite, None),
        // Every operation is authorized separately in `mutation_authorized`.
        "apply_record_batch" => (Permission::RecordsWrite, None),
        // Every record is authorized as it is changed; see `bulk_edits`.
        bulk_edits::TOOL => (Permission::RecordsWrite, None),
        // Like the HTTP routes: a command takes a workspace records.write
        // grant and starting an operation records.read. The records and the
        // action's own conditions are checked when the action is resolved
        // and again when it runs; see `extension_actions`.
        extension_actions::RUN_TOOL => (
            match extension_actions::invokes(arguments) {
                Some(extension_actions::Invokes::Operation) => Permission::RecordsRead,
                _ => Permission::RecordsWrite,
            },
            None,
        ),
        "publish_record" | "unpublish_record" | "publish_record_to_all_channels" => (
            Permission::RecordsPublish,
            arguments
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
        ),
        "set_record_values"
        | "remove_record_values"
        | "restore_record_value"
        | "replace_record_relationships"
        | "remove_record_relationships"
        | "migrate_record"
        | "update_record_annotations" => (
            Permission::RecordsWrite,
            arguments
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
        ),
        "delete_record" => (
            Permission::RecordsDelete,
            arguments
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
        ),
        "create_context" => (Permission::ContextsWrite, None),
        "update_context" | "delete_context" => (
            Permission::ContextsWrite,
            arguments
                .get("context_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
        ),
        "create_saved_search" | "update_saved_search" => (Permission::RecordsRead, None),
        // It creates a record, which needs a workspace grant like any create.
        "duplicate_record" => (Permission::RecordsWrite, None),
        // Like the HTTP route, every reader of a record may comment on it.
        "add_record_comment" => (
            Permission::RecordsRead,
            arguments
                .get("record_id")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
        ),
        "acknowledge_rule_finding" => (Permission::RulesManage, None),
        "mark_notifications_read" | "mark_all_notifications_read" | "delete_notifications" => {
            return Some(ToolAuthorization::OwnNotifications);
        }
        _ => return None,
    };
    Some(ToolAuthorization::Permission(permission, target_id))
}

pub async fn mutation_authorized(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    name: &str,
    arguments: &Value,
) -> Result<bool, RepositoryError> {
    if mutation_authorization(name, arguments) == Some(ToolAuthorization::OwnNotifications) {
        return repository.is_active_principal(actor, workspace).await;
    }
    if name == bulk_edits::TOOL {
        // Each record needs record-scoped write access when it is changed;
        // the run itself needs an active initiator whose token may write.
        return Ok(repository.is_active_principal(actor, workspace).await?
            && repository
                .principal_token_permits(
                    agent_tools::tool_actor(repository, actor),
                    workspace,
                    Permission::RecordsWrite,
                )
                .await?);
    }
    if name == "apply_record_batch" {
        let Ok(batch) =
            serde_json::from_value::<crate::model::RecordBatchRequest>(arguments.clone())
        else {
            return Ok(false);
        };
        return repository
            .is_authorized_for_record_batch(
                actor,
                workspace,
                agent_tools::tool_actor(repository, actor).token_id,
                &batch,
            )
            .await;
    }
    if name == "link_file" {
        // Linking publishes a file to everyone who can read the record, so the
        // initiator must be able to read it, not only to write the record.
        let file_id = arguments
            .get("file_id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse().ok());
        let Some(file_id) = file_id else {
            return Ok(false);
        };
        if !agent_tools::agent_may_read_file(repository, actor, workspace, file_id).await? {
            return Ok(false);
        }
    }
    let Some(ToolAuthorization::Permission(permission, target_id)) =
        mutation_authorization(name, arguments)
    else {
        return Ok(false);
    };
    repository
        .principal_may(
            agent_tools::tool_actor(repository, actor),
            workspace,
            permission,
            target_id,
            None,
        )
        .await
}

/// Whether `approver` holds the permission for the operation they would approve.
/// A bulk edit is authorized per record when it runs, for its initiator only, so
/// approving one needs write access to every record it lists.
pub async fn approval_authorized(
    repository: &AttricatRepository,
    approver: Uuid,
    workspace: Uuid,
    name: &str,
    arguments: &Value,
) -> Result<bool, RepositoryError> {
    if !mutation_authorized(repository, approver, workspace, name, arguments).await? {
        return Ok(false);
    }
    if name != bulk_edits::TOOL {
        return Ok(true);
    }
    let Ok(edit) = <bulk_edits::ResolvedBulkEdit as serde::Deserialize>::deserialize(arguments)
    else {
        return Ok(false);
    };
    let records: Vec<Uuid> = edit.records.iter().map(|record| record.record_id).collect();
    let writable = repository
        .principal_record_ids(
            agent_tools::tool_actor(repository, approver),
            workspace,
            Permission::RecordsWrite,
            &records,
        )
        .await?;
    Ok(records.iter().all(|record| writable.contains(record)))
}

pub(super) fn agent_audit_context(
    actor: crate::repository::AuthorizationActor,
    run: &crate::repository::AgentRun,
    call: &crate::repository::AgentToolCall,
) -> AuditContext {
    let authorization = mutation_authorization(&call.tool_name, &call.arguments)
        .expect("only known mutation tools are executed");
    AuditContext {
        actor_user_id: Some(actor.user_id),
        actor_token_id: actor.token_id,
        // Agent execution has no HTTP request. The durable call and run IDs
        // provide its request/correlation identity without retaining prompts.
        request_id: call.id,
        correlation_id: run.id,
        action: format!("attricat.agent.{}", call.tool_name),
        authorization_scope: authorization.audit_scope(),
        target: match authorization.target_id() {
            Some(id) => json!({"id": id}),
            None => json!({"tool": call.tool_name}),
        },
        // Approved for its holder by the conversation's auto-approval.
        metadata: if call.auto_approved {
            json!({"auto_approved": true})
        } else {
            json!({})
        },
        agent: Some(AgentAuditAttribution {
            run_id: run.id,
            conversation_id: run.conversation_id,
            tool_call_id: call.id,
            tool_name: call.tool_name.clone(),
            approval_decision: Some(call.state.as_str().to_owned()),
            approved_by_user_id: call.decided_by_user_id,
        }),
    }
}

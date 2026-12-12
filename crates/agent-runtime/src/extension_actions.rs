//! Extension actions the agent runs for records.
//!
//! Extensions add actions to record pages and the Explorer. An extension
//! granted [`AGENT_ACTIONS_CAPABILITY`] lets the agent run those that call a
//! server command or start an interactive operation: for records the
//! initiating user can read, where that user's own menus would offer the
//! action, and only after approval. [`resolve`] turns a proposal into the
//! explicit action that is approved, pinned to the extension's release;
//! [`execute`] checks it again and runs it as the initiating user.

use std::collections::{BTreeSet, HashSet};

use attricat_domain::permissions::Permission;
use attricat_extension_runtime::{
    DEFAULT_REJECTION_CODE, ExtensionHook, ExtensionRuntime, ExtensionRuntimeError, Viewer,
};
use attricat_repository::extensions::{
    AGENT_ACTIONS_CAPABILITY, ActionCondition, ActionInvocation, MAX_INTERACTIVE_SELECTION,
    UiContributionKind, UiOutlet, validate_schema,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    agent_tools::{ToolError, tool_actor},
    constants::DEFAULT_CONTEXT_CODE,
    repository::{
        AgentToolCall, AttricatRepository, ClientExtensionContribution, ErrorCode,
        RecordActionTarget, RepositoryError, StartInteractiveOperation,
    },
};

/// Lists the actions offered for some records.
pub const LIST_TOOL: &str = "list_extension_actions";
/// Runs one of them; a mutation, so it needs approval.
pub const RUN_TOOL: &str = "run_extension_action";
/// Reads a run the initiating user started.
pub const RUN_STATUS_TOOL: &str = "get_extension_action_run";

/// Most records one action runs for, as in the Explorer's selection.
pub(crate) const MAX_ACTION_RECORDS: usize = MAX_INTERACTIVE_SELECTION as usize;
/// The action context contract a command receives; see `docs/extensions.md`.
const ACTION_CONTEXT_VERSION: u32 = 1;
/// The capabilities the two runnable kinds of action need.
const COMMANDS_CAPABILITY: &str = "client.commands";
const OPERATIONS_START_CAPABILITY: &str = "client.operations.start";
/// Characters of a command's notification returned to the agent.
const MAX_NOTIFICATION_CHARS: usize = 500;
/// Bytes of an operation run's progress returned to the agent; a larger
/// report is left out.
const MAX_RUN_PROGRESS_BYTES: usize = 16 * 1024;

/// Why an action did not run, as codes the agent can act on.
const ACTION_UNAVAILABLE: &str = "extension_action_unavailable";
const ACTION_NOT_RUNNABLE: &str = "extension_action_not_runnable";
const ACTION_CHANGED: &str = "extension_action_changed";
/// The same refusal the HTTP command route reports.
const COMMAND_REJECTED: &str = ErrorCode::ExtensionCommandRejected.as_str();
const COMMAND_FAILED: &str = "extension_command_failed";

/// What an action invokes, as the agent sees it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Invokes {
    Command,
    Operation,
    Dialog,
}

/// The agent's proposal: an action and the records to run it for.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposal {
    extension_id: String,
    action_id: String,
    record_ids: Vec<Uuid>,
    #[serde(default)]
    context_id: Option<Uuid>,
}

/// The action that is approved and run: the proposal, the release and
/// blueprint revision it was resolved against, and what the approver is told.
#[derive(Debug, Deserialize, Serialize)]
pub struct ResolvedAction {
    pub extension_id: String,
    pub action_id: String,
    pub record_ids: Vec<Uuid>,
    pub context_id: Option<Uuid>,
    pub release_id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub invokes: Invokes,
    pub extension_name: String,
    pub title: String,
    /// The single record's display name, when there is one to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_name: Option<String>,
    pub blueprint_code: String,
    /// The extension's own confirmation question, shown to the approver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

fn coded(code: &'static str, message: impl Into<String>) -> ToolError {
    ToolError::Coded {
        code,
        message: message.into(),
    }
}

/// The records an action would run for, as far as its conditions need them.
struct Selection {
    record_ids: Vec<Uuid>,
    blueprint_id: Uuid,
    blueprint_version: i64,
    blueprint_code: String,
    /// Each record's system tags.
    tags: Vec<Vec<String>>,
    /// Whether the initiating user may change every record.
    writable: bool,
}

impl Selection {
    /// Reads the selection as the initiating user. Every record must be
    /// readable and of one blueprint revision, as a selection in the app is.
    async fn load(
        repository: &AttricatRepository,
        actor: Uuid,
        workspace: Uuid,
        record_ids: Vec<Uuid>,
    ) -> Result<Self, ToolError> {
        let unique = record_ids.iter().collect::<HashSet<_>>().len();
        if record_ids.is_empty()
            || record_ids.len() > MAX_ACTION_RECORDS
            || unique != record_ids.len()
        {
            return Err(invalid(format!(
                "record_ids must list 1-{MAX_ACTION_RECORDS} unique records"
            )));
        }
        let principal = tool_actor(repository, actor);
        let readable = repository
            .principal_record_ids(principal, workspace, Permission::RecordsRead, &record_ids)
            .await?;
        if record_ids.iter().any(|id| !readable.contains(id)) {
            return Err(ToolError::Forbidden);
        }
        let targets = repository.record_action_targets(&record_ids).await?;
        if targets.len() != record_ids.len() {
            return Err(RepositoryError::NotFound("record").into());
        }
        let revisions = targets
            .iter()
            .map(|target| (target.blueprint_id, target.blueprint_version))
            .collect::<BTreeSet<_>>();
        let mut revisions = revisions.into_iter();
        let (Some((blueprint_id, blueprint_version)), None) = (revisions.next(), revisions.next())
        else {
            return Err(coded(
                ACTION_UNAVAILABLE,
                "an action runs for records of one blueprint revision; run it separately for each revision",
            ));
        };
        let blueprint_code = repository
            .get_blueprint_revision(blueprint_id, blueprint_version)
            .await?
            .ok_or(RepositoryError::NotFound("blueprint revision"))?
            .blueprint
            .code;
        let writable = repository
            .principal_record_ids(principal, workspace, Permission::RecordsWrite, &record_ids)
            .await?;
        Ok(Self {
            writable: record_ids.iter().all(|id| writable.contains(id)),
            tags: targets
                .into_iter()
                .map(|RecordActionTarget { system_tags, .. }| system_tags)
                .collect(),
            record_ids,
            blueprint_id,
            blueprint_version,
            blueprint_code,
        })
    }

    /// Whether an action's `when` holds for every record, as the app's
    /// menus judge it.
    fn satisfies(&self, when: Option<&ActionCondition>) -> bool {
        let Some(when) = when else {
            return true;
        };
        let count = self.record_ids.len();
        (when.blueprints.is_empty() || when.blueprints.contains(&self.blueprint_code))
            && when.min_records.is_none_or(|min| count >= min as usize)
            && when.max_records.is_none_or(|max| count <= max as usize)
            && (!when.requires_write || self.writable)
            && self.tags.iter().all(|tags| {
                when.has_tags.iter().all(|tag| tags.contains(tag))
                    && !when.missing_tags.iter().any(|tag| tags.contains(tag))
            })
    }
}

/// Whether the outlet's surface would show an action for `count` records:
/// a record page and an Explorer row name one, a bulk selection any number.
fn outlet_takes(outlet: &UiOutlet, count: usize) -> bool {
    match outlet {
        UiOutlet::RecordAction | UiOutlet::RecordHeaderAction | UiOutlet::ExplorerRowAction => {
            count == 1
        }
        UiOutlet::ExplorerBulkAction => true,
        _ => false,
    }
}

/// Whether the contribution's extension was granted `capability`.
fn granted(contribution: &ClientExtensionContribution, capability: &str) -> bool {
    contribution
        .capabilities
        .iter()
        .any(|item| item == capability)
}

/// Whether the agent may be offered a contribution at all: an action of an
/// extension granted [`AGENT_ACTIONS_CAPABILITY`].
fn agent_action(contribution: &ClientExtensionContribution) -> bool {
    contribution.kind == UiContributionKind::Action
        && granted(contribution, AGENT_ACTIONS_CAPABILITY)
}

/// What the action invokes, and why the agent cannot run it if it cannot.
fn invocation(contribution: &ClientExtensionContribution) -> (Invokes, Option<&'static str>) {
    let granted = |capability| granted(contribution, capability);
    match &contribution.invoke {
        Some(ActionInvocation::Command(_)) => (
            Invokes::Command,
            (!granted(COMMANDS_CAPABILITY)).then_some("the extension may not call commands"),
        ),
        Some(ActionInvocation::Operation(_)) => (
            Invokes::Operation,
            if !granted(OPERATIONS_START_CAPABILITY) {
                Some("the extension may not start operations")
            } else if !contribution.accepts.is_empty() {
                Some("it asks for a file, which only a person can choose in the app")
            } else {
                None
            },
        ),
        Some(ActionInvocation::Dialog(_)) | None => (
            Invokes::Dialog,
            Some("it opens a dialog, which only a person can use in the app"),
        ),
    }
}

/// Whether the app would offer the action for the selection: its outlet
/// takes that many records, its `when` holds, and a view of the records'
/// blueprint revision lists it.
async fn offered(
    repository: &AttricatRepository,
    contribution: &ClientExtensionContribution,
    selection: &Selection,
) -> Result<bool, RepositoryError> {
    let Some(outlet) = &contribution.outlet else {
        return Ok(false);
    };
    let Some(view) = outlet.blueprint_view() else {
        return Ok(false);
    };
    if !outlet_takes(outlet, selection.record_ids.len())
        || !selection.satisfies(contribution.when.as_ref())
    {
        return Ok(false);
    }
    repository
        .views_list_contribution(
            &BTreeSet::from([(selection.blueprint_id, selection.blueprint_version)]),
            &contribution.extension_id,
            &contribution.id,
            contribution.view,
            view,
        )
        .await
}

/// The title the approver and the agent read.
fn title(contribution: &ClientExtensionContribution) -> String {
    contribution
        .title
        .clone()
        .unwrap_or_else(|| contribution.id.clone())
}

/// The actions the app offers for some records, with whether the agent can
/// run each.
pub(crate) async fn list(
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
    let input: Input =
        serde_json::from_value(arguments).map_err(|error| invalid(error.to_string()))?;
    let selection = Selection::load(repository, actor, workspace, input.record_ids).await?;
    let mut items = Vec::new();
    for contribution in repository.enabled_client_extension_contributions().await? {
        if !agent_action(&contribution) || !offered(repository, &contribution, &selection).await? {
            continue;
        }
        let (invokes, unavailable) = invocation(&contribution);
        let mut item = json!({
            "extension_id": contribution.extension_id,
            "extension_name": contribution.extension_name,
            "action_id": contribution.id,
            "title": title(&contribution),
            "invokes": invokes,
            "runnable": unavailable.is_none(),
        });
        if let Some(reason) = unavailable {
            item["not_runnable_because"] = json!(reason);
        }
        if let Some(confirm) = &contribution.confirm {
            item["confirmation"] = json!(confirm.message);
        }
        items.push(item);
    }
    Ok(json!({
        "blueprint_code": selection.blueprint_code,
        "record_count": selection.record_ids.len(),
        "items": items,
    }))
}

/// The enabled action a proposal names, when the app would offer it for the
/// selection and the agent can run it.
async fn runnable_action(
    repository: &AttricatRepository,
    extension_id: &str,
    action_id: &str,
    selection: &Selection,
) -> Result<(ClientExtensionContribution, Invokes), ToolError> {
    let unavailable = || {
        coded(
            ACTION_UNAVAILABLE,
            format!(
                "extension '{extension_id}' offers the agent no action '{action_id}' for these records; use {LIST_TOOL} to see the ones it does"
            ),
        )
    };
    let contribution = match repository
        .client_extension_contribution(extension_id, action_id)
        .await
    {
        Ok(contribution) => contribution,
        Err(RepositoryError::NotFound(_)) => return Err(unavailable()),
        Err(error) => return Err(error.into()),
    };
    if !agent_action(&contribution) || !offered(repository, &contribution, selection).await? {
        return Err(unavailable());
    }
    match invocation(&contribution) {
        (invokes, None) => Ok((contribution, invokes)),
        (_, Some(reason)) => Err(coded(
            ACTION_NOT_RUNNABLE,
            format!("the agent cannot run '{}': {reason}", title(&contribution)),
        )),
    }
}

/// Turns the agent's proposal into the explicit action to approve. A
/// proposal that cannot run is an error returned to the agent as the tool's
/// result.
pub async fn resolve(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let proposal: Proposal =
        serde_json::from_value(arguments).map_err(|error| invalid(error.to_string()))?;
    let selection = Selection::load(repository, actor, workspace, proposal.record_ids).await?;
    let (contribution, invokes) = runnable_action(
        repository,
        &proposal.extension_id,
        &proposal.action_id,
        &selection,
    )
    .await?;
    if let Some(context_id) = proposal.context_id
        && !repository
            .list_authorized_contexts(actor, workspace)
            .await?
            .iter()
            .any(|context| context.id == context_id)
    {
        return Err(invalid("context_id names no context you can read"));
    }
    let record_name = match selection.record_ids.as_slice() {
        [record_id] => repository
            .record_labels(&[*record_id])
            .await?
            .into_iter()
            .next()
            .and_then(|label| {
                label
                    .display
                    .get(DEFAULT_CONTEXT_CODE)
                    .and_then(Value::as_str)
                    .filter(|display| !display.is_empty())
                    .map(str::to_owned)
            }),
        _ => None,
    };
    Ok(serde_json::to_value(ResolvedAction {
        title: title(&contribution),
        confirmation: contribution.confirm.map(|confirm| confirm.message),
        extension_id: contribution.extension_id,
        action_id: contribution.id,
        record_ids: selection.record_ids,
        context_id: proposal.context_id,
        release_id: contribution.installed_release_id,
        blueprint_id: selection.blueprint_id,
        blueprint_version: selection.blueprint_version,
        invokes,
        extension_name: contribution.extension_name,
        record_name,
        blueprint_code: selection.blueprint_code,
    })
    .expect("a resolved action serializes"))
}

fn resolved(arguments: &Value) -> Result<ResolvedAction, ToolError> {
    ResolvedAction::deserialize(arguments)
        .map_err(|error| invalid(format!("unresolved extension action: {error}")))
}

/// What a resolved action invokes, for its authorization; `None` when the
/// arguments are not a resolved action.
pub(crate) fn invokes(arguments: &Value) -> Option<Invokes> {
    arguments
        .get("invokes")
        .and_then(|invokes| Invokes::deserialize(invokes).ok())
}

/// "Run "Check formulas" (extension Formulas) on record product 'Desk' (id)."
pub fn change_summary(arguments: &Value) -> Result<String, ToolError> {
    let action = resolved(arguments)?;
    let target = match action.record_ids.as_slice() {
        [record_id] => match &action.record_name {
            Some(name) => format!("record {} '{name}' ({record_id})", action.blueprint_code),
            None => format!("{} record {record_id}", action.blueprint_code),
        },
        records => format!("{} {} records", records.len(), action.blueprint_code),
    };
    let effect = match action.invokes {
        Invokes::Operation => " It starts a background run of the extension.",
        Invokes::Command | Invokes::Dialog => "",
    };
    let confirmation = action
        .confirmation
        .map(|message| format!(" The extension asks: \"{message}\""))
        .unwrap_or_default();
    Ok(format!(
        "Run \"{}\" (extension {}) on {target}.{effect}{confirmation}",
        action.title, action.extension_name
    ))
}

fn failure(code: &str, message: impl Into<String>) -> Value {
    json!({"code": code, "message": message.into()})
}

/// Runs an approved action as the initiating user. Everything the proposal
/// was resolved against is checked again: the records, the action's place
/// and conditions, the extension's grants and its release. `repository`
/// carries the run's authorization actor and audit context.
pub async fn execute(
    repository: &AttricatRepository,
    extensions: &ExtensionRuntime,
    actor: Uuid,
    workspace: Uuid,
    call: &AgentToolCall,
    language: Option<&str>,
) -> Result<Value, Value> {
    let error = |error: ToolError| crate::agent_tools::tool_error_payload(&error);
    let action = resolved(&call.arguments).map_err(error)?;
    let selection = Selection::load(repository, actor, workspace, action.record_ids.clone())
        .await
        .map_err(error)?;
    let (contribution, invokes) = runnable_action(
        repository,
        &action.extension_id,
        &action.action_id,
        &selection,
    )
    .await
    .map_err(error)?;
    // The approver saw this release's action for this blueprint revision.
    if contribution.installed_release_id != action.release_id
        || invokes != action.invokes
        || (selection.blueprint_id, selection.blueprint_version)
            != (action.blueprint_id, action.blueprint_version)
    {
        return Err(failure(
            ACTION_CHANGED,
            format!(
                "The extension or the records changed after this action was proposed. Use {LIST_TOOL} and propose it again."
            ),
        ));
    }
    match &contribution.invoke {
        Some(ActionInvocation::Command(command_id)) => {
            run_command(
                repository,
                extensions,
                &contribution,
                command_id,
                &action,
                language,
            )
            .await
        }
        Some(ActionInvocation::Operation(operation)) => repository
            .start_interactive_extension_operation(StartInteractiveOperation {
                extension_id: action.extension_id,
                contribution_id: action.action_id,
                expected_release_id: action.release_id,
                operation_id: operation.id.clone(),
                input: operation.input.clone(),
                // The approved call starts one run however often it is retried.
                idempotency_key: format!("agent-{}", call.id),
                record_ids: action.record_ids,
                blueprint_id: action.blueprint_id,
                blueprint_version: action.blueprint_version,
                context_id: action.context_id,
                actor: tool_actor(repository, actor),
                accepts: Vec::new(),
                input_file_id: None,
            })
            .await
            .map(|run_id| {
                json!({
                    "started": true,
                    "run_id": run_id,
                    "note": format!("The run works in the background. Read its outcome with {RUN_STATUS_TOOL}; the user follows it under Profile → Extension runs."),
                })
            })
            .map_err(|error| crate::agent_tools::tool_error_payload(&error.into())),
        _ => Err(failure(ACTION_NOT_RUNNABLE, "the agent cannot run this action")),
    }
}

/// Calls an action's command with the action context the app would send,
/// and returns what the app would show of its answer.
async fn run_command(
    repository: &AttricatRepository,
    extensions: &ExtensionRuntime,
    contribution: &ClientExtensionContribution,
    command_id: &str,
    action: &ResolvedAction,
    language: Option<&str>,
) -> Result<Value, Value> {
    let extension_id = &action.extension_id;
    let changed = || {
        failure(
            ACTION_CHANGED,
            format!(
                "The extension changed after this action was proposed. Use {LIST_TOOL} and propose it again."
            ),
        )
    };
    let installation = repository
        .runtime_extension_installation(extension_id, action.release_id)
        .await
        .map_err(|error| crate::agent_tools::tool_error_payload(&error.into()))?
        .ok_or_else(changed)?;
    let command = installation
        .manifest
        .server
        .as_ref()
        .and_then(|server| {
            server
                .commands
                .iter()
                .find(|command| command.id == command_id)
        })
        .ok_or_else(changed)?;
    let mut context = json!({
        "context_version": ACTION_CONTEXT_VERSION,
        "action_id": action.action_id,
        "outlet": contribution.outlet,
        "blueprint_id": action.blueprint_id,
        "blueprint_version": action.blueprint_version,
        "context_id": action.context_id,
        "record_ids": action.record_ids,
    });
    if let Some(language) = language {
        context["locale"] = json!(language);
    }
    let request = context.to_string();
    if validate_schema(&command.request_schema, &context).is_err()
        || request.len() > command.max_request_bytes as usize
    {
        return Err(failure(
            COMMAND_FAILED,
            "The action's command does not accept the action context.",
        ));
    }
    let response = match extensions
        .invoke_command(
            &installation,
            repository.for_extension(extension_id),
            ExtensionHook::Command,
            &command.handler,
            &request,
            &language.map(Viewer::speaking).unwrap_or_default(),
            command.max_response_bytes,
        )
        .await
    {
        Ok(response) => response,
        Err(ExtensionRuntimeError::CommandRejected(rejection)) => {
            // The reason reaches the agent and the user, so it must not
            // carry a secret the component read.
            let reason = repository
                .without_extension_secrets(extension_id, &rejection.message)
                .await;
            let code = if repository
                .without_extension_secrets(extension_id, &rejection.code)
                .await
                == rejection.code
            {
                rejection.code
            } else {
                DEFAULT_REJECTION_CODE.into()
            };
            return Err(json!({
                "code": COMMAND_REJECTED,
                "message": "The extension refused the request.",
                "details": {"extension_id": extension_id, "rejection_code": code, "reason": reason},
            }));
        }
        Err(error) => {
            tracing::warn!(extension = %extension_id, command = %command.id, %error, "extension command failed");
            return Err(failure(COMMAND_FAILED, "The extension's command failed."));
        }
    };
    let response = serde_json::from_str::<Value>(&response)
        .ok()
        .filter(|response| validate_schema(&command.response_schema, response).is_ok())
        .ok_or_else(|| {
            failure(
                COMMAND_FAILED,
                "The extension's command returned invalid data.",
            )
        })?;
    // The rest of the answer drives the app's own views, which the agent has
    // none of; the notification is what a person would have read.
    let mut result = json!({"ran": true});
    if let Some(message) = response["notification"]["message"].as_str() {
        result["notification"] = json!({
            "message": message.chars().take(MAX_NOTIFICATION_CHARS).collect::<String>(),
            "severity": response["notification"]["severity"].as_str().unwrap_or("info"),
        });
    }
    if let Some(record_id) = response["navigate"]["record_id"].as_str() {
        result["opens_record_id"] = json!(record_id);
    }
    Ok(result)
}

/// A background run the initiating user started, with its outcome so far.
/// Like the app, it shows a run only to its initiator, and only while they
/// can still read every record it selected.
pub(crate) async fn run_status(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        run_id: Uuid,
    }
    let input: Input =
        serde_json::from_value(arguments).map_err(|error| invalid(error.to_string()))?;
    let not_found = || ToolError::Repository(RepositoryError::NotFound("extension run"));
    let run = repository
        .interactive_extension_run(input.run_id)
        .await?
        .filter(|run| run.actor_user_id == Some(actor))
        .ok_or_else(not_found)?;
    match repository
        .ensure_principal_may_read_run_selection(tool_actor(repository, actor), run.id)
        .await
    {
        Ok(()) => {}
        Err(RepositoryError::ActorNotAuthorized) => return Err(ToolError::Forbidden),
        Err(error) => return Err(error.into()),
    }
    let outputs = repository
        .interactive_run_artifacts(run.id)
        .await?
        .into_iter()
        .map(|artifact| json!({"name": artifact.name, "media_type": artifact.media_type}))
        .collect::<Vec<_>>();
    let mut status = json!({
        "run_id": run.id,
        "extension_id": run.extension_id,
        "operation_id": run.operation_id,
        "status": run.status,
        "selection_count": run.selection_count,
        "created_at": run.created_at,
        "completed_at": run.completed_at,
        "outputs": outputs,
    });
    if let Some(failure) = run.failure {
        status["failure"] = json!(failure);
        status["failure_message"] = json!(run.failure_message);
    }
    if run.progress.to_string().len() <= MAX_RUN_PROGRESS_BYTES {
        status["progress"] = run.progress;
    } else {
        status["progress_omitted"] = json!("The run's progress report is too large to show.");
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(count: usize, tags: &[&str], writable: bool) -> Selection {
        Selection {
            record_ids: (0..count).map(|_| Uuid::new_v4()).collect(),
            blueprint_id: Uuid::new_v4(),
            blueprint_version: 1,
            blueprint_code: "product".into(),
            tags: vec![tags.iter().map(|tag| (*tag).to_owned()).collect(); count],
            writable,
        }
    }

    fn when(condition: Value) -> ActionCondition {
        serde_json::from_value(condition).unwrap()
    }

    #[test]
    fn conditions_hold_for_every_record() {
        let one = selection(1, &["reviewed"], false);
        assert!(one.satisfies(None));
        assert!(one.satisfies(Some(&when(json!({"blueprints": ["product"]})))));
        assert!(!one.satisfies(Some(&when(json!({"blueprints": ["offer"]})))));
        assert!(!one.satisfies(Some(&when(json!({"min_records": 2})))));
        assert!(!selection(3, &[], true).satisfies(Some(&when(json!({"max_records": 2})))));
        assert!(one.satisfies(Some(&when(json!({"has_tags": ["reviewed"]})))));
        assert!(!one.satisfies(Some(&when(json!({"has_tags": ["exported"]})))));
        assert!(!one.satisfies(Some(&when(json!({"missing_tags": ["reviewed"]})))));
        assert!(!one.satisfies(Some(&when(json!({"requires_write": true})))));
        assert!(selection(1, &[], true).satisfies(Some(&when(json!({"requires_write": true})))));
    }

    #[test]
    fn record_surfaces_take_one_record_and_bulk_takes_many() {
        assert!(outlet_takes(&UiOutlet::RecordHeaderAction, 1));
        assert!(!outlet_takes(&UiOutlet::RecordHeaderAction, 2));
        assert!(!outlet_takes(&UiOutlet::ExplorerRowAction, 2));
        assert!(outlet_takes(&UiOutlet::ExplorerBulkAction, 1));
        assert!(outlet_takes(&UiOutlet::ExplorerBulkAction, 12));
        // A toolbar action names no records and a badge action needs its field.
        assert!(!outlet_takes(&UiOutlet::ExplorerAction, 1));
        assert!(!outlet_takes(&UiOutlet::RecordAttributeAction, 1));
    }

    fn resolved_arguments(records: usize, confirmation: Option<&str>, invokes: &str) -> Value {
        let mut arguments = json!({
            "extension_id": "formulas",
            "action_id": "check",
            "record_ids": (0..records).map(|_| Uuid::nil()).collect::<Vec<_>>(),
            "context_id": null,
            "release_id": Uuid::nil(),
            "blueprint_id": Uuid::nil(),
            "blueprint_version": 2,
            "invokes": invokes,
            "extension_name": "Formulas",
            "title": "Check formulas",
            "record_name": "Desk",
            "blueprint_code": "product",
        });
        if let Some(confirmation) = confirmation {
            arguments["confirmation"] = json!(confirmation);
        }
        arguments
    }

    #[test]
    fn summaries_name_the_action_its_extension_and_its_records() {
        assert_eq!(
            change_summary(&resolved_arguments(1, None, "command")).unwrap(),
            format!(
                "Run \"Check formulas\" (extension Formulas) on record product 'Desk' ({}).",
                Uuid::nil()
            )
        );
        assert_eq!(
            change_summary(&resolved_arguments(3, Some("Write values?"), "operation")).unwrap(),
            "Run \"Check formulas\" (extension Formulas) on 3 product records. It starts a background run of the extension. The extension asks: \"Write values?\""
        );
        // The agent's own proposal is not an approvable action.
        assert!(change_summary(&json!({"extension_id": "formulas"})).is_err());
    }

    #[test]
    fn authorization_reads_what_a_resolved_action_invokes() {
        assert_eq!(
            invokes(&resolved_arguments(1, None, "operation")),
            Some(Invokes::Operation)
        );
        assert_eq!(invokes(&json!({})), None);
    }
}

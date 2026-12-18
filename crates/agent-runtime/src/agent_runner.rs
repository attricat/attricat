//! Durable single-run orchestration.
use attricat_domain::states::{AgentRunStatus, AgentToolCallState};
use attricat_domain::value_type::ValueType;
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::{
    agent_provider::{
        AssistantMessage, ChatMessage, OpenAiCompatibleClient, ProviderError, ToolCall,
    },
    agent_tools::{self, ToolKind},
    agents::MAX_INLINE_ATTACHMENT_BYTES,
    bulk_edits, documents, extension_actions,
    metering::{CallResult, MeteredCall},
    record_form::{self, RecordForm},
    repository::{
        AgentAuditAttribution, AgentSettings, AgentUsagePurpose, AttricatRepository, AuditContext,
        BulkEditPolicy, FileObject, RepositoryError,
    },
    storage::ObjectStore,
};
use attricat_domain::permissions::Permission;
use attricat_extension_runtime::ExtensionRuntime;
use attricat_validation::files::is_text_extraction_mime;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use uuid::Uuid;

mod authorization;
mod messages;
mod prompts;

use authorization::{agent_audit_context, auto_approves};
pub use authorization::{approval_authorized, mutation_authorized};
use messages::{
    MAX_REQUEST_IMAGE_BYTES, limit_inline_images, normalize_tool_messages, request_message,
};
pub(crate) use prompts::language_prompt;
use prompts::{AUTO_APPROVAL_PROMPT, RECORD_FORM_PROMPT, catalog_map, run_system_prompt};

/// How often streamed assistant text is flushed to subscribers.
const DELTA_FLUSH_INTERVAL: Duration = Duration::from_millis(200);

/// The tools offered to the provider: all of them, or reads only. A
/// workspace that approves bulk edits per record is not offered the bulk
/// tool, so each record's edit is proposed and approved on its own.
fn offered_tools(read_only: bool, settings: &AgentSettings) -> Vec<agent_tools::ToolDefinition> {
    let mut tools = agent_tools::definitions();
    tools.retain(|tool| offered(tool.function.name, read_only, settings));
    tools
}

fn offered(name: &str, read_only: bool, settings: &AgentSettings) -> bool {
    match agent_tools::kind(name) {
        Ok(ToolKind::Read) => true,
        Ok(ToolKind::Mutation) => {
            !read_only
                && !(name == bulk_edits::TOOL && settings.bulk_edits == BulkEditPolicy::PerRecord)
        }
        Err(_) => false,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

pub async fn run(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    run_id: Uuid,
    conversation_id: Uuid,
) -> Result<(), RunError> {
    repository
        .transition_agent_run(run_id, AgentRunStatus::Running, None, None)
        .await?;
    run_claimed(repository, provider, object_store, run_id, conversation_id).await
}

/// Drives a run whose queued-to-running transition was atomically claimed by
/// the process-owned dispatcher.
pub async fn run_claimed(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    run_id: Uuid,
    conversation_id: Uuid,
) -> Result<(), RunError> {
    let repository = repository
        .clone()
        .with_authorization_actor(repository.agent_run_actor(run_id).await?);
    drive(
        &repository,
        provider,
        object_store,
        run_id,
        conversation_id,
        &mut RunMemo::default(),
    )
    .await
}

/// State one run reuses across its provider rounds. Conversation messages are
/// append-only, so a message converted for the provider (including inlined
/// attachments read from object storage) never needs converting again.
#[derive(Default)]
struct RunMemo {
    messages: HashMap<Uuid, ChatMessage>,
    /// Document text by file ID, so several `read_file` windows of one
    /// document load (or extract) it once per run.
    document_cache: documents::DocumentCache,
    initiator: Option<(Uuid, Uuid)>,
    catalog_map: Option<String>,
    settings: Option<AgentSettings>,
    /// The record form the run may propose values for, once looked up.
    record_form: Option<Option<RecordForm>>,
}

/// The form of the conversation's record when the run was started beside it
/// with the user's unsaved values. A form that can no longer be loaded, such
/// as one whose record was deleted, is left out rather than failing the run.
async fn run_record_form(
    repository: &AttricatRepository,
    run_id: Uuid,
    record_id: Option<Uuid>,
    context_id: Option<Uuid>,
) -> Result<Option<RecordForm>, RepositoryError> {
    let Some(record_id) = record_id else {
        return Ok(None);
    };
    let Some(draft) = repository.agent_run_record_form_draft(run_id).await? else {
        return Ok(None);
    };
    let draft_values =
        serde_json::from_value::<BTreeMap<String, String>>(draft).unwrap_or_default();
    match RecordForm::load(repository, record_id, context_id, draft_values).await {
        Ok(form) => Ok(Some(form)),
        Err(error) => {
            tracing::warn!(%run_id, %error, "agent run record form is unavailable");
            Ok(None)
        }
    }
}

/// What a provider round leaves the run to do next.
enum Round {
    /// Tool results were recorded, so the provider is asked again.
    Continue,
    /// The run completed, failed, or is waiting for an approval.
    Finished,
}

/// Sends the conversation to the provider round after round until the run
/// stops calling tools. The rounds run in a loop rather than by recursion, so
/// a run with many tool calls uses no more stack than a run with one.
async fn drive(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    run_id: Uuid,
    conversation_id: Uuid,
    memo: &mut RunMemo,
) -> Result<(), RunError> {
    for _ in 0..provider.max_tool_rounds() {
        let round = drive_round(
            repository,
            provider,
            object_store,
            run_id,
            conversation_id,
            memo,
        );
        // Boxed so the round's state lives on the heap, not in this future.
        match Box::pin(round).await? {
            Round::Continue => {}
            Round::Finished => return Ok(()),
        }
    }
    fail_run(
        repository,
        run_id,
        TOOL_LIMIT,
        "tool-call round limit exceeded",
    )
    .await?;
    Ok(())
}

async fn drive_round(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    run_id: Uuid,
    conversation_id: Uuid,
    memo: &mut RunMemo,
) -> Result<Round, RunError> {
    let conversation = repository.get_conversation(conversation_id).await?;
    let messages = repository.conversation_messages(conversation_id).await?;
    if memo.record_form.is_none() {
        memo.record_form = Some(
            run_record_form(
                repository,
                run_id,
                conversation.record_id,
                conversation.context_id,
            )
            .await?,
        );
    }
    let form = memo.record_form.as_ref().and_then(Option::as_ref);
    let form_prompt = form
        .map(|form| format!(" {RECORD_FORM_PROMPT} Record form: {}", form.describe()))
        .unwrap_or_default();
    let (actor, workspace) = match memo.initiator {
        Some(initiator) => initiator,
        None => *memo
            .initiator
            .insert(repository.agent_run_initiator(run_id).await?),
    };
    let auto_approval_prompt = if conversation.record_id.is_some()
        && conversation.auto_approve_user_id == Some(actor)
        && !provider.read_only()
    {
        format!(" {AUTO_APPROVAL_PROMPT}")
    } else {
        String::new()
    };
    let context_prompt = match conversation.record_id {
        Some(record_id) => format!(
            " This conversation is anchored to record {record_id} in attribute context {:?}. Before answering questions about what its preview shows, call get_record_context_preview with this record and context ID to see resolved inherited values (or get_record when no context is selected). Ground all responses in this record and its selected context, and do not assume values from another context apply here. For edits, always confirm before persisting changes.",
            conversation.context_id
        ),
        None => String::new(),
    };
    if memo.catalog_map.is_none() {
        // The list_blueprints tool would refuse a run without this permission.
        let may_read_blueprints = repository
            .principal_may(
                agent_tools::tool_actor(repository, actor),
                repository.workspace_id(),
                Permission::BlueprintsRead,
                None,
                None,
            )
            .await?;
        memo.catalog_map = Some(if may_read_blueprints {
            catalog_map(repository).await?
        } else {
            String::new()
        });
    }
    let catalog_map = memo.catalog_map.as_deref().unwrap_or_default();
    let settings = match memo.settings {
        Some(settings) => settings,
        None => *memo.settings.insert(repository.agent_settings().await?),
    };
    let mut request = vec![ChatMessage {
        role: "system".into(),
        content: Value::String(format!(
            "{}{context_prompt}{form_prompt}{auto_approval_prompt}{}{catalog_map}",
            run_system_prompt(provider.read_only()),
            language_prompt(conversation.language.as_deref())
        )),
        tool_call_id: None,
        tool_calls: None,
        provider_items: Vec::new(),
    }];
    // Newest first, so the images left out of a long history are the oldest.
    let mut image_bytes_left = MAX_REQUEST_IMAGE_BYTES;
    let mut history = Vec::with_capacity(messages.len());
    for message in messages.into_iter().rev() {
        let id = message.id;
        let mut converted = match memo.messages.get(&id) {
            Some(converted) => converted.clone(),
            None => {
                let converted = request_message(
                    repository,
                    object_store,
                    &mut memo.document_cache,
                    message,
                    image_bytes_left > 0,
                )
                .await;
                memo.messages.insert(id, converted.clone());
                converted
            }
        };
        limit_inline_images(&mut converted, &mut image_bytes_left);
        history.push(converted);
    }
    history.reverse();
    request.extend(normalize_tool_messages(history));
    let pending = Arc::new(Mutex::new(String::new()));
    let stream_pending = pending.clone();
    let mut tools = offered_tools(provider.read_only(), &settings);
    if form.is_some() {
        tools.push(record_form::propose_tool_definition());
    }
    let mut stream = Box::pin(provider.stream(request, tools, move |delta| {
        stream_pending
            .lock()
            .expect("agent delta buffer poisoned")
            .push_str(delta);
    }));
    // The provider callback is synchronous. Flush while its future waits for
    // network frames so subscribers see text before generation completes,
    // without a database write for every token.
    let mut tick = tokio::time::interval(DELTA_FLUSH_INTERVAL);
    tick.tick().await;
    let result = loop {
        tokio::select! {
            result = &mut stream => break result,
            _ = tick.tick() => flush_deltas(repository, run_id, &pending).await?,
        }
    };
    flush_deltas(repository, run_id, &pending).await?;
    MeteredCall {
        purpose: AgentUsagePurpose::AgentRun,
        user_id: actor,
        conversation_id: Some(conversation_id),
        run_id: Some(run_id),
    }
    .record(
        repository,
        provider,
        match &result {
            Ok(answer) => CallResult::Replied {
                usage: answer.usage,
                tool_calls: answer.tool_calls.len(),
            },
            Err(_) => CallResult::Failed,
        },
    )
    .await?;
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => {
            tracing::warn!(%run_id, %error, "agent provider request failed");
            let code = match error {
                ProviderError::ConversationTooLong => CONVERSATION_TOO_LONG,
                ProviderError::TooLarge(_) => PROVIDER_RESPONSE_TOO_LARGE,
                _ => PROVIDER_ERROR,
            };
            fail_run(repository, run_id, code, &error.to_string()).await?;
            return Ok(Round::Finished);
        }
    };
    let AssistantMessage {
        content,
        tool_calls,
        provider_items,
        ..
    } = answer;
    if let Some(content) = content {
        repository
            .append_conversation_message(
                conversation_id,
                Some(run_id),
                "assistant",
                Value::String(content.clone()),
            )
            .await?;
        repository
            .append_run_event(run_id, "message_completed", json!({"text": content}))
            .await?;
    }
    if !tool_calls.is_empty() {
        repository
            .append_assistant_tool_calls(
                conversation_id,
                run_id,
                json!({"tool_calls": tool_calls}),
                &provider_items,
            )
            .await?;
    }
    let mut executed_read = false;
    let mut awaiting_approval = false;
    let mut auto_approved = false;
    // Providers are asked not to parallelize calls, but persist every mutation
    // defensively if one still returns several. This keeps the assistant's
    // complete tool-call list matched by either an approval or a tool result.
    for call in tool_calls {
        // Some providers send nothing for a tool that takes no arguments.
        let raw_arguments = match call.function.arguments.trim() {
            "" => "{}",
            arguments => arguments,
        };
        let mut arguments: Value = match serde_json::from_str::<Value>(raw_arguments) {
            Ok(value) if value.is_object() => value,
            _ => {
                fail_run(
                    repository,
                    run_id,
                    INVALID_TOOL_ARGUMENTS,
                    "provider supplied invalid tool arguments",
                )
                .await?;
                return Ok(Round::Finished);
            }
        };
        if call.function.name == record_form::PROPOSE_TOOL
            && let Some(form) = form
        {
            executed_read = true;
            propose_form_values(repository, form, conversation_id, run_id, &call, arguments)
                .await?;
            continue;
        }
        let kind = match agent_tools::kind(&call.function.name) {
            // A tool the run did not offer, such as a mutation in a read-only
            // run, is never queued for approval even if the provider names it
            // anyway.
            Ok(_) if !offered(&call.function.name, provider.read_only(), &settings) => {
                fail_run(
                    repository,
                    run_id,
                    UNKNOWN_TOOL,
                    "provider requested a tool that was not offered",
                )
                .await?;
                return Ok(Round::Finished);
            }
            Ok(kind) => kind,
            Err(_) => {
                fail_run(
                    repository,
                    run_id,
                    UNKNOWN_TOOL,
                    "provider requested an unknown tool",
                )
                .await?;
                return Ok(Round::Finished);
            }
        };
        // A bulk edit's selection resolves to the explicit record list that
        // is approved, and an extension action to the action its extension
        // offers for the records. A proposal that cannot be resolved returns
        // to the agent as the tool's result, so it can narrow or correct it.
        let resolved = if call.function.name == bulk_edits::TOOL {
            Some(
                bulk_edits::resolve(
                    repository,
                    actor,
                    workspace,
                    arguments.clone(),
                    settings.bulk_edit_max_records,
                )
                .await,
            )
        } else if call.function.name == extension_actions::RUN_TOOL {
            Some(extension_actions::resolve(repository, actor, workspace, arguments.clone()).await)
        } else {
            None
        };
        match resolved {
            None => {}
            Some(Ok(resolved)) => arguments = resolved,
            Some(Err(error)) => {
                record_tool_result(
                    repository,
                    conversation_id,
                    run_id,
                    &call,
                    arguments,
                    Err(agent_tools::tool_error_payload(&error)),
                )
                .await?;
                executed_read = true;
                continue;
            }
        }
        if kind == ToolKind::Mutation {
            agent_tools::pin_record_versions(repository, &call.function.name, &mut arguments)
                .await?;
            let names = agent_tools::change_names(
                repository,
                actor,
                workspace,
                &call.function.name,
                &arguments,
            )
            .await?;
            let summary =
                match agent_tools::change_summary_named(&call.function.name, &arguments, &names) {
                    Ok(value) => value,
                    Err(_) => {
                        fail_run(
                            repository,
                            run_id,
                            INVALID_TOOL_ARGUMENTS,
                            "provider supplied invalid mutation arguments",
                        )
                        .await?;
                        return Ok(Round::Finished);
                    }
                };
            if auto_approves(&conversation, actor, &call.function.name, &arguments) {
                let tool = repository
                    .create_auto_approved_agent_tool_call(
                        run_id,
                        Some(&call.id),
                        &call.function.name,
                        arguments,
                        Some(&summary),
                        actor,
                    )
                    .await?;
                repository.append_run_event(run_id, "tool_call", json!({"tool_call_id":tool.id,"name":tool.tool_name,"state":AgentToolCallState::Approved,"auto_approved":true})).await?;
                auto_approved = true;
                continue;
            }
            let tool = repository
                .create_agent_tool_call(
                    run_id,
                    Some(&call.id),
                    &call.function.name,
                    arguments,
                    Some(&summary),
                    AgentToolCallState::PendingApproval,
                )
                .await?;
            repository.append_run_event(run_id, "tool_call", json!({"tool_call_id":tool.id,"name":tool.tool_name,"state":AgentToolCallState::PendingApproval})).await?;
            repository
                .append_run_event(
                    run_id,
                    "approval_required",
                    json!({"tool_call_id":tool.id,"change_summary":summary}),
                )
                .await?;
            awaiting_approval = true;
            continue;
        }
        executed_read = true;
        let tool = repository
            .create_agent_tool_call(
                run_id,
                Some(&call.id),
                &call.function.name,
                arguments.clone(),
                None,
                AgentToolCallState::PendingApproval,
            )
            .await?;
        let file_attachments = if matches!(call.function.name.as_str(), "view_image" | "read_file")
        {
            arguments
                .get("file_id")
                .and_then(Value::as_str)
                .and_then(|value| value.parse().ok())
                .map(|file_id| vec![file_id])
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let result =
            agent_tools::execute_read(repository, actor, workspace, &call.function.name, arguments)
                .await
                .map_err(|error| agent_tools::tool_error_payload(&error));
        let attached = match &result {
            Ok(value) | Err(value) if value.get("code").is_some() => &[][..],
            _ => &file_attachments,
        };
        finish_tool_call(
            repository,
            tool.id,
            conversation_id,
            run_id,
            &call,
            result,
            attached,
        )
        .await?;
    }
    // Auto-approved calls wait with any call that needs a person, and run
    // together once it is decided.
    if awaiting_approval {
        repository
            .transition_agent_run(run_id, AgentRunStatus::AwaitingApproval, None, None)
            .await?;
        return Ok(Round::Finished);
    }
    if auto_approved {
        // Auto-approval never covers an extension action, so nothing here
        // needs the extension runtime.
        execute_decided_calls(repository, provider, None, run_id).await?;
    }
    if executed_read || auto_approved {
        return Ok(Round::Continue);
    }
    repository
        .transition_agent_run(run_id, AgentRunStatus::Completed, None, None)
        .await?;
    let title_repository = repository.clone();
    let title_provider = provider.clone();
    tokio::spawn(async move {
        crate::conversation_title::maybe_generate_title(
            &title_repository,
            &title_provider,
            conversation_id,
            actor,
        )
        .await;
    });
    Ok(Round::Finished)
}
/// Records a proposal for the record form without approval, since it saves
/// nothing: the tool result tells the agent which fields were proposed, and
/// the proposal follows as a message the user can apply to the form.
async fn propose_form_values(
    repository: &AttricatRepository,
    form: &RecordForm,
    conversation_id: Uuid,
    run_id: Uuid,
    call: &ToolCall,
    arguments: Value,
) -> Result<(), RepositoryError> {
    let proposal = form.proposal(&arguments);
    let result = match &proposal {
        Some(proposal) => Ok(json!({
            "proposed": proposal.fields.keys().collect::<Vec<_>>(),
            "skipped": proposal.skipped,
            "shown_to_user": !proposal.fields.is_empty(),
        })),
        None => Err(agent_tools::tool_error_payload(
            &agent_tools::ToolError::InvalidArguments(
                "fields must map field codes to values".into(),
            ),
        )),
    };
    record_tool_result(repository, conversation_id, run_id, call, arguments, result).await?;
    if let Some(proposal) = proposal.filter(|proposal| !proposal.fields.is_empty()) {
        repository
            .append_conversation_message(
                conversation_id,
                Some(run_id),
                "assistant",
                form.proposal_message(&proposal),
            )
            .await?;
    }
    Ok(())
}

/// Records a call that needs no approval and whose result is already known.
async fn record_tool_result(
    repository: &AttricatRepository,
    conversation_id: Uuid,
    run_id: Uuid,
    call: &ToolCall,
    arguments: Value,
    result: Result<Value, Value>,
) -> Result<(), RepositoryError> {
    let tool = repository
        .create_agent_tool_call(
            run_id,
            Some(&call.id),
            &call.function.name,
            arguments,
            None,
            AgentToolCallState::PendingApproval,
        )
        .await?;
    finish_tool_call(
        repository,
        tool.id,
        conversation_id,
        run_id,
        call,
        result,
        &[],
    )
    .await
}

/// Completes a recorded call with its result, and appends the tool message
/// that carries the result (and any attached files) back to the provider.
async fn finish_tool_call(
    repository: &AttricatRepository,
    tool_call_id: Uuid,
    conversation_id: Uuid,
    run_id: Uuid,
    call: &ToolCall,
    result: Result<Value, Value>,
    file_attachments: &[Uuid],
) -> Result<(), RepositoryError> {
    let payload = match &result {
        Ok(value) | Err(value) => value,
    };
    let message = json!({"tool_call_id": call.id, "name": call.function.name, "result": payload});
    repository
        .complete_agent_tool_call_with_message(
            tool_call_id,
            result,
            conversation_id,
            run_id,
            message,
            file_attachments,
        )
        .await?;
    Ok(())
}

async fn flush_deltas(
    repository: &AttricatRepository,
    run_id: Uuid,
    pending: &Mutex<String>,
) -> Result<(), RepositoryError> {
    let text = std::mem::take(&mut *pending.lock().expect("agent delta buffer poisoned"));
    if !text.is_empty() {
        repository
            .append_run_event(run_id, "message_delta", json!({"text": text}))
            .await?;
    }
    Ok(())
}

/// Continues a paused run after its durable decision. Approved mutations are
/// executed once; rejected calls become structured tool results. The run is
/// then sent back to the provider with that result in thread history.
pub async fn resume(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    extensions: &ExtensionRuntime,
    run_id: Uuid,
) -> Result<(), RunError> {
    repository
        .transition_agent_run(run_id, AgentRunStatus::Running, None, None)
        .await?;
    resume_claimed(repository, provider, object_store, extensions, run_id).await
}

/// Resumes a decision-bearing run after the dispatcher claimed it.
/// `extensions` runs the commands of approved extension actions.
pub async fn resume_claimed(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    object_store: &Arc<dyn ObjectStore>,
    extensions: &ExtensionRuntime,
    run_id: Uuid,
) -> Result<(), RunError> {
    let scoped = repository
        .clone()
        .with_authorization_actor(repository.agent_run_actor(run_id).await?);
    let repository = &scoped;
    let agent_run = repository.get_agent_run(run_id).await?;
    execute_decided_calls(repository, provider, Some(extensions), run_id).await?;
    // Normal resumes are queued only after every sibling decision. Keep this
    // guard for legacy partial resumes as well: the provider must never see
    // an incomplete tool-result set.
    if repository.has_pending_agent_tool_calls(run_id).await? {
        repository
            .transition_agent_run(run_id, AgentRunStatus::AwaitingApproval, None, None)
            .await?;
        return Ok(());
    }
    run_claimed(
        repository,
        provider,
        object_store,
        run_id,
        agent_run.conversation_id,
    )
    .await
}

/// Executes a run's decided calls, approved ones after re-authorizing the
/// initiating user, and records each result. `repository` acts as that user.
/// `extensions` runs approved extension actions, which only a resumed run has.
async fn execute_decided_calls(
    repository: &AttricatRepository,
    provider: &OpenAiCompatibleClient,
    extensions: Option<&ExtensionRuntime>,
    run_id: Uuid,
) -> Result<(), RunError> {
    let agent_run = repository.get_agent_run(run_id).await?;
    let (actor, workspace) = repository.agent_run_initiator(run_id).await?;
    for call in repository.decided_agent_tool_calls(run_id).await? {
        let result = if call.state == AgentToolCallState::Approved && provider.read_only() {
            // Approved before the deployment became read-only.
            Err(
                json!({"code":"disabled_in_demo","message":"Agent changes are turned off in this deployment."}),
            )
        } else if call.state == AgentToolCallState::Approved {
            let audited_repository = || {
                repository.clone().with_audit_context(agent_audit_context(
                    agent_tools::tool_actor(repository, actor),
                    &agent_run,
                    &call,
                ))
            };
            if !mutation_authorized(
                repository,
                actor,
                workspace,
                &call.tool_name,
                &call.arguments,
            )
            .await?
            {
                Err(
                    json!({"code":"forbidden","message":"The initiating user is no longer authorized to make this change."}),
                )
            } else if call.tool_name == bulk_edits::TOOL {
                let audit_actor = agent_tools::tool_actor(repository, actor);
                bulk_edits::execute(repository, actor, workspace, &agent_run, &call, |record| {
                    AuditContext {
                        target: json!({"id": record}),
                        ..agent_audit_context(audit_actor, &agent_run, &call)
                    }
                })
                .await
            } else if call.tool_name == extension_actions::RUN_TOOL
                && let Some(extensions) = extensions
            {
                let language = repository
                    .get_conversation(agent_run.conversation_id)
                    .await?
                    .language;
                extension_actions::execute(
                    &audited_repository(),
                    extensions,
                    actor,
                    workspace,
                    &call,
                    language.as_deref(),
                )
                .await
            } else {
                agent_tools::execute_mutation(
                    &audited_repository(),
                    actor,
                    &call.tool_name,
                    call.arguments.clone(),
                )
                .await
                .map_err(|error| agent_tools::tool_error_payload(&error))
            }
        } else {
            Err(
                json!({"code":"rejected","message":"The requested change was rejected by a human approver."}),
            )
        };
        let payload = match &result {
            Ok(value) | Err(value) => value.clone(),
        };
        repository.complete_agent_tool_call(call.id, result).await?;
        repository.append_conversation_message(agent_run.conversation_id, Some(run_id), "tool", json!({"tool_call_id":call.provider_call_id,"name":call.tool_name,"result":payload})).await?;
    }
    Ok(())
}

/// A run refused for this will fail the same way until history shrinks, so the
/// web app tells the user to start a new conversation.
const CONVERSATION_TOO_LONG: &str = "conversation_too_long";
/// The model's reply went over a limit on what a run keeps of it, such as
/// the length of one tool call's arguments. Asking for less at a time helps.
const PROVIDER_RESPONSE_TOO_LARGE: &str = "provider_response_too_large";
const PROVIDER_ERROR: &str = "provider_error";
/// The run used every tool-call round its provider configuration allows.
const TOOL_LIMIT: &str = "tool_limit";
const INVALID_TOOL_ARGUMENTS: &str = "invalid_tool_arguments";
/// The provider named a tool that does not exist or was not offered.
const UNKNOWN_TOOL: &str = "unknown_tool";

pub(crate) async fn fail_run(
    repository: &AttricatRepository,
    run_id: Uuid,
    code: &str,
    message: &str,
) -> Result<(), RepositoryError> {
    repository
        .append_run_event(run_id, "error", json!({"code":code,"message":message}))
        .await?;
    repository
        .transition_agent_run(run_id, AgentRunStatus::Failed, Some(code), Some(message))
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::authorization::{ToolAuthorization, mutation_authorization};
    use super::messages::{OMITTED_IMAGE_NOTE, UNANSWERED_TOOL_CALL_RESULT};
    use super::prompts::{READ_ONLY_PROMPT, SYSTEM_PROMPT_SECTIONS, system_prompt};
    use super::{auto_approves, limit_inline_images, normalize_tool_messages};
    use crate::agent_provider::{ChatMessage, ToolCall};
    use crate::repository::{AgentSettings, BulkEditPolicy};
    use attricat_domain::permissions::Permission;
    use serde_json::json;
    use uuid::Uuid;

    fn message(role: &str, content: serde_json::Value) -> ChatMessage {
        ChatMessage {
            role: role.into(),
            content,
            tool_call_id: None,
            tool_calls: None,
            provider_items: Vec::new(),
        }
    }

    fn assistant_calling(ids: &[&str]) -> ChatMessage {
        let calls = ids
            .iter()
            .map(|id| json!({"id": id, "type": "function", "function": {"name": "get_record", "arguments": "{}"}}))
            .collect::<Vec<_>>();
        ChatMessage {
            tool_calls: Some(serde_json::from_value::<Vec<ToolCall>>(json!(calls)).unwrap()),
            provider_items: Vec::new(),
            ..message("assistant", serde_json::Value::Null)
        }
    }

    fn tool_result(id: &str, content: serde_json::Value) -> ChatMessage {
        ChatMessage {
            tool_call_id: Some(id.into()),
            ..message("tool", content)
        }
    }

    #[test]
    fn unanswered_tool_calls_get_a_result_so_the_conversation_keeps_working() {
        let normalized = normalize_tool_messages(vec![
            message("user", json!("first")),
            assistant_calling(&["a"]),
            message("user", json!("second")),
        ]);
        let roles: Vec<_> = normalized.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "user"]);
        assert_eq!(normalized[2].tool_call_id.as_deref(), Some("a"));
        assert_eq!(normalized[2].content, json!(UNANSWERED_TOOL_CALL_RESULT));
    }

    #[test]
    fn tool_results_move_next_to_their_calls_and_orphans_are_dropped() {
        let normalized = normalize_tool_messages(vec![
            assistant_calling(&["a", "b"]),
            message("user", json!("sent during the run")),
            tool_result("b", json!("b result")),
            tool_result("a", json!("a result")),
            tool_result("gone", json!("no call")),
        ]);
        let ids: Vec<_> = normalized
            .iter()
            .map(|m| m.tool_call_id.as_deref())
            .collect();
        assert_eq!(ids, [None, Some("a"), Some("b"), None]);
        assert_eq!(normalized[3].role, "user");
    }

    #[test]
    fn repeated_tool_call_ids_keep_each_result_with_its_own_call() {
        let normalized = normalize_tool_messages(vec![
            assistant_calling(&["call_0"]),
            tool_result("call_0", json!("first")),
            assistant_calling(&["call_0"]),
            tool_result("call_0", json!("second")),
        ]);
        assert_eq!(normalized[1].content, json!("first"));
        assert_eq!(normalized[3].content, json!("second"));
    }

    #[test]
    fn tool_images_move_to_a_user_message_after_the_results() {
        let image = json!({"type":"image_url","image_url":{"url":"data:image/png;base64,AA"}});
        let text = json!({"type":"text","text":"{}"});
        let normalized = normalize_tool_messages(vec![
            assistant_calling(&["a"]),
            tool_result("a", json!([text, image])),
        ]);
        assert_eq!(normalized[1].content, json!([text]));
        assert_eq!(normalized[2].role, "user");
        assert_eq!(normalized[2].content, json!([image]));
    }

    #[test]
    fn images_past_the_request_budget_become_a_note() {
        let image = |url: &str| json!({"type":"image_url","image_url":{"url":url}});
        let mut newest = message("user", json!([image("aaaa")]));
        let mut older = message("user", json!([image("bbbb")]));
        let mut left = 6;
        limit_inline_images(&mut newest, &mut left);
        limit_inline_images(&mut older, &mut left);
        assert_eq!(newest.content, json!([image("aaaa")]));
        assert_eq!(
            older.content,
            json!([{"type":"text","text":OMITTED_IMAGE_NOTE}])
        );
        assert_eq!(left, 0);
    }

    #[test]
    fn every_mutation_tool_has_an_authorization_and_audit_permission() {
        for tool in crate::agent_tools::definitions() {
            let name = tool.function.name;
            if crate::agent_tools::kind(name).unwrap() == crate::agent_tools::ToolKind::Mutation {
                assert!(
                    mutation_authorization(name, &json!({})).is_some(),
                    "{name} has no mutation authorization"
                );
            }
        }
        assert_eq!(
            mutation_authorization("acknowledge_rule_finding", &json!({})),
            Some(ToolAuthorization::Permission(Permission::RulesManage, None))
        );
        let record = Uuid::new_v4();
        assert_eq!(
            mutation_authorization("add_record_comment", &json!({"record_id": record})),
            Some(ToolAuthorization::Permission(
                Permission::RecordsRead,
                Some(record)
            ))
        );
        assert_eq!(
            mutation_authorization("delete_notifications", &json!({})),
            Some(ToolAuthorization::OwnNotifications)
        );
    }

    #[test]
    fn prompt_explains_error_codes() {
        let prompt = system_prompt();
        for text in [
            "record_check_failed",
            "transition_conditions_unmet",
            "rule_violation",
            "publication_checks_failed",
            "rule_dry_run_required",
            "rule_has_existing_violations",
            "details.violations",
            "get_record_controls",
            "get_record_publication_readiness",
            "status_transition_forbidden",
            "status_separation_of_duties",
            "record_locked",
            "status_precondition_required",
            "records.unlock",
            "unique_key_conflict",
            "relationship_cycle",
            "relationship_target_type_mismatch",
            "unique_key_duplicates",
            "relationship_hierarchy_violations",
            "details.operation_index",
        ] {
            assert!(prompt.contains(text), "{text}");
        }
    }

    #[test]
    fn prompt_treats_entity_as_a_record() {
        let prompt = system_prompt();
        assert!(prompt.contains("Some users still say entity; it means a record."));
        assert!(prompt.contains("call them records"));
    }

    #[test]
    fn prompt_names_the_interface_language() {
        assert!(super::language_prompt(Some("pl")).contains("interface language is pl"));
        assert_eq!(super::language_prompt(None), "");
    }

    #[test]
    fn read_only_runs_offer_reads_and_say_so() {
        let defaults = AgentSettings::default();
        let tools = super::offered_tools(true, &defaults);
        assert!(!tools.is_empty());
        for tool in &tools {
            assert!(
                matches!(
                    crate::agent_tools::kind(tool.function.name),
                    Ok(crate::agent_tools::ToolKind::Read)
                ),
                "{}",
                tool.function.name
            );
        }
        assert!(
            super::offered_tools(false, &defaults).len() > tools.len(),
            "writable runs offer mutations too"
        );
        assert!(super::run_system_prompt(true).ends_with(READ_ONLY_PROMPT));
        assert_eq!(super::run_system_prompt(false), system_prompt());
    }

    #[test]
    fn prompt_states_each_rule_once() {
        let prompt = system_prompt();
        // Status changes go through apply_record_batch with a precondition;
        // the prompt must not also tell the agent it cannot change statuses.
        assert!(!prompt.contains("cannot change statuses"));
        assert_eq!(prompt.matches("expected_updated_at").count(), 1);
        assert_eq!(prompt.matches("never retry").count(), 1);
        assert_eq!(prompt.to_lowercase().matches("retry").count(), 1);
        for section in SYSTEM_PROMPT_SECTIONS {
            assert_eq!(section.trim(), section, "sections are joined with spaces");
        }
    }

    #[test]
    fn per_record_bulk_policy_withholds_only_the_bulk_tool() {
        let names = |settings: &AgentSettings| {
            super::offered_tools(false, settings)
                .into_iter()
                .map(|tool| tool.function.name)
                .collect::<Vec<_>>()
        };
        let per_proposal = names(&AgentSettings::default());
        let per_record = names(&AgentSettings {
            bulk_edits: BulkEditPolicy::PerRecord,
            ..AgentSettings::default()
        });
        assert!(per_proposal.contains(&crate::bulk_edits::TOOL));
        assert!(!per_record.contains(&crate::bulk_edits::TOOL));
        assert!(per_record.contains(&"set_record_values"));
        assert_eq!(per_record.len() + 1, per_proposal.len());
    }

    #[test]
    fn relationship_mutations_require_record_scoped_write_permission() {
        let id = Uuid::new_v4();
        for name in [
            "replace_record_relationships",
            "remove_record_relationships",
            "remove_record_values",
            "restore_record_value",
            "update_record_annotations",
        ] {
            assert_eq!(
                mutation_authorization(name, &json!({"record_id":id})),
                Some(ToolAuthorization::Permission(
                    Permission::RecordsWrite,
                    Some(id)
                ))
            );
            assert_eq!(
                mutation_authorization(name, &json!({"record_id":"invalid"})),
                Some(ToolAuthorization::Permission(
                    Permission::RecordsWrite,
                    None
                ))
            );
        }
    }

    #[test]
    fn context_edits_require_context_scoped_write_permission() {
        let id = Uuid::new_v4();
        for name in ["update_context", "delete_context"] {
            assert_eq!(
                mutation_authorization(name, &json!({"context_id":id})),
                Some(ToolAuthorization::Permission(
                    Permission::ContextsWrite,
                    Some(id)
                ))
            );
        }
    }

    #[test]
    fn auto_approval_covers_only_its_holders_edits_to_the_conversation_record() {
        let holder = uuid::Uuid::new_v4();
        let record = uuid::Uuid::new_v4();
        let conversation = crate::repository::Conversation {
            id: uuid::Uuid::new_v4(),
            workspace_id: uuid::Uuid::new_v4(),
            created_by_user_id: Some(holder),
            title: String::new(),
            title_source: "manual".into(),
            record_id: Some(record),
            context_id: None,
            language: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            archived_at: None,
            auto_approve_user_id: Some(holder),
            auto_approve_enabled_at: Some(chrono::Utc::now()),
        };
        let on_record = serde_json::json!({"record_id": record.to_string()});
        for tool in [
            "set_record_values",
            "replace_record_relationships",
            "update_record_annotations",
            "link_file",
            "add_record_comment",
        ] {
            assert!(
                auto_approves(&conversation, holder, tool, &on_record),
                "{tool}"
            );
        }
        // Destructive and publishing changes, and anything beyond the record.
        for tool in [
            "delete_record",
            "publish_record",
            "migrate_record",
            "duplicate_record",
            "apply_record_batch",
            "bulk_set_record_values",
        ] {
            assert!(
                !auto_approves(&conversation, holder, tool, &on_record),
                "{tool}"
            );
        }
        let other_record = serde_json::json!({"record_id": uuid::Uuid::new_v4().to_string()});
        assert!(!auto_approves(
            &conversation,
            holder,
            "set_record_values",
            &other_record
        ));
        assert!(!auto_approves(
            &conversation,
            holder,
            "set_record_values",
            &serde_json::json!({})
        ));
        // Someone else's runs in the same conversation still ask.
        assert!(!auto_approves(
            &conversation,
            uuid::Uuid::new_v4(),
            "set_record_values",
            &on_record
        ));
        let switched_off = crate::repository::Conversation {
            auto_approve_user_id: None,
            auto_approve_enabled_at: None,
            ..conversation
        };
        assert!(!auto_approves(
            &switched_off,
            holder,
            "set_record_values",
            &on_record
        ));
    }
}

use crate::http::lists::List;
use crate::http::openapi::{Accepted, Created};
use attricat_domain::states::AgentRunStatus;
use axum::response::NoContent;
use std::convert::Infallible;

use async_stream::stream;
use axum::{
    Extension, Json,
    extract::State,
    http::HeaderMap,
    response::sse::{Event, KeepAlive, Sse},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
    openapi::EventStream,
};
use crate::{
    agents::{
        MAX_CONVERSATION_ATTACHMENTS, MAX_CONVERSATION_MESSAGE_BYTES, MAX_CONVERSATION_TITLE_BYTES,
    },
    repository::{ApprovalDecision, ConversationScope},
};
use attricat_domain::permissions::Permission;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateConversation {
    #[serde(default)]
    title: String,
    #[serde(default)]
    record_id: Option<Uuid>,
    #[serde(default)]
    context_id: Option<Uuid>,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SendMessage {
    pub content: String,
    #[serde(default)]
    pub attachment_ids: Vec<Uuid>,
    /// The sender's BCP 47 interface language; the agent replies in it.
    #[serde(default)]
    pub language: Option<String>,
    /// Unsaved values of the record form beside a record's conversation, by
    /// field code. The run may then propose values for that form.
    #[serde(default)]
    pub draft_values: Option<std::collections::BTreeMap<String, String>>,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SetAutoApproval {
    enabled: bool,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateConversation {
    title: String,
}
#[derive(Deserialize, Default, schemars::JsonSchema)]
pub(super) struct ApprovalQuery {
    conversation_id: Option<Uuid>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ConversationResponse {
    id: Uuid,
    title: String,
}
#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "AgentRunResponse")]
pub(super) struct RunResponse {
    id: Uuid,
    status: AgentRunStatus,
}

const MAX_CONVERSATION_SEARCH_CHARS: usize = 120;
const MAX_CONVERSATION_SEARCH_CURSOR_BYTES: usize = 128;
const CONVERSATION_SEARCH_PAGE_SIZE: usize = 30;
const LAST_EVENT_ID_HEADER: &str = "last-event-id";

fn validate_title(title: &str) -> Result<(), ApiError> {
    if title.len() > MAX_CONVERSATION_TITLE_BYTES {
        return Err(ApiError::invalid_input(format!(
            "title must be at most {MAX_CONVERSATION_TITLE_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Canonicalizes a client interface language for the agent prompt.
pub(super) fn conversation_language(language: &str) -> Result<String, ApiError> {
    attricat_lexicon::canonical_language(language)
        .ok_or_else(|| ApiError::invalid_input(format!("unsupported language '{language}'")))
}

/// Agent routes answer `agents_disabled` while the operator has agents off
/// for the workspace. Member authorization runs first, so it has inserted the
/// scoped repository.
pub(super) async fn require_agents_enabled(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, ApiError> {
    let Some(ScopedRepository(repository)) = request.extensions().get::<ScopedRepository>() else {
        return Err(ApiError::unauthenticated());
    };
    repository.require_agents_enabled().await?;
    Ok(next.run(request).await)
}

pub(super) fn configured(
    state: &AppState,
) -> Result<&crate::agents::AgentProviderConfig, ApiError> {
    state
        .agent_provider
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("agents are not configured"))
}

pub(super) async fn create_conversation(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(input): ApiJson<CreateConversation>,
) -> Result<Created<ConversationResponse>, ApiError> {
    validate_title(&input.title)?;
    if input.context_id.is_some() && input.record_id.is_none() {
        return Err(ApiError::invalid_input(
            "context_id requires record_id".into(),
        ));
    }
    let conversation = if let Some(record_id) = input.record_id {
        require_record_permission(
            &repository,
            user,
            workspace,
            Permission::RecordsRead,
            record_id,
        )
        .await?;
        repository
            .get_record(record_id)
            .await?
            .ok_or_else(|| ApiError::not_found("record"))?;
        if let Some(context_id) = input.context_id {
            repository
                .get_context_by_id(context_id)
                .await?
                .ok_or_else(|| ApiError::invalid_input("unknown context".into()))?;
        }
        repository
            .create_record_conversation(user, &input.title, record_id, input.context_id)
            .await?
    } else {
        repository
            .create_conversation(Some(user), &input.title)
            .await?
    };
    Ok(Created(ConversationResponse {
        id: conversation.id,
        title: conversation.title,
    }))
}

fn request_actor(
    repository: &crate::repository::AttricatRepository,
    user_id: Uuid,
) -> crate::repository::AuthorizationActor {
    repository
        .authorization_actor()
        .unwrap_or(crate::repository::AuthorizationActor {
            user_id,
            token_id: None,
        })
}

/// Fails with `403` unless the request's actor holds `permission` on the record.
async fn require_record_permission(
    repository: &crate::repository::AttricatRepository,
    user: Uuid,
    workspace: Uuid,
    permission: Permission,
    record_id: Uuid,
) -> Result<(), ApiError> {
    if repository
        .principal_may(
            request_actor(repository, user),
            workspace,
            permission,
            Some(record_id),
            None,
        )
        .await?
    {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

pub(super) async fn readable_conversation(
    repository: &crate::repository::AttricatRepository,
    user: Uuid,
    workspace: Uuid,
    id: Uuid,
) -> Result<crate::repository::Conversation, ApiError> {
    let conversation = repository.get_conversation(id).await?;
    if let Some(record_id) = conversation.record_id {
        require_record_permission(
            repository,
            user,
            workspace,
            Permission::RecordsRead,
            record_id,
        )
        .await?;
    }
    Ok(conversation)
}

/// Keeps items that are either not record-bound or bound to a record the
/// user may read, authorizing every record in one query.
async fn retain_readable<T>(
    repository: &crate::repository::AttricatRepository,
    user: Uuid,
    workspace: Uuid,
    items: Vec<T>,
    record_of: impl Fn(&T) -> Option<Uuid>,
) -> Result<Vec<T>, ApiError> {
    let mut record_ids = items.iter().filter_map(&record_of).collect::<Vec<_>>();
    record_ids.sort_unstable();
    record_ids.dedup();
    let readable = if repository
        .principal_token_permits(
            request_actor(repository, user),
            workspace,
            Permission::RecordsRead,
        )
        .await?
    {
        repository
            .authorized_record_ids(user, workspace, Permission::RecordsRead, &record_ids)
            .await?
    } else {
        Default::default()
    };
    Ok(items
        .into_iter()
        .filter(|item| record_of(item).is_none_or(|record_id| readable.contains(&record_id)))
        .collect())
}

#[derive(Deserialize, Default, schemars::JsonSchema)]
pub(super) struct ConversationSearchQuery {
    #[serde(default)]
    q: String,
    cursor: Option<String>,
    /// Only conversations about this record; `scope` does not apply.
    record_id: Option<Uuid>,
    /// Narrows `record_id` to one context.
    context_id: Option<Uuid>,
    #[serde(default)]
    scope: ConversationListScope,
}

/// Which conversations a listing without `record_id` includes.
#[derive(Deserialize, Default, Clone, Copy, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum ConversationListScope {
    /// Conversations about a record are listed on that record instead.
    #[default]
    Unattached,
    All,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ConversationSearchPage {
    items: Vec<crate::repository::Conversation>,
    next_cursor: Option<String>,
}

pub(super) async fn search_conversations(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<ConversationSearchQuery>,
) -> Result<Json<ConversationSearchPage>, ApiError> {
    let search = query.q.trim();
    if search.chars().count() > MAX_CONVERSATION_SEARCH_CHARS || search.contains('\0') {
        return Err(ApiError::invalid_input(
            "invalid conversation search".into(),
        ));
    }
    if query
        .cursor
        .as_ref()
        .is_some_and(|cursor| cursor.len() > MAX_CONVERSATION_SEARCH_CURSOR_BYTES)
    {
        return Err(ApiError::invalid_input("invalid cursor".into()));
    }
    let before = query
        .cursor
        .map(|cursor| {
            let (date, id) = cursor
                .split_once('|')
                .ok_or_else(|| ApiError::invalid_input("invalid cursor".into()))?;
            let date = date
                .parse::<chrono::DateTime<chrono::Utc>>()
                .map_err(|_| ApiError::invalid_input("invalid cursor".into()))?;
            let id = id
                .parse::<Uuid>()
                .map_err(|_| ApiError::invalid_input("invalid cursor".into()))?;
            Ok::<_, ApiError>((date, id))
        })
        .transpose()?;
    let scope = match (query.record_id, query.context_id) {
        (Some(record_id), context_id) => {
            require_record_permission(
                &repository,
                user,
                workspace,
                Permission::RecordsRead,
                record_id,
            )
            .await?;
            ConversationScope::Record {
                record_id,
                context_id,
            }
        }
        (None, Some(_)) => {
            return Err(ApiError::invalid_input(
                "context_id requires record_id".into(),
            ));
        }
        (None, None) => match query.scope {
            ConversationListScope::Unattached => ConversationScope::Unattached,
            ConversationListScope::All => ConversationScope::All,
        },
    };
    let mut rows = repository
        .search_conversations(
            search,
            scope,
            before,
            (CONVERSATION_SEARCH_PAGE_SIZE + 1) as i64,
        )
        .await?;
    let has_more = rows.len() > CONVERSATION_SEARCH_PAGE_SIZE;
    rows.truncate(CONVERSATION_SEARCH_PAGE_SIZE);
    let next_cursor = if has_more {
        rows.last()
            .map(|row| format!("{}|{}", row.updated_at.to_rfc3339(), row.id))
    } else {
        None
    };
    let items = retain_readable(&repository, user, workspace, rows, |c| c.record_id).await?;
    Ok(Json(ConversationSearchPage { items, next_cursor }))
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ConversationDetail {
    #[serde(flatten)]
    conversation: crate::repository::Conversation,
    /// The agent can only read here, in a demo, so the client can say so.
    read_only: bool,
}

pub(super) async fn get_conversation(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
) -> Result<Json<ConversationDetail>, ApiError> {
    Ok(Json(ConversationDetail {
        conversation: readable_conversation(&repository, user, workspace, conversation_id).await?,
        read_only: state
            .agent_provider
            .as_ref()
            .is_some_and(|config| config.read_only)
            || super::demo::is_demo_workspace(&state, workspace).await?,
    }))
}

pub(super) async fn update_conversation(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateConversation>,
) -> Result<Json<crate::repository::Conversation>, ApiError> {
    validate_title(&input.title)?;
    readable_conversation(&repository, user, workspace, conversation_id).await?;
    Ok(Json(
        repository
            .update_conversation_title(conversation_id, &input.title)
            .await?,
    ))
}

/// Switches a record conversation's auto-approval on for the caller, who
/// must be able to edit the record, or off. Any reader may switch it off.
pub(super) async fn set_auto_approval(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<SetAutoApproval>,
) -> Result<Json<crate::repository::Conversation>, ApiError> {
    let conversation = readable_conversation(&repository, user, workspace, conversation_id).await?;
    let Some(record_id) = conversation.record_id else {
        return Err(ApiError::invalid_input(
            "auto-approval needs a conversation about a record".into(),
        ));
    };
    if input.enabled {
        require_record_permission(
            &repository,
            user,
            workspace,
            Permission::RecordsWrite,
            record_id,
        )
        .await?;
    }
    Ok(Json(
        repository
            .set_conversation_auto_approval(conversation_id, input.enabled.then_some(user))
            .await?,
    ))
}

pub(super) async fn delete_conversation(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    readable_conversation(&repository, user, workspace, conversation_id).await?;
    repository.archive_conversation(conversation_id).await?;
    Ok(NoContent)
}

pub(super) async fn list_messages(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
) -> Result<List<crate::repository::ConversationMessage>, ApiError> {
    readable_conversation(&repository, user, workspace, conversation_id).await?;
    Ok(List(
        repository.conversation_messages(conversation_id).await?,
    ))
}

pub(super) async fn list_runs(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
) -> Result<List<crate::repository::AgentRun>, ApiError> {
    readable_conversation(&repository, user, workspace, conversation_id).await?;
    Ok(List(
        repository
            .agent_runs_for_conversation(conversation_id)
            .await?,
    ))
}

/// One run, so a client whose event stream ended without a `terminal` event
/// (its events were purged, or it resumed after the last one) can tell
/// whether the run has finished.
pub(super) async fn get_run(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
) -> Result<Json<crate::repository::AgentRun>, ApiError> {
    let run = repository.get_agent_run(run_id).await?;
    readable_conversation(&repository, user, workspace, run.conversation_id).await?;
    Ok(Json(run))
}

pub(super) async fn send_message(
    State(state): State<AppState>,
    principal @ AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(conversation_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<SendMessage>,
) -> Result<Accepted<RunResponse>, ApiError> {
    if (input.content.trim().is_empty() && input.attachment_ids.is_empty())
        || input.content.len() > MAX_CONVERSATION_MESSAGE_BYTES
    {
        return Err(ApiError::invalid_input(format!(
            "content must be between 1 and {MAX_CONVERSATION_MESSAGE_BYTES} bytes unless attachments are included"
        )));
    }
    if input.attachment_ids.len() > MAX_CONVERSATION_ATTACHMENTS {
        return Err(ApiError::invalid_input(format!(
            "a message may include at most {MAX_CONVERSATION_ATTACHMENTS} attachments"
        )));
    }
    if input
        .attachment_ids
        .iter()
        .collect::<std::collections::HashSet<_>>()
        .len()
        != input.attachment_ids.len()
    {
        return Err(ApiError::invalid_input(
            "attachment_ids must not contain duplicates".into(),
        ));
    }
    let language = input
        .language
        .as_deref()
        .map(conversation_language)
        .transpose()?;
    if let Some(draft_values) = &input.draft_values {
        attricat_agent_runtime::record_form::check_draft_values(draft_values)
            .map_err(ApiError::invalid_input)?;
    }
    let conversation =
        readable_conversation(&repository, user, workspace_id, conversation_id).await?;
    if input.draft_values.is_some() && conversation.record_id.is_none() {
        return Err(ApiError::invalid_input(
            "draft_values need a conversation about a record".into(),
        ));
    }
    let config = configured(&state)?;
    if let Some(language) = &language {
        repository
            .set_conversation_language(conversation_id, language)
            .await?;
    }
    let run = repository
        .with_authorization_actor(principal.actor())
        .submit_agent_message_with_record_form(
            conversation_id,
            user,
            Value::String(input.content),
            &input.attachment_ids,
            config.snapshot(),
            input.draft_values.map(|values| json!(values)).as_ref(),
        )
        .await?;
    Ok(Accepted(RunResponse {
        id: run.id,
        status: run.status,
    }))
}

pub(super) async fn list_pending_approvals(
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<ApprovalQuery>,
) -> Result<List<crate::repository::AgentToolCall>, ApiError> {
    if let Some(id) = query.conversation_id {
        readable_conversation(&repository, user, workspace, id).await?;
    }
    let calls = repository
        .pending_agent_tool_calls(query.conversation_id)
        .await?;
    let mut run_ids = calls.iter().map(|call| call.run_id).collect::<Vec<_>>();
    run_ids.sort_unstable();
    run_ids.dedup();
    let run_records = repository.run_conversation_records(&run_ids).await?;
    // Calls whose conversation is gone or archived are not shown.
    let calls = calls
        .into_iter()
        .filter(|call| run_records.contains_key(&call.run_id))
        .collect();
    Ok(List(
        retain_readable(&repository, user, workspace, calls, |call| {
            run_records.get(&call.run_id).copied().flatten()
        })
        .await?,
    ))
}

pub(super) async fn approve(
    State(state): State<AppState>,
    principal @ AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(tool_call_id): ApiPath<Uuid>,
) -> Result<Json<ToolCallDecision>, ApiError> {
    decide_and_enqueue(
        &state,
        repository.with_authorization_actor(principal.actor()),
        tool_call_id,
        user,
        workspace_id,
        ApprovalDecision::Approve,
    )
    .await
}
pub(super) async fn reject(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(tool_call_id): ApiPath<Uuid>,
) -> Result<Json<ToolCallDecision>, ApiError> {
    decide_and_enqueue(
        &state,
        repository,
        tool_call_id,
        user,
        workspace_id,
        ApprovalDecision::Reject,
    )
    .await
}
/// A tool call after it was approved or rejected.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ToolCallDecision {
    tool_call_id: Uuid,
    state: attricat_domain::states::AgentToolCallState,
    run_id: Uuid,
}

async fn decide_and_enqueue(
    state: &AppState,
    repository: crate::repository::AttricatRepository,
    tool_call_id: Uuid,
    user: Uuid,
    workspace_id: Uuid,
    decision: ApprovalDecision,
) -> Result<Json<ToolCallDecision>, ApiError> {
    let call = repository.get_agent_tool_call(tool_call_id).await?;
    let run = repository.get_agent_run(call.run_id).await?;
    readable_conversation(&repository, user, workspace_id, run.conversation_id).await?;
    if matches!(decision, ApprovalDecision::Approve)
        && !attricat_agent_runtime::agent_runner::approval_authorized(
            &repository,
            user,
            workspace_id,
            &call.tool_name,
            &call.arguments,
        )
        .await?
    {
        return Err(ApiError::forbidden());
    }
    let _ = configured(state)?;
    let call = repository
        .decide_tool_call(tool_call_id, user, decision)
        .await?;
    Ok(Json(ToolCallDecision {
        tool_call_id: call.id,
        state: call.state,
        run_id: call.run_id,
    }))
}

#[derive(Serialize)]
struct RunEventData<'a> {
    id: Uuid,
    run_id: Uuid,
    sequence: i64,
    #[serde(rename = "type")]
    event_type: &'a str,
    payload: &'a Value,
    created_at: chrono::DateTime<chrono::Utc>,
}

fn stream_failed() -> Event {
    super::streams::stream_failed("agent run event stream failed")
}

const STREAM_POLL_MIN: std::time::Duration = std::time::Duration::from_millis(250);
const STREAM_POLL_MAX: std::time::Duration = std::time::Duration::from_secs(2);

async fn authorize_event_stream(
    repository: &crate::repository::AttricatRepository,
    principal: AuthenticatedPrincipal,
    session: Option<&AuthenticatedSession>,
    workspace: Uuid,
    conversation: Uuid,
) -> Result<(), ApiError> {
    super::streams::require_live_session(repository, principal.0, session, workspace).await?;
    // Unlike request middleware, a response body can outlive its credential
    // and grants. principal_may also checks live PAT revocation and expiry.
    principal
        .require_workspace_permission(repository, workspace, Permission::AgentsRun)
        .await?;
    readable_conversation(repository, principal.0, workspace, conversation).await?;
    Ok(())
}

/// Streams durable events in sequence order. Event ids are database UUIDs, so a
/// reconnecting client can use Last-Event-ID without relying on process memory.
pub(super) async fn stream_events(
    State(state): State<AppState>,
    principal @ AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    session: Option<Extension<AuthenticatedSession>>,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
    headers: HeaderMap,
) -> Result<EventStream<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let run = repository.get_agent_run(run_id).await?;
    let session = session.map(|Extension(session)| session);
    authorize_event_stream(
        &repository,
        principal,
        session.as_ref(),
        workspace,
        run.conversation_id,
    )
    .await?;
    let after = match headers
        .get(LAST_EVENT_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
    {
        Some(value) => {
            repository
                .agent_event_sequence(
                    run_id,
                    value.parse().map_err(|_| {
                        ApiError::invalid_input("Last-Event-ID must be an event UUID".into())
                    })?,
                )
                .await?
        }
        None => -1,
    };
    let permit = state
        .stream_control
        .acquire(workspace, user)
        .ok_or_else(|| ApiError::service_unavailable("too many active event streams"))?;
    let events = stream! {
        let mut sequence = after;
        let mut draining = false;
        // An idle run is polled progressively less often; new events reset it.
        let mut idle_delay = STREAM_POLL_MIN;
        loop {
            let batch = repository.agent_run_events_after(run_id, sequence).await;
            // Authorize after fetching, before exposing any new batch. An
            // idle stream must also close when access is withdrawn rather
            // than retaining its admission permit until the lifetime limit.
            if let Err(error) = authorize_event_stream(&repository, principal, session.as_ref(), workspace, run.conversation_id).await {
                tracing::debug!(?error, %run_id, "agent run event stream authorization ended");
                yield Ok(stream_failed());
                break;
            }
            match batch {
                Ok(events) if events.is_empty() => {
                    if draining { break; }
                    match repository.get_agent_run(run_id).await {
                        Ok(run) if run.status.is_terminal() => {
                            // Completion and its terminal event commit atomically.
                            // Re-read after observing completion to close the race
                            // between the preceding event read and status read.
                            draining = true;
                            continue;
                        }
                        Ok(_) => {
                            tokio::time::sleep(idle_delay).await;
                            idle_delay = (idle_delay * 2).min(STREAM_POLL_MAX);
                        }
                        Err(error) => {
                            tracing::error!(%error, %run_id, "agent run event stream failed");
                            yield Ok(stream_failed());
                            break;
                        }
                    }
                }
                Ok(events) => for event in events {
                    idle_delay = STREAM_POLL_MIN;
                    sequence = event.sequence;
                    let frame = Event::default()
                        .id(event.id.to_string())
                        .event(&event.event_type)
                        .json_data(RunEventData {
                            id: event.id,
                            run_id: event.run_id,
                            sequence: event.sequence,
                            event_type: &event.event_type,
                            payload: &event.payload,
                            created_at: event.created_at,
                        });
                    match frame {
                        Ok(frame) => {
                            yield Ok(frame);
                            if event.event_type == "terminal" { return; }
                        },
                        Err(error) => {
                            tracing::error!(%error, %run_id, "agent run event could not be encoded");
                            yield Ok(stream_failed());
                            return;
                        }
                    }
                },
                Err(error) => {
                    tracing::error!(%error, %run_id, "agent run event stream failed");
                    yield Ok(stream_failed());
                    break;
                }
            }
        }
    };
    let bounded = state.stream_control.bound(permit, events);
    Ok(EventStream(
        Sse::new(bounded).keep_alive(KeepAlive::default()),
    ))
}

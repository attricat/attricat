use attricat_domain::states::{AgentProviderApi, AgentRunStatus, AgentToolCallState};
use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::{AttricatRepository, ErrorCode, RepositoryError, stored_code};

/// The `conversations` columns a [`Conversation`] row is read from.
const CONVERSATION_COLUMNS: &str = "id, workspace_id, created_by_user_id, title, title_source, record_id, context_id, language, created_at, updated_at, archived_at, auto_approve_user_id, auto_approve_enabled_at";

/// The `agent_runs` columns an [`AgentRun`] row is read from.
const AGENT_RUN_COLUMNS: &str = "id, conversation_id, origin, status, provider_api, provider_base_url, model, started_at, finished_at, error_code, error_message, created_at";

/// The `agent_tool_calls` columns an [`AgentToolCall`] row is read from, with
/// the table aliased `call`.
const TOOL_CALL_COLUMNS: &str = "call.id, call.run_id, call.sequence, call.provider_call_id, call.tool_name, call.arguments, call.change_summary, call.result, call.error, call.state, call.decided_by_user_id, call.decided_at, call.created_at, call.completed_at, call.auto_approved";

/// The error code of a run whose worker stopped while it was running.
const INTERRUPTED_RUN_CODE: &str = "interrupted";
/// The error code of a queued run that did not start because the operator
/// turned agents off for the workspace.
const AGENTS_DISABLED_RUN_CODE: &str = ErrorCode::AgentsDisabled.as_str();

/// The next number in a run's event sequence. The caller holds the run's row
/// lock, so events are numbered in turn.
async fn next_agent_run_event_sequence(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<i64, RepositoryError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(MAX(sequence) + 1, 0) FROM agent_run_events WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Fails a running run whose worker stopped mid-execution, and records its
/// status and terminal events. The caller holds the run's row lock and
/// notifies the initiator.
async fn fail_interrupted_agent_run(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    run_id: Uuid,
    error_message: &str,
) -> Result<(), RepositoryError> {
    fail_agent_run(
        tx,
        workspace_id,
        run_id,
        AgentRunStatus::Running,
        INTERRUPTED_RUN_CODE,
        error_message,
    )
    .await
}

/// Fails a run that is still in `from`, and records its status and terminal
/// events. The caller holds the run's row lock and notifies the initiator.
async fn fail_agent_run(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    run_id: Uuid,
    from: AgentRunStatus,
    code: &str,
    error_message: &str,
) -> Result<(), RepositoryError> {
    let sequence = next_agent_run_event_sequence(tx, run_id).await?;
    sqlx::query("UPDATE agent_runs SET status='failed',finished_at=now(),error_code=$3,error_message=$4 WHERE id=$1 AND workspace_id=$2 AND status=$5")
        .bind(run_id).bind(workspace_id).bind(code).bind(error_message).bind(from.as_str()).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO agent_run_events (id,run_id,sequence,event_type,payload) VALUES ($1,$2,$3,'status',$5),($4,$2,$3+1,'terminal',$6)")
        .bind(Uuid::new_v4()).bind(run_id).bind(sequence).bind(Uuid::new_v4())
        .bind(serde_json::json!({"status": AgentRunStatus::Failed}))
        .bind(serde_json::json!({"status": AgentRunStatus::Failed, "code": code}))
        .execute(&mut **tx).await?;
    Ok(())
}

#[derive(Clone, Debug, serde::Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct Conversation {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub created_by_user_id: Option<Uuid>,
    pub title: String,
    pub title_source: String,
    pub record_id: Option<Uuid>,
    pub context_id: Option<Uuid>,
    /// The BCP 47 interface language of the latest user message.
    pub language: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub archived_at: Option<DateTime<Utc>>,
    /// Who had this record conversation apply its record's edits and comments
    /// without asking, for the runs they start, and since when.
    pub auto_approve_user_id: Option<Uuid>,
    pub auto_approve_enabled_at: Option<DateTime<Utc>>,
}

/// Which conversations a listing includes, by the record they are about.
#[derive(Clone, Copy, Debug)]
pub enum ConversationScope {
    /// Every conversation, whether or not it is about a record.
    All,
    /// Only conversations that are not about a record.
    Unattached,
    /// Only conversations about this record, optionally in one context.
    Record {
        record_id: Uuid,
        context_id: Option<Uuid>,
    },
}

#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct ConversationMessage {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub run_id: Option<Uuid>,
    pub sequence: i64,
    pub role: String,
    pub content: Value,
    pub created_at: DateTime<Utc>,
    pub attachments: Vec<ConversationMessageAttachment>,
    /// Opaque output items the provider needs sent back with this message's
    /// tool calls, such as encrypted reasoning. Never serialized, so the API
    /// and everything else that shows messages leave them out.
    #[serde(skip)]
    pub provider_items: Vec<Value>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
struct ConversationMessageRow {
    id: Uuid,
    conversation_id: Uuid,
    run_id: Option<Uuid>,
    sequence: i64,
    role: String,
    content: Value,
    created_at: DateTime<Utc>,
    provider_items: Option<sqlx::types::Json<Vec<Value>>>,
}

impl From<ConversationMessageRow> for ConversationMessage {
    fn from(row: ConversationMessageRow) -> Self {
        Self {
            id: row.id,
            conversation_id: row.conversation_id,
            run_id: row.run_id,
            sequence: row.sequence,
            role: row.role,
            content: row.content,
            created_at: row.created_at,
            attachments: Vec::new(),
            provider_items: row.provider_items.map(|items| items.0).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct ConversationMessageAttachment {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub status: String,
}

#[derive(sqlx::FromRow)]
struct ConversationMessageAttachmentRow {
    message_id: Uuid,
    id: Uuid,
    filename: String,
    mime_type: String,
    byte_size: i64,
    status: String,
}

impl From<ConversationMessageAttachmentRow> for ConversationMessageAttachment {
    fn from(row: ConversationMessageAttachmentRow) -> Self {
        Self {
            id: row.id,
            filename: row.filename,
            mime_type: row.mime_type,
            byte_size: row.byte_size,
            status: row.status,
        }
    }
}

/// The provider a run is started against, recorded on the run.
#[derive(Clone, Copy, Debug)]
pub struct ProviderSnapshot<'a> {
    pub api: AgentProviderApi,
    pub base_url: &'a str,
    pub model: &'a str,
}

impl<'a> ProviderSnapshot<'a> {
    /// A provider spoken to with Chat Completions, as most OpenAI-compatible
    /// providers are.
    pub fn chat_completions(base_url: &'a str, model: &'a str) -> Self {
        Self {
            api: AgentProviderApi::ChatCompletions,
            base_url,
            model,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct AgentRun {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub origin: String,
    #[sqlx(try_from = "String")]
    pub status: AgentRunStatus,
    #[sqlx(try_from = "String")]
    pub provider_api: AgentProviderApi,
    pub provider_base_url: String,
    pub model: String,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, serde::Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct AgentToolCall {
    pub id: Uuid,
    pub run_id: Uuid,
    pub sequence: i64,
    pub provider_call_id: Option<String>,
    pub tool_name: String,
    pub arguments: Value,
    pub change_summary: Option<String>,
    pub result: Option<Value>,
    pub error: Option<Value>,
    #[sqlx(try_from = "String")]
    pub state: AgentToolCallState,
    pub decided_by_user_id: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    /// Approved by the conversation's auto-approval rather than a decision.
    pub auto_approved: bool,
}

#[derive(Clone, Debug, serde::Serialize, sqlx::FromRow)]
pub struct AgentRunEvent {
    pub id: Uuid,
    pub run_id: Uuid,
    pub sequence: i64,
    pub event_type: String,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApprovalDecision {
    Approve,
    Reject,
}

impl AttricatRepository {
    pub async fn create_conversation(
        &self,
        created_by_user_id: Option<Uuid>,
        title: &str,
    ) -> Result<Conversation, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as(AssertSqlSafe(format!("INSERT INTO conversations (id, workspace_id, created_by_user_id, title, title_source) VALUES ($1, $2, $3, $4, 'pending') RETURNING {CONVERSATION_COLUMNS}")))
            .bind(Uuid::new_v4()).bind(workspace_id).bind(created_by_user_id).bind(title)
            .fetch_one(&self.pool).await?)
    }

    pub async fn create_record_conversation(
        &self,
        actor: Uuid,
        title: &str,
        record_id: Uuid,
        context_id: Option<Uuid>,
    ) -> Result<Conversation, RepositoryError> {
        let workspace = self.workspace_id.0;
        Ok(sqlx::query_as(AssertSqlSafe(format!("INSERT INTO conversations (id, workspace_id, created_by_user_id, title, record_id, context_id, title_source) VALUES ($1, $2, $3, $4, $5, $6, 'pending') RETURNING {CONVERSATION_COLUMNS}")))
            .bind(Uuid::new_v4()).bind(workspace).bind(actor).bind(title).bind(record_id).bind(context_id)
            .fetch_one(&self.pool).await?)
    }

    pub async fn verify_conversation_uploads(
        &self,
        conversation_id: Uuid,
        actor: Uuid,
        ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        if ids.is_empty() {
            return Ok(());
        }
        let authorized: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE workspace_id = $1 AND id = ANY($2) AND conversation_upload_conversation_id = $3 AND conversation_upload_user_id = $4 AND deleted_at IS NULL AND (attachment_expires_at > now() OR EXISTS (SELECT 1 FROM conversation_message_attachments a JOIN conversation_messages m ON m.id = a.message_id WHERE a.file_id = files.id AND a.workspace_id = files.workspace_id AND m.conversation_id = $3))")
            .bind(self.workspace_id.0)
            .bind(ids).bind(conversation_id).bind(actor).fetch_one(&self.pool).await?;
        if authorized as usize != ids.len() {
            return Err(RepositoryError::NotFound("file"));
        }
        let mut connection = self.pool.acquire().await?;
        super::files::ensure_files_scanned(&mut connection, self.workspace_id.0, ids).await
    }

    /// Whether `actor` uploaded the file to one of their conversations and
    /// attached it to a message there.
    pub async fn is_own_conversation_attachment(
        &self,
        file_id: Uuid,
        actor: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM files f WHERE f.id = $1 AND f.workspace_id = $2 AND f.deleted_at IS NULL AND f.conversation_upload_user_id = $3 AND EXISTS (SELECT 1 FROM conversation_message_attachments a JOIN conversation_messages m ON m.id = a.message_id WHERE a.file_id = f.id AND a.workspace_id = f.workspace_id AND m.conversation_id = f.conversation_upload_conversation_id))")
            .bind(file_id)
            .bind(self.workspace_id.0)
            .bind(actor)
            .fetch_one(&self.pool)
            .await?)
    }

    pub async fn conversation_messages(
        &self,
        conversation_id: Uuid,
    ) -> Result<Vec<ConversationMessage>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let rows: Vec<ConversationMessageRow> = sqlx::query_as("SELECT m.id, m.conversation_id, m.run_id, m.sequence, m.role, m.content, m.created_at, m.provider_items FROM conversation_messages m JOIN conversations c ON c.id = m.conversation_id WHERE m.conversation_id = $1 AND c.workspace_id = $2 ORDER BY m.sequence")
            .bind(conversation_id).bind(workspace_id).fetch_all(&self.pool).await?;
        let mut messages: Vec<ConversationMessage> = rows.into_iter().map(Into::into).collect();
        let message_ids: Vec<Uuid> = messages.iter().map(|message| message.id).collect();
        let attachments: Vec<ConversationMessageAttachmentRow> = sqlx::query_as("SELECT a.message_id, f.id, f.display_filename AS filename, f.mime_type, f.byte_size, f.status FROM conversation_message_attachments a JOIN files f ON f.id = a.file_id AND f.workspace_id = a.workspace_id WHERE a.workspace_id = $1 AND a.message_id = ANY($2) AND f.deleted_at IS NULL ORDER BY a.message_id, a.position")
            .bind(workspace_id).bind(&message_ids).fetch_all(&self.pool).await?;
        let mut by_message: HashMap<Uuid, Vec<ConversationMessageAttachment>> = HashMap::new();
        for attachment in attachments {
            by_message
                .entry(attachment.message_id)
                .or_default()
                .push(attachment.into());
        }
        for message in &mut messages {
            message.attachments = by_message.remove(&message.id).unwrap_or_default();
        }
        Ok(messages)
    }

    /// Appends under a conversation row lock so each thread's durable sequence
    /// remains gap-free even when provider and user writes race.
    pub async fn append_conversation_message(
        &self,
        conversation_id: Uuid,
        run_id: Option<Uuid>,
        role: &str,
        content: Value,
    ) -> Result<ConversationMessage, RepositoryError> {
        self.append_conversation_message_with_attachments(
            conversation_id,
            run_id,
            role,
            content,
            &[],
        )
        .await
    }

    /// Appends an assistant's tool calls with the opaque output items the
    /// provider needs sent back with them.
    pub async fn append_assistant_tool_calls(
        &self,
        conversation_id: Uuid,
        run_id: Uuid,
        content: Value,
        provider_items: &[Value],
    ) -> Result<ConversationMessage, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let message = self
            .append_conversation_message_in_tx(
                &mut tx,
                conversation_id,
                Some(run_id),
                "assistant",
                content,
                &[],
                provider_items,
            )
            .await?;
        tx.commit().await?;
        Ok(message)
    }

    pub async fn append_conversation_message_with_attachments(
        &self,
        conversation_id: Uuid,
        run_id: Option<Uuid>,
        role: &str,
        content: Value,
        attachment_ids: &[Uuid],
    ) -> Result<ConversationMessage, RepositoryError> {
        if !matches!(role, "system" | "user" | "assistant" | "tool") {
            return Err(RepositoryError::InvalidAgentState("invalid message role"));
        }
        let mut tx = self.pool.begin().await?;
        let message = self
            .append_conversation_message_in_tx(
                &mut tx,
                conversation_id,
                run_id,
                role,
                content,
                attachment_ids,
                &[],
            )
            .await?;
        tx.commit().await?;
        Ok(message)
    }

    #[allow(clippy::too_many_arguments)]
    async fn append_conversation_message_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        conversation_id: Uuid,
        run_id: Option<Uuid>,
        role: &str,
        content: Value,
        attachment_ids: &[Uuid],
        provider_items: &[Value],
    ) -> Result<ConversationMessage, RepositoryError> {
        self.ensure_task_fence(tx).await?;
        let found = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM conversations WHERE id = $1 AND workspace_id = $2 FOR UPDATE",
        )
        .bind(conversation_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **tx)
        .await?;
        if found.is_none() {
            return Err(RepositoryError::NotFound("conversation"));
        }
        let sequence: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sequence) + 1, 0) FROM conversation_messages WHERE conversation_id = $1")
            .bind(conversation_id).fetch_one(&mut **tx).await?;
        let row: ConversationMessageRow = sqlx::query_as("INSERT INTO conversation_messages (id, conversation_id, run_id, sequence, role, content, provider_items) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id, conversation_id, run_id, sequence, role, content, created_at, provider_items")
            .bind(Uuid::new_v4()).bind(conversation_id).bind(run_id).bind(sequence).bind(role).bind(content)
            .bind((!provider_items.is_empty()).then_some(sqlx::types::Json(provider_items)))
            .fetch_one(&mut **tx).await?;
        let message: ConversationMessage = row.into();
        if !attachment_ids.is_empty() {
            let workspace_id = self.workspace_id.0;
            let files: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM files WHERE workspace_id = $1 AND deleted_at IS NULL AND id = ANY($2) FOR UPDATE")
                .bind(workspace_id).bind(attachment_ids).fetch_all(&mut **tx).await?;
            if files.len() != attachment_ids.len() {
                return Err(RepositoryError::NotFound("file"));
            }
            for (position, file_id) in attachment_ids.iter().enumerate() {
                sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, $5)")
                    .bind(Uuid::new_v4()).bind(workspace_id).bind(message.id).bind(file_id).bind(position as i32)
                    .execute(&mut **tx).await?;
            }
            sqlx::query("UPDATE files SET attachment_expires_at = NULL, updated_at = now() WHERE workspace_id = $1 AND id = ANY($2)")
                .bind(workspace_id)
                .bind(attachment_ids)
                .execute(&mut **tx)
                .await?;
        }
        sqlx::query(
            "UPDATE conversations SET updated_at = now() WHERE id = $1 AND workspace_id = $2",
        )
        .bind(conversation_id)
        .bind(self.workspace_id.0)
        .execute(&mut **tx)
        .await?;
        Ok(message)
    }

    /// Records the interface language the agent replies in.
    pub async fn set_conversation_language(
        &self,
        conversation_id: Uuid,
        language: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE conversations SET language = $3 WHERE id = $1 AND workspace_id = $2")
            .bind(conversation_id)
            .bind(self.workspace_id.0)
            .bind(language)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Atomically records the user's message and queues its run. A failed
    /// enqueue must not leave text that a later unrelated run will replay.
    pub async fn submit_agent_message(
        &self,
        conversation_id: Uuid,
        actor: Uuid,
        content: Value,
        attachment_ids: &[Uuid],
        provider: ProviderSnapshot<'_>,
    ) -> Result<AgentRun, RepositoryError> {
        self.submit_agent_message_with_record_form(
            conversation_id,
            actor,
            content,
            attachment_ids,
            provider,
            None,
        )
        .await
    }

    /// Like [`Self::submit_agent_message`], with the unsaved values of the
    /// record form beside the conversation, which the run may propose
    /// changes to.
    #[allow(clippy::too_many_arguments)]
    pub async fn submit_agent_message_with_record_form(
        &self,
        conversation_id: Uuid,
        actor: Uuid,
        content: Value,
        attachment_ids: &[Uuid],
        provider: ProviderSnapshot<'_>,
        record_form_draft: Option<&Value>,
    ) -> Result<AgentRun, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        if !attachment_ids.is_empty() {
            let workspace_id = self.workspace_id.0;
            // Only files uploaded by this user for this conversation may enter
            // a provider-visible run. Lock them through the attachment insert
            // so retention and concurrent submissions cannot change ownership.
            let authorized: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM files WHERE workspace_id = $1 AND id = ANY($2) AND conversation_upload_conversation_id = $3 AND conversation_upload_user_id = $4 AND deleted_at IS NULL AND (attachment_expires_at > now() OR EXISTS (SELECT 1 FROM conversation_message_attachments a JOIN conversation_messages m ON m.id = a.message_id WHERE a.file_id = files.id AND a.workspace_id = files.workspace_id AND m.conversation_id = $3)) FOR UPDATE",
            )
            .bind(workspace_id)
            .bind(attachment_ids)
            .bind(conversation_id)
            .bind(actor)
            .fetch_all(&mut *tx)
            .await?;
            if authorized.len() != attachment_ids.len() {
                return Err(RepositoryError::NotFound("file"));
            }
            super::files::ensure_files_scanned(&mut tx, workspace_id, attachment_ids).await?;
        }
        self.append_conversation_message_in_tx(
            &mut tx,
            conversation_id,
            None,
            "user",
            content,
            attachment_ids,
            &[],
        )
        .await?;
        let run = self
            .create_agent_run_in_tx(&mut tx, conversation_id, actor, provider, record_form_draft)
            .await?;
        tx.commit().await?;
        Ok(run)
    }

    /// Creates a run tied to the authenticated human that initiated it. The
    /// runner must re-authorize this principal before executing a mutation.
    pub async fn create_agent_run_for_user(
        &self,
        conversation_id: Uuid,
        actor: Uuid,
        provider: ProviderSnapshot<'_>,
    ) -> Result<AgentRun, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let run = self
            .create_agent_run_in_tx(&mut tx, conversation_id, actor, provider, None)
            .await?;
        tx.commit().await?;
        Ok(run)
    }

    async fn create_agent_run_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        conversation_id: Uuid,
        actor: Uuid,
        provider: ProviderSnapshot<'_>,
        record_form_draft: Option<&Value>,
    ) -> Result<AgentRun, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        // Runs already accepted finish; only new ones wait for the budget.
        self.check_agent_token_budget_on(tx).await?;
        let token_id = self
            .authorization_actor
            .filter(|principal| principal.user_id == actor)
            .and_then(|principal| principal.token_id);
        let run: AgentRun = sqlx::query_as(AssertSqlSafe(format!("INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_api, provider_base_url, model, initiated_by_user_id, initiated_by_token_id, authority_recorded, record_form_draft) SELECT $1, $2, $3, 'interactive', 'queued', $9, $4, $5, $6, $7, true, $8 WHERE EXISTS (SELECT 1 FROM conversations WHERE id = $3 AND workspace_id = $2) RETURNING {AGENT_RUN_COLUMNS}")))
            .bind(Uuid::new_v4()).bind(workspace_id).bind(conversation_id).bind(provider.base_url).bind(provider.model).bind(actor).bind(token_id).bind(record_form_draft).bind(provider.api.as_str())
            .fetch_optional(&mut **tx).await?.ok_or(RepositoryError::NotFound("conversation"))?;
        self.record_agent_run_usage_on(tx, run.id, conversation_id, actor, provider.model)
            .await?;
        self.enqueue_agent_run_task(tx, run.id, 0).await?;
        Ok(run)
    }

    /// Atomically advances a run through the foundation lifecycle. Terminal
    /// states are immutable and always receive a finish timestamp.
    pub async fn transition_agent_run(
        &self,
        run_id: Uuid,
        next_status: AgentRunStatus,
        error_code: Option<&str>,
        error_message: Option<&str>,
    ) -> Result<AgentRun, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        let current: AgentRun = sqlx::query_as(AssertSqlSafe(format!("SELECT {AGENT_RUN_COLUMNS} FROM agent_runs WHERE id = $1 AND workspace_id = $2 FOR UPDATE")))
            .bind(run_id).bind(self.workspace_id.0).fetch_optional(&mut *tx).await?.ok_or(RepositoryError::NotFound("agent run"))?;
        let valid = matches!(
            (current.status, next_status),
            (
                AgentRunStatus::Queued,
                AgentRunStatus::Running | AgentRunStatus::Cancelled
            ) | (
                AgentRunStatus::Running,
                AgentRunStatus::AwaitingApproval
                    | AgentRunStatus::Completed
                    | AgentRunStatus::Failed
                    | AgentRunStatus::Cancelled
            ) | (
                AgentRunStatus::AwaitingApproval,
                AgentRunStatus::Queued | AgentRunStatus::Cancelled
            )
        );
        if !valid {
            return Err(RepositoryError::InvalidAgentState("invalid run transition"));
        }
        // A streamed approval notification can be answered before the runner
        // finishes delivering its tool-call wave. Queue that decision now,
        // under the run lock, rather than leaving it parked indefinitely.
        let resume_ready = next_status == AgentRunStatus::AwaitingApproval
            && Self::agent_decisions_ready(&mut tx, run_id).await?;
        let next_status = if resume_ready {
            AgentRunStatus::Queued
        } else {
            next_status
        };
        if resume_ready {
            self.enqueue_agent_resume(&mut tx, run_id).await?;
        }
        let terminal = next_status.is_terminal();
        let run = sqlx::query_as(AssertSqlSafe(format!("UPDATE agent_runs SET status = $2, started_at = CASE WHEN $2 = 'running' THEN COALESCE(started_at, now()) ELSE started_at END, finished_at = CASE WHEN $3 THEN now() ELSE NULL END, error_code = $4, error_message = $5 WHERE id = $1 AND workspace_id = $6 RETURNING {AGENT_RUN_COLUMNS}")))
            .bind(run_id).bind(next_status.as_str()).bind(terminal).bind(error_code).bind(error_message).bind(self.workspace_id.0).fetch_one(&mut *tx).await?;
        let sequence = next_agent_run_event_sequence(&mut tx, run_id).await?;
        sqlx::query("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, $3, 'status', $4)")
            .bind(Uuid::new_v4()).bind(run_id).bind(sequence).bind(serde_json::json!({"status": next_status})).execute(&mut *tx).await?;
        if terminal {
            sqlx::query("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, $3, 'terminal', $4)")
                .bind(Uuid::new_v4()).bind(run_id).bind(sequence + 1).bind(serde_json::json!({"status": next_status, "code": error_code})).execute(&mut *tx).await?;
        }
        self.notify_agent_run_on(&mut tx, run_id, next_status, error_code)
            .await?;
        tx.commit().await?;
        Ok(run)
    }

    /// Claims a queued run while holding the shared task token. A reclaimed
    /// running run is terminalized rather than resumed because its provider
    /// request may have produced unobserved effects.
    pub async fn claim_queued_agent_run(
        &self,
        run_id: Uuid,
    ) -> Result<Option<AgentRun>, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        let current: AgentRun = sqlx::query_as(AssertSqlSafe(format!("SELECT {AGENT_RUN_COLUMNS} FROM agent_runs WHERE id = $1 AND workspace_id = $2 FOR UPDATE")))
            .bind(run_id).bind(ws).fetch_optional(&mut *tx).await?.ok_or(RepositoryError::NotFound("agent run"))?;
        if current.status == AgentRunStatus::Running {
            fail_interrupted_agent_run(
                &mut tx,
                ws,
                run_id,
                "agent task lease expired during provider execution",
            )
            .await?;
            self.notify_agent_run_on(
                &mut tx,
                run_id,
                AgentRunStatus::Failed,
                Some(INTERRUPTED_RUN_CODE),
            )
            .await?;
            tx.commit().await?;
            return Ok(None);
        }
        if current.status != AgentRunStatus::Queued {
            tx.commit().await?;
            return Ok(None);
        }
        let agents_enabled: bool =
            sqlx::query_scalar("SELECT agents_enabled FROM workspaces WHERE id = $1")
                .bind(ws)
                .fetch_one(&mut *tx)
                .await?;
        if !agents_enabled {
            fail_agent_run(
                &mut tx,
                ws,
                run_id,
                AgentRunStatus::Queued,
                AGENTS_DISABLED_RUN_CODE,
                "agents are turned off for this workspace",
            )
            .await?;
            self.notify_agent_run_on(
                &mut tx,
                run_id,
                AgentRunStatus::Failed,
                Some(AGENTS_DISABLED_RUN_CODE),
            )
            .await?;
            tx.commit().await?;
            return Ok(None);
        }
        let run = sqlx::query_as(AssertSqlSafe(format!("UPDATE agent_runs SET status='running',started_at=COALESCE(started_at,now()) WHERE id=$1 AND workspace_id=$2 AND status='queued' RETURNING {AGENT_RUN_COLUMNS}")))
            .bind(run_id).bind(ws).fetch_one(&mut *tx).await?;
        let sequence = next_agent_run_event_sequence(&mut tx, run_id).await?;
        sqlx::query("INSERT INTO agent_run_events (id,run_id,sequence,event_type,payload) VALUES ($1,$2,$3,'status','{\"status\":\"running\"}'::jsonb)")
            .bind(Uuid::new_v4()).bind(run_id).bind(sequence).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(run))
    }

    pub async fn agent_run_initiator(&self, run_id: Uuid) -> Result<(Uuid, Uuid), RepositoryError> {
        sqlx::query_as("SELECT initiated_by_user_id, workspace_id FROM agent_runs WHERE id = $1 AND workspace_id = $2")
            .bind(run_id).bind(self.workspace_id.0)
            .fetch_optional(&self.pool).await?
            .and_then(|(actor, workspace): (Option<Uuid>, Uuid)| actor.map(|actor| (actor, workspace)))
            .ok_or(RepositoryError::InvalidAgentState("agent run has no initiating user"))
    }

    /// The unsaved record form values a run was started with, if any.
    pub async fn agent_run_record_form_draft(
        &self,
        run_id: Uuid,
    ) -> Result<Option<Value>, RepositoryError> {
        sqlx::query_scalar(
            "SELECT record_form_draft FROM agent_runs WHERE id = $1 AND workspace_id = $2",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("agent run"))
    }

    pub async fn agent_run_actor(
        &self,
        run_id: Uuid,
    ) -> Result<super::AuthorizationActor, RepositoryError> {
        let (user_id, token_id, authority_recorded): (Option<Uuid>, Option<Uuid>, bool) = sqlx::query_as(
            "SELECT initiated_by_user_id, initiated_by_token_id, authority_recorded FROM agent_runs WHERE id=$1 AND workspace_id=$2",
        ).bind(run_id).bind(self.workspace_id.0).fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("agent run"))?;
        // Legacy runs did not record whether they used a PAT. Treating their
        // NULL token as a browser session would keep the old escalation path
        // alive after an upgrade. They must be resubmitted with bound authority.
        if !authority_recorded {
            return Err(RepositoryError::InvalidAgentState(
                "agent run predates credential binding; submit a new request",
            ));
        }
        Ok(super::AuthorizationActor {
            user_id: user_id.ok_or(RepositoryError::InvalidAgentState(
                "agent run has no initiating user",
            ))?,
            token_id,
        })
    }

    pub async fn get_agent_run(&self, run_id: Uuid) -> Result<AgentRun, RepositoryError> {
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT {AGENT_RUN_COLUMNS} FROM agent_runs WHERE id = $1 AND workspace_id = $2"
        )))
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("agent run"))
    }

    pub async fn decided_agent_tool_calls(
        &self,
        run_id: Uuid,
    ) -> Result<Vec<AgentToolCall>, RepositoryError> {
        Ok(sqlx::query_as(AssertSqlSafe(format!("SELECT {TOOL_CALL_COLUMNS} FROM agent_tool_calls call JOIN agent_runs run ON run.id = call.run_id WHERE call.run_id = $1 AND run.workspace_id = $2 AND call.state IN ('approved', 'rejected') AND call.completed_at IS NULL ORDER BY call.sequence")))
            .bind(run_id).bind(self.workspace_id.0).fetch_all(&self.pool).await?)
    }

    /// Whether this run still has mutations awaiting a human decision.
    pub async fn has_pending_agent_tool_calls(
        &self,
        run_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM agent_tool_calls call JOIN agent_runs run ON run.id = call.run_id WHERE call.run_id = $1 AND run.workspace_id = $2 AND call.state = 'pending_approval')")
            .bind(run_id)
            .bind(self.workspace_id.0)
            .fetch_one(&self.pool)
            .await?)
    }

    pub async fn create_agent_tool_call(
        &self,
        run_id: Uuid,
        provider_call_id: Option<&str>,
        tool_name: &str,
        arguments: Value,
        change_summary: Option<&str>,
        state: AgentToolCallState,
    ) -> Result<AgentToolCall, RepositoryError> {
        self.insert_agent_tool_call(
            run_id,
            provider_call_id,
            tool_name,
            arguments,
            change_summary,
            state,
            None,
        )
        .await
    }

    /// Records a mutation the conversation's auto-approval approved on
    /// behalf of `approver`, the person who switched it on and started the
    /// run. It is executed like a call a person approved.
    pub async fn create_auto_approved_agent_tool_call(
        &self,
        run_id: Uuid,
        provider_call_id: Option<&str>,
        tool_name: &str,
        arguments: Value,
        change_summary: Option<&str>,
        approver: Uuid,
    ) -> Result<AgentToolCall, RepositoryError> {
        self.insert_agent_tool_call(
            run_id,
            provider_call_id,
            tool_name,
            arguments,
            change_summary,
            AgentToolCallState::Approved,
            Some(approver),
        )
        .await
    }

    /// Locks the run, so the calls and events added to it are numbered in turn.
    async fn lock_agent_run(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM agent_runs WHERE id = $1 AND workspace_id = $2 FOR UPDATE",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **tx)
        .await?
        .map(|_| ())
        .ok_or(RepositoryError::NotFound("agent run"))
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_agent_tool_call(
        &self,
        run_id: Uuid,
        provider_call_id: Option<&str>,
        tool_name: &str,
        arguments: Value,
        change_summary: Option<&str>,
        state: AgentToolCallState,
        auto_approver: Option<Uuid>,
    ) -> Result<AgentToolCall, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        self.lock_agent_run(&mut tx, run_id).await?;
        let sequence: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(sequence) + 1, 0) FROM agent_tool_calls WHERE run_id = $1",
        )
        .bind(run_id)
        .fetch_one(&mut *tx)
        .await?;
        // Every newly proposed or automatically executed call starts undecided.
        // Only `decide_tool_call`, or the conversation's auto-approval on
        // behalf of the person who switched it on, sets a decision.
        let call = sqlx::query_as(AssertSqlSafe(format!("INSERT INTO agent_tool_calls AS call (id, run_id, sequence, provider_call_id, tool_name, arguments, change_summary, state, decided_by_user_id, decided_at, auto_approved) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, CASE WHEN $9::uuid IS NULL THEN NULL ELSE now() END, $9::uuid IS NOT NULL) RETURNING {TOOL_CALL_COLUMNS}")))
            .bind(Uuid::new_v4()).bind(run_id).bind(sequence).bind(provider_call_id).bind(tool_name).bind(arguments).bind(change_summary).bind(state.as_str()).bind(auto_approver).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(call)
    }

    pub async fn complete_agent_tool_call(
        &self,
        tool_call_id: Uuid,
        result: Result<Value, Value>,
    ) -> Result<AgentToolCall, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        let call = self
            .complete_agent_tool_call_in_tx(&mut tx, tool_call_id, result)
            .await?;
        tx.commit().await?;
        Ok(call)
    }

    /// Records a tool call's outcome in the caller's fenced transaction. A
    /// rejected call keeps its state.
    async fn complete_agent_tool_call_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        tool_call_id: Uuid,
        result: Result<Value, Value>,
    ) -> Result<AgentToolCall, RepositoryError> {
        let (result, error, state) = match result {
            Ok(value) => (Some(value), None, AgentToolCallState::Completed),
            Err(value) => (None, Some(value), AgentToolCallState::Failed),
        };
        sqlx::query_as(AssertSqlSafe(format!("UPDATE agent_tool_calls call SET result = $3, error = $4, state = CASE WHEN call.state = 'rejected' THEN 'rejected' ELSE $5 END, completed_at = now() FROM agent_runs run WHERE call.id = $1 AND call.run_id = run.id AND run.workspace_id = $2 AND call.state IN ('approved', 'pending_approval', 'rejected') RETURNING {TOOL_CALL_COLUMNS}")))
            .bind(tool_call_id).bind(self.workspace_id.0).bind(result).bind(error).bind(state.as_str()).fetch_optional(&mut **tx).await?.ok_or(RepositoryError::InvalidAgentState("tool call cannot be completed"))
    }

    /// [`Self::complete_agent_tool_call`] and the tool result message, in one
    /// fenced transaction.
    #[allow(clippy::too_many_arguments)]
    pub async fn complete_agent_tool_call_with_message(
        &self,
        tool_call_id: Uuid,
        result: Result<Value, Value>,
        conversation_id: Uuid,
        run_id: Uuid,
        content: Value,
        attachment_ids: &[Uuid],
    ) -> Result<(AgentToolCall, ConversationMessage), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        let call = self
            .complete_agent_tool_call_in_tx(&mut tx, tool_call_id, result)
            .await?;
        let message = self
            .append_conversation_message_in_tx(
                &mut tx,
                conversation_id,
                Some(run_id),
                "tool",
                content,
                attachment_ids,
                &[],
            )
            .await?;
        tx.commit().await?;
        Ok((call, message))
    }

    pub async fn append_run_event(
        &self,
        run_id: Uuid,
        event_type: &str,
        payload: Value,
    ) -> Result<AgentRunEvent, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        self.lock_agent_run(&mut tx, run_id).await?;
        let sequence = next_agent_run_event_sequence(&mut tx, run_id).await?;
        let event = sqlx::query_as("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, $3, $4, $5) RETURNING id, run_id, sequence, event_type, payload, created_at")
            .bind(Uuid::new_v4()).bind(run_id).bind(sequence).bind(event_type).bind(payload).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(event)
    }

    /// Makes an approval decision exactly once. One resume is queued after
    /// every sibling call is decided, under the run lock. Queuing once per
    /// decision lets competing workers mistake a healthy run for a reclaimed
    /// execution and can lose decisions arriving during provider delivery.
    pub async fn decide_tool_call(
        &self,
        tool_call_id: Uuid,
        actor: Uuid,
        decision: ApprovalDecision,
    ) -> Result<AgentToolCall, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        // Match the producer's lock order: run first, then its tool call.
        // This also serializes decisions on different sibling calls.
        let run_status: AgentRunStatus = sqlx::query_scalar::<_, String>("SELECT run.status FROM agent_runs run JOIN agent_tool_calls call ON call.run_id=run.id WHERE call.id=$1 AND run.workspace_id=$2 FOR UPDATE OF run")
            .bind(tool_call_id).bind(self.workspace_id.0).fetch_optional(&mut *tx).await?
            .ok_or(RepositoryError::NotFound("agent tool call"))
            .and_then(stored_code)?;
        let call: AgentToolCall = sqlx::query_as(AssertSqlSafe(format!("SELECT {TOOL_CALL_COLUMNS} FROM agent_tool_calls call WHERE call.id = $1 AND EXISTS (SELECT 1 FROM agent_runs run WHERE run.id = call.run_id AND run.workspace_id = $2) FOR UPDATE")))
            .bind(tool_call_id).bind(self.workspace_id.0).fetch_optional(&mut *tx).await?.ok_or(RepositoryError::NotFound("agent tool call"))?;
        if call.state != AgentToolCallState::PendingApproval {
            return Err(RepositoryError::ApprovalAlreadyDecided);
        }
        if run_status.is_terminal() {
            return Err(RepositoryError::InvalidAgentState(
                "cannot decide a terminal run",
            ));
        }
        let state = match decision {
            ApprovalDecision::Approve => AgentToolCallState::Approved,
            ApprovalDecision::Reject => AgentToolCallState::Rejected,
        };
        let call: AgentToolCall = sqlx::query_as(AssertSqlSafe(format!("UPDATE agent_tool_calls call SET state = $2, decided_by_user_id = $3, decided_at = now() WHERE call.id = $1 RETURNING {TOOL_CALL_COLUMNS}")))
            .bind(tool_call_id).bind(state.as_str()).bind(actor).fetch_one(&mut *tx).await?;
        if run_status == AgentRunStatus::AwaitingApproval
            && Self::agent_decisions_ready(&mut tx, call.run_id).await?
        {
            sqlx::query("UPDATE agent_runs SET status='queued' WHERE id=$1 AND workspace_id=$2")
                .bind(call.run_id)
                .bind(self.workspace_id.0)
                .execute(&mut *tx)
                .await?;
            self.enqueue_agent_resume(&mut tx, call.run_id).await?;
        }
        let sequence = next_agent_run_event_sequence(&mut tx, call.run_id).await?;
        sqlx::query("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, $3, 'status', $4)")
            .bind(Uuid::new_v4()).bind(call.run_id).bind(sequence).bind(serde_json::json!({"tool_call_id": tool_call_id, "decision": state})).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(call)
    }

    async fn agent_decisions_ready(
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM agent_tool_calls WHERE run_id=$1 AND state IN ('approved','rejected') AND completed_at IS NULL) AND NOT EXISTS (SELECT 1 FROM agent_tool_calls WHERE run_id=$1 AND state='pending_approval' AND completed_at IS NULL)")
            .bind(run_id).fetch_one(&mut **tx).await?)
    }

    /// The caller holds the run row lock and is moving it from running or
    /// awaiting_approval to queued, never from an already-queued state.
    async fn enqueue_agent_resume(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let generation: i32 = sqlx::query_scalar("SELECT COALESCE(MAX(generation) + 1, 0) FROM tasks WHERE workspace_id = $1 AND kind = 'agent_run.v1' AND subject_id = $2")
            .bind(self.workspace_id.0).bind(run_id).fetch_one(&mut **tx).await?;
        self.enqueue_agent_run_task(tx, run_id, generation).await
    }

    /// Queues the task that executes a run, or resumes it with a later
    /// `generation`.
    async fn enqueue_agent_run_task(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        run_id: Uuid,
        generation: i32,
    ) -> Result<(), RepositoryError> {
        self.enqueue_task(
            tx,
            crate::task_queue::TaskInsert {
                workspace_id: self.workspace_id.0,
                kind: crate::task_queue::TaskKind::AgentRunV1,
                subject_id: run_id,
                generation,
                payload: serde_json::json!({"agent_run_id": run_id.to_string()}),
                correlation_id: None,
                causation_id: None,
            },
        )
        .await?;
        Ok(())
    }
}

impl AttricatRepository {
    pub async fn search_conversations(
        &self,
        query: &str,
        scope: ConversationScope,
        before: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<Conversation>, RepositoryError> {
        let (before_date, before_id) =
            before.map_or((None, None), |(date, id)| (Some(date), Some(id)));
        let (unattached_only, record_id, context_id) = match scope {
            ConversationScope::All => (false, None, None),
            ConversationScope::Unattached => (true, None, None),
            ConversationScope::Record {
                record_id,
                context_id,
            } => (false, Some(record_id), context_id),
        };
        Ok(sqlx::query_as(AssertSqlSafe(format!("SELECT {CONVERSATION_COLUMNS} FROM conversations c WHERE c.workspace_id = $1 AND c.archived_at IS NULL AND ($2 = '' OR position(lower($2) in lower(c.title)) > 0 OR EXISTS (SELECT 1 FROM conversation_messages m WHERE m.conversation_id = c.id AND m.role = 'user' AND position(lower($2) in lower(m.content #>> '{{}}')) > 0)) AND ($3::timestamptz IS NULL OR (c.updated_at, c.id) < ($3, $4)) AND (NOT $6 OR c.record_id IS NULL) AND ($7::uuid IS NULL OR c.record_id = $7) AND ($8::uuid IS NULL OR c.context_id = $8) ORDER BY c.updated_at DESC, c.id DESC LIMIT $5")))
            .bind(self.workspace_id.0)
            .bind(query).bind(before_date).bind(before_id).bind(limit)
            .bind(unattached_only).bind(record_id).bind(context_id)
            .fetch_all(&self.pool).await?)
    }

    pub async fn get_conversation(
        &self,
        conversation_id: Uuid,
    ) -> Result<Conversation, RepositoryError> {
        sqlx::query_as(AssertSqlSafe(format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL")))
            .bind(conversation_id).bind(self.workspace_id.0).fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("conversation"))
    }

    /// Switches a record conversation's auto-approval on for `user`, or off
    /// with `None`, and audits the change. Switching it on again moves it to
    /// the new user.
    pub async fn set_conversation_auto_approval(
        &self,
        conversation_id: Uuid,
        user: Option<Uuid>,
    ) -> Result<Conversation, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let conversation: Conversation = sqlx::query_as(AssertSqlSafe(format!("UPDATE conversations SET auto_approve_user_id = $3, auto_approve_enabled_at = CASE WHEN $3::uuid IS NULL THEN NULL ELSE now() END, updated_at = now() WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL AND record_id IS NOT NULL RETURNING {CONVERSATION_COLUMNS}")))
            .bind(conversation_id).bind(self.workspace_id.0).bind(user).fetch_optional(&mut *tx).await?
            .ok_or(RepositoryError::NotFound("conversation"))?;
        self.write_audit_event_with_metadata(
            &mut tx,
            Some((
                "auto_approval",
                serde_json::json!({"enabled": user.is_some(), "record_id": conversation.record_id}),
            )),
        )
        .await?;
        tx.commit().await?;
        Ok(conversation)
    }

    pub async fn update_conversation_title(
        &self,
        conversation_id: Uuid,
        title: &str,
    ) -> Result<Conversation, RepositoryError> {
        sqlx::query_as(AssertSqlSafe(format!("UPDATE conversations SET title = $3, title_source = 'manual', updated_at = now() WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL RETURNING {CONVERSATION_COLUMNS}")))
            .bind(conversation_id).bind(self.workspace_id.0).bind(title).fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("conversation"))
    }

    /// Only rename conversations that have never been named by a person or
    /// by another completed generation. Concurrent runs cannot overwrite one another.
    pub async fn set_generated_conversation_title(
        &self,
        conversation_id: Uuid,
        title: &str,
    ) -> Result<bool, RepositoryError> {
        let result = sqlx::query("UPDATE conversations SET title = $3, title_source = 'generated', updated_at = now() WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL AND title_source = 'pending'")
            .bind(conversation_id)
            .bind(self.workspace_id.0)
            .bind(title)
            .execute(&self.pool).await?;
        Ok(result.rows_affected() == 1)
    }

    /// Conversations are retained for run/message audit history, but hidden
    /// from ordinary list/read calls after deletion.
    pub async fn archive_conversation(&self, conversation_id: Uuid) -> Result<(), RepositoryError> {
        let result = sqlx::query("UPDATE conversations SET archived_at = now(), updated_at = now() WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL")
            .bind(conversation_id).bind(self.workspace_id.0).execute(&self.pool).await?;
        if result.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("conversation"));
        }
        Ok(())
    }

    pub async fn agent_runs_for_conversation(
        &self,
        conversation_id: Uuid,
    ) -> Result<Vec<AgentRun>, RepositoryError> {
        Ok(sqlx::query_as("SELECT r.id, r.conversation_id, r.origin, r.status, r.provider_api, r.provider_base_url, r.model, r.started_at, r.finished_at, r.error_code, r.error_message, r.created_at FROM agent_runs r JOIN conversations c ON c.id = r.conversation_id WHERE r.conversation_id = $1 AND c.workspace_id = $2 ORDER BY r.created_at DESC")
            .bind(conversation_id).bind(self.workspace_id.0).fetch_all(&self.pool).await?)
    }

    pub async fn get_agent_tool_call(&self, id: Uuid) -> Result<AgentToolCall, RepositoryError> {
        sqlx::query_as(AssertSqlSafe(format!("SELECT {TOOL_CALL_COLUMNS} FROM agent_tool_calls call JOIN agent_runs run ON run.id = call.run_id WHERE call.id = $1 AND run.workspace_id = $2")))
            .bind(id).bind(self.workspace_id.0)
            .fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("agent tool call"))
    }

    pub async fn pending_agent_tool_calls(
        &self,
        conversation_id: Option<Uuid>,
    ) -> Result<Vec<AgentToolCall>, RepositoryError> {
        Ok(sqlx::query_as(AssertSqlSafe(format!("SELECT {TOOL_CALL_COLUMNS} FROM agent_tool_calls call JOIN agent_runs run ON run.id = call.run_id WHERE run.workspace_id = $1 AND run.status IN ('running','awaiting_approval','queued') AND call.state = 'pending_approval' AND ($2::uuid IS NULL OR run.conversation_id = $2) ORDER BY call.created_at")))
            .bind(self.workspace_id.0).bind(conversation_id).fetch_all(&self.pool).await?)
    }

    /// Maps each run to the record of its live (unarchived) conversation.
    /// Runs whose conversation is missing or archived are absent.
    pub async fn run_conversation_records(
        &self,
        run_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Option<Uuid>>, RepositoryError> {
        let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as("SELECT run.id, conversation.record_id FROM agent_runs run JOIN conversations conversation ON conversation.id = run.conversation_id AND conversation.workspace_id = run.workspace_id WHERE run.id = ANY($1) AND run.workspace_id = $2 AND conversation.archived_at IS NULL")
            .bind(run_ids).bind(self.workspace_id.0).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().collect())
    }

    /// One bounded replay page; callers continue from the last sequence.
    pub async fn agent_run_events_after(
        &self,
        run_id: Uuid,
        after: i64,
    ) -> Result<Vec<AgentRunEvent>, RepositoryError> {
        Ok(sqlx::query_as("SELECT event.id, event.run_id, event.sequence, event.event_type, event.payload, event.created_at FROM agent_run_events event JOIN agent_runs run ON run.id = event.run_id WHERE event.run_id = $1 AND run.workspace_id = $2 AND event.sequence > $3 ORDER BY event.sequence LIMIT 128")
            .bind(run_id).bind(self.workspace_id.0).bind(after).fetch_all(&self.pool).await?)
    }
}

impl AttricatRepository {
    pub async fn agent_event_sequence(
        &self,
        run_id: Uuid,
        event_id: Uuid,
    ) -> Result<i64, RepositoryError> {
        sqlx::query_scalar("SELECT event.sequence FROM agent_run_events event JOIN agent_runs run ON run.id = event.run_id WHERE event.id = $1 AND event.run_id = $2 AND run.workspace_id = $3")
            .bind(event_id).bind(run_id).bind(self.workspace_id.0).fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("agent run event"))
    }
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Startup recovery only acquires runs whose latest shared task lease has
    /// expired. The replacement recovery lease fences the lifecycle update and
    /// acknowledgement, so another API replica's healthy handler is untouched.
    pub async fn recover_interrupted_agent_runs(&self) -> Result<(), RepositoryError> {
        loop {
            let mut tx = self.pool.begin().await?;
            // no-workspace-filter: startup recovery finds interrupted agent runs in every workspace
            let candidate: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as("SELECT t.id,t.workspace_id,t.subject_id FROM tasks t JOIN agent_runs r ON r.id=t.subject_id AND r.workspace_id=t.workspace_id JOIN workspaces w ON w.id=t.workspace_id AND w.suspended_at IS NULL WHERE t.kind='agent_run.v1' AND t.status='leased' AND t.lease_until<=now() AND r.status='running' AND t.generation=(SELECT max(newer.generation) FROM tasks newer WHERE newer.workspace_id=t.workspace_id AND newer.kind=t.kind AND newer.subject_id=t.subject_id) AND NOT EXISTS (SELECT 1 FROM tasks active WHERE active.workspace_id=t.workspace_id AND active.kind=t.kind AND active.subject_id=t.subject_id AND active.status='leased' AND active.lease_until>now()) FOR UPDATE OF t,r SKIP LOCKED LIMIT 1")
                .fetch_optional(&mut *tx).await?;
            let Some((task_id, workspace_id, run_id)) = candidate else {
                tx.commit().await?;
                break;
            };
            let owner = format!("agent-recovery:{}", Uuid::new_v4());
            let token = Uuid::new_v4();
            // no-workspace-filter: startup recovery re-leases a task it selected above by id and expired lease
            if sqlx::query("UPDATE tasks SET lease_owner=$2,lease_token=$3,lease_until=now()+interval '60 seconds',updated_at=now() WHERE id=$1 AND status='leased' AND lease_until<=now()")
                .bind(task_id).bind(&owner).bind(token).execute(&mut *tx).await?.rows_affected() != 1 {
                tx.rollback().await?;
                continue;
            }
            // no-workspace-filter: fenced by the id and lease token of a task this worker claimed
            let fenced: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tasks WHERE id=$1 AND status='leased' AND lease_owner=$2 AND lease_token=$3 AND lease_until>now() FOR KEY SHARE)")
                .bind(task_id).bind(&owner).bind(token).fetch_one(&mut *tx).await?;
            if !fenced {
                tx.rollback().await?;
                continue;
            }
            fail_interrupted_agent_run(
                &mut tx,
                workspace_id,
                run_id,
                "agent process restarted during execution",
            )
            .await?;
            self.for_workspace(workspace_id)
                .notify_agent_run_on(
                    &mut tx,
                    run_id,
                    AgentRunStatus::Failed,
                    Some(INTERRUPTED_RUN_CODE),
                )
                .await?;
            self.complete_task_in_transaction(&mut tx, task_id, &owner, token)
                .await?;
            tx.commit().await?;
        }
        Ok(())
    }
}

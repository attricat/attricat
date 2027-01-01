//! Durable, release-pinned server extension operation runs.
//!
//! Operation input is kept only for execution and is deliberately omitted from
//! management projections and audit metadata. Snapshots and diagnostics are
//! recursively redacted before they become durable operator-visible data.

use super::stored_code;
use attricat_domain::states::RunStatus;
use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::task_queue::{MAX_TASK_ERROR_MESSAGE_BYTES, TaskInsert, TaskKind, TaskStatus};

use super::{
    AttricatRepository, ClaimedTask, RepositoryError, bounded_task_error_message,
    extension_secrets::{UNCHECKED_DIAGNOSTIC, without_secrets},
};

const MAX_JSON_BYTES: usize = 64 * 1024;
const MAX_IDEMPOTENCY_BYTES: usize = 128;
/// The run error code of a typed rejection from the component.
pub const RUN_REJECTED_ERROR_CODE: &str = "rejected";
/// The stored run diagnostic field that names a rejection's own code.
pub const RUN_DIAGNOSTIC_CODE_FIELD: &str = "rejection_code";
/// The stored run diagnostic field that keeps a typed failure's text, which
/// the component wrote for people to read.
pub const RUN_DIAGNOSTIC_MESSAGE_FIELD: &str = "message";
/// The most run failures one listing returns.
const MAX_RUN_FAILURES: i64 = 200;

type ClaimedOperationRunRow = (
    String,
    bool,
    bool,
    String,
    Uuid,
    String,
    Value,
    Value,
    Value,
    i32,
    String,
    DateTime<Utc>,
);

#[derive(Clone, Debug)]
pub struct StartExtensionOperation {
    pub extension_id: String,
    /// The HTTP broker obtains this from an authorized runtime snapshot. The
    /// repository rejects a lifecycle race rather than starting on replacement
    /// code that was not schema-validated by that broker.
    pub expected_release_id: Uuid,
    pub operation_id: String,
    pub input: Value,
    pub source_reference: Value,
    pub destination_reference: Value,
    pub idempotency_key: String,
    pub schedule_id: Option<Uuid>,
    pub configuration_snapshot: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct ClaimedExtensionOperationRun {
    pub id: Uuid,
    pub extension_id: String,
    pub installed_release_id: Uuid,
    pub operation_id: String,
    pub operation_handler: String,
    pub abi_version: String,
    pub configuration: Value,
    pub input: Value,
    pub checkpoint: Value,
    pub batch_key: String,
    pub max_checkpoint_bytes: u64,
    /// Set only after a batch checkpoint commits; it is independent from the
    /// checkpoint's contents because `{}` is a valid extension checkpoint.
    pub lifecycle_started: bool,
    pub cancelling: bool,
    /// Every catalog read of the run is at or after this time.
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct ExtensionOperationRun {
    pub id: Uuid,
    pub schedule_id: Option<Uuid>,
    pub connector_job_id: Option<Uuid>,
    pub connector_channel_id: Option<Uuid>,
    pub extension_id: String,
    pub installed_release_id: Uuid,
    pub abi_version: String,
    pub operation_id: String,
    pub status: String,
    pub outputs_expired: bool,
    pub progress: Value,
    pub checkpoint: Value,
    pub attempts: i32,
    pub last_error_code: Option<String>,
    /// The last failure's diagnostic: structured JSON with secrets redacted,
    /// or a fixed notice when the failure carried only opaque text.
    pub last_error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// A failed run, one retrying after a failure, or a completed run that
/// reports failed records, for operators.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct ExtensionRunFailure {
    pub id: Uuid,
    pub extension_id: String,
    pub operation_id: String,
    pub status: String,
    /// The schedule that started the run, if one did.
    pub schedule_id: Option<Uuid>,
    pub attempts: i32,
    pub last_error_code: Option<String>,
    /// The stored diagnostic; see [`ExtensionOperationRun::last_error_message`].
    pub last_error_message: Option<String>,
    /// For a completed run, how many records it reports as failed
    /// (`progress.outcome.failed`).
    pub failed_records: Option<i64>,
    /// For a completed run, the message of the first failed record in
    /// `progress.results`.
    pub failed_record_message: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Whether a failed run has stopped or will try again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunFailureState {
    /// Dead-lettered: it runs again only when someone replays it.
    Failed,
    /// It failed and waits to try again.
    Retrying,
    /// It completed, but reports some of its records as failed.
    CompletedWithFailures,
}

impl ExtensionRunFailure {
    pub fn state(&self) -> RunFailureState {
        if self.status == RunStatus::DeadLetter.as_str() {
            RunFailureState::Failed
        } else if self.status == RunStatus::Completed.as_str() {
            RunFailureState::CompletedWithFailures
        } else {
            RunFailureState::Retrying
        }
    }

    /// The error code and message people read. A completed run's last error
    /// is from an attempt it recovered from; its first failed record's
    /// message explains it instead.
    pub fn error(&self) -> (Option<String>, Option<String>) {
        if self.state() == RunFailureState::CompletedWithFailures {
            (None, self.failed_record_message.clone())
        } else {
            run_diagnostic_parts(
                self.last_error_code.clone(),
                self.last_error_message.clone(),
            )
        }
    }
}

/// A run's stored error as the code and message people read. The component's
/// own code and text message win over the host's generic code; a diagnostic
/// with other fields is shown whole.
pub fn run_diagnostic_parts(
    code: Option<String>,
    diagnostic: Option<String>,
) -> (Option<String>, Option<String>) {
    let Some(diagnostic) = diagnostic else {
        return (code, None);
    };
    let Ok(Value::Object(mut fields)) = serde_json::from_str::<Value>(&diagnostic) else {
        return (code, Some(diagnostic));
    };
    let code = match fields.remove(RUN_DIAGNOSTIC_CODE_FIELD) {
        Some(Value::String(own)) => Some(own),
        _ => code,
    };
    let message = match fields.remove(RUN_DIAGNOSTIC_MESSAGE_FIELD) {
        Some(Value::String(message)) => Some(message),
        _ if fields.is_empty() => None,
        _ => Some(Value::Object(fields).to_string()),
    };
    (code, message)
}

/// The manifest of an installed release, whose content never changes.
pub(super) async fn installed_release_manifest_on(
    connection: &mut sqlx::PgConnection,
    release_id: Uuid,
) -> Result<attricat_extension_manifest::Manifest, RepositoryError> {
    // no-workspace-filter: the caller read the release ID from its own installation
    let manifest: Value =
        sqlx::query_scalar("SELECT manifest FROM installed_extension_releases WHERE id = $1")
            .bind(release_id)
            .fetch_one(connection)
            .await?;
    serde_json::from_value(manifest).map_err(|_| {
        RepositoryError::InvalidExtension("stored extension manifest is invalid".into())
    })
}

fn bounded_object(value: &Value, name: &str) -> Result<(), RepositoryError> {
    if !value.is_object()
        || serde_json::to_vec(value).map_or(true, |bytes| bytes.len() > MAX_JSON_BYTES)
    {
        return Err(RepositoryError::InvalidExtension(format!(
            "operation {name} must be a bounded JSON object"
        )));
    }
    Ok(())
}

fn redact(value: &Value) -> Value {
    match value {
        Value::Object(items) => Value::Object(
            items
                .iter()
                .map(|(key, value)| {
                    let sensitive = [
                        "secret",
                        "password",
                        "credential",
                        "token",
                        "authorization",
                        "key",
                    ]
                    .iter()
                    .any(|needle| key.to_ascii_lowercase().contains(needle));
                    (
                        key.clone(),
                        if sensitive {
                            Value::String("[redacted]".into())
                        } else {
                            redact(value)
                        },
                    )
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact).collect()),
        value => value.clone(),
    }
}

fn bounded_message(value: &str, secrets: &[String]) -> String {
    // Runtime errors are supplied by untrusted components. The extension's
    // secret values are removed first; structured diagnostics then get the
    // same recursive redaction as management-visible snapshots, and plain
    // text is kept as the diagnostic's message. The task envelope rejects
    // failure messages over its byte limit, so the bound is in bytes.
    let value = without_secrets(value, secrets);
    match serde_json::from_str::<Value>(&value) {
        Ok(value) => bounded_task_error_message(
            &serde_json::to_string(&redact(&value)).unwrap_or_else(|_| UNCHECKED_DIAGNOSTIC.into()),
        ),
        Err(_) => text_diagnostic(&value),
    }
}

/// Plain failure text as a diagnostic `{"message": ...}` within the byte
/// limit, shortening the text rather than cutting the JSON.
fn text_diagnostic(text: &str) -> String {
    let mut text = text;
    loop {
        let diagnostic = json!({ RUN_DIAGNOSTIC_MESSAGE_FIELD: text }).to_string();
        if diagnostic.len() <= MAX_TASK_ERROR_MESSAGE_BYTES {
            return diagnostic;
        }
        // Escaping can make the JSON longer than the text, so shrink the
        // text in proportion, by at least one byte each time.
        let keep = (text.len() * MAX_TASK_ERROR_MESSAGE_BYTES / diagnostic.len())
            .min(text.len().saturating_sub(1));
        text = &text[..text.floor_char_boundary(keep)];
    }
}

impl AttricatRepository {
    /// A run failure as stored: without the run's extension's secret values,
    /// redacted and bounded. When the secrets cannot be read, only a fixed
    /// notice is kept.
    async fn run_failure_diagnostic(&self, run_id: Uuid, error: &str) -> String {
        let secrets = async {
            let extension_id: Option<String> = sqlx::query_scalar(
                "SELECT extension_id FROM extension_operation_runs WHERE id = $1 AND workspace_id = $2",
            )
            .bind(run_id)
            .bind(self.workspace_id())
            .fetch_optional(&self.pool)
            .await?;
            match extension_id {
                Some(extension_id) => self.extension_secret_values(&extension_id).await,
                None => Ok(Vec::new()),
            }
        }
        .await;
        match secrets {
            Ok(secrets) => bounded_message(error, &secrets),
            Err(error) => {
                tracing::warn!(%run_id, %error, "run failure kept without its text");
                UNCHECKED_DIAGNOSTIC.into()
            }
        }
    }

    /// Dead-lettered runs, runs waiting to retry after a failure, and
    /// completed runs that report failed records, of one extension or of all,
    /// newest first, from before the `before` position of a previous page.
    pub async fn extension_run_failures(
        &self,
        extension_id: Option<&str>,
        before: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<ExtensionRunFailure>, RepositoryError> {
        let (before_at, before_id) = before.unzip();
        let mut failures: Vec<ExtensionRunFailure> = sqlx::query_as(
            "SELECT id, extension_id, operation_id, status, schedule_id, attempts, last_error_code, last_error_message, CASE WHEN status = $9 THEN LEAST((progress->'outcome'->>'failed')::numeric, $10)::bigint END AS failed_records, CASE WHEN status = $9 THEN jsonb_path_query_first(progress, '$.results[*] ? (@.outcome == \"failed\" && @.message.type() == \"string\").message') #>> '{}' END AS failed_record_message, updated_at FROM extension_operation_runs WHERE workspace_id = $1 AND ($2::text IS NULL OR extension_id = $2) AND (status = $3 OR (status IN ($4, $5) AND last_error_code IS NOT NULL) OR (status = $9 AND jsonb_typeof(progress->'outcome'->'failed') = 'number' AND (progress->'outcome'->>'failed')::numeric > 0)) AND ($6::timestamptz IS NULL OR (updated_at, id) < ($6, $7)) ORDER BY updated_at DESC, id DESC LIMIT $8",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .bind(RunStatus::DeadLetter.as_str())
        .bind(RunStatus::Pending.as_str())
        .bind(RunStatus::Leased.as_str())
        .bind(before_at)
        .bind(before_id)
        .bind(limit.clamp(1, MAX_RUN_FAILURES))
        .bind(RunStatus::Completed.as_str())
        // A component reports the count; saturate it rather than fail the
        // whole listing on a number past bigint.
        .bind(i64::MAX)
        .fetch_all(&self.pool)
        .await?;
        // A failed record's message comes straight from the component's
        // progress, which only has sensitive key names redacted.
        let mut secrets_by_extension: std::collections::HashMap<String, Option<Vec<String>>> =
            std::collections::HashMap::new();
        for failure in &mut failures {
            let Some(message) = failure.failed_record_message.take() else {
                continue;
            };
            if !secrets_by_extension.contains_key(&failure.extension_id) {
                let secrets = match self.extension_secret_values(&failure.extension_id).await {
                    Ok(secrets) => Some(secrets),
                    Err(error) => {
                        tracing::warn!(extension = %failure.extension_id, %error, "failed record message kept without its text");
                        None
                    }
                };
                secrets_by_extension.insert(failure.extension_id.clone(), secrets);
            }
            failure.failed_record_message =
                Some(match &secrets_by_extension[&failure.extension_id] {
                    Some(secrets) => without_secrets(&message, secrets),
                    None => UNCHECKED_DIAGNOSTIC.into(),
                });
        }
        Ok(failures)
    }

    async fn enqueue_extension_operation_task(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run_id: Uuid,
    ) -> Result<(), RepositoryError> {
        self.enqueue_task(
            transaction,
            TaskInsert {
                workspace_id: self.workspace_id(),
                kind: TaskKind::ExtensionOperationRunV1,
                subject_id: run_id,
                generation: 0,
                payload: json!({}),
                correlation_id: self
                    .audit_context
                    .as_ref()
                    .map(|audit| audit.correlation_id),
                causation_id: None,
            },
        )
        .await?;
        Ok(())
    }

    /// Starts an operation against the installation snapshot that is enabled
    /// at this instant. Its unique key makes a client retry return the same run
    /// rather than run the operation twice.
    pub async fn start_extension_operation(
        &self,
        input: StartExtensionOperation,
    ) -> Result<Uuid, RepositoryError> {
        self.start_extension_operation_scoped(input, None).await
    }

    pub(crate) async fn start_extension_operation_scoped(
        &self,
        input: StartExtensionOperation,
        scope: Option<super::blueprint_connector_jobs::ConnectorRunScope>,
    ) -> Result<Uuid, RepositoryError> {
        if input.idempotency_key.is_empty()
            || input.idempotency_key.len() > MAX_IDEMPOTENCY_BYTES
            || !input.idempotency_key.is_ascii()
        {
            return Err(RepositoryError::InvalidExtension(
                "operation idempotency key must be 1-128 ASCII bytes".into(),
            ));
        }
        bounded_object(&input.input, "input")?;
        bounded_object(&input.source_reference, "source reference")?;
        bounded_object(&input.destination_reference, "destination reference")?;

        let mut transaction = self.pool.begin().await?;
        // The manifest is read once the lock is held: joined here, a release
        // changed while waiting for it would match no row.
        let row: Option<(Uuid, Value)> = sqlx::query_as(
            concat!("SELECT i.installed_release_id, i.configuration FROM extension_installations i JOIN workspaces w ON w.id=i.workspace_id WHERE i.workspace_id=$1 AND i.extension_id=$2 AND i.state='enabled' AND ", crate::repository::workspace_admits_installation!(), " FOR UPDATE OF i"),
        )
        .bind(self.workspace_id())
        .bind(&input.extension_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((release, configuration)) = row else {
            return Err(RepositoryError::NotFound("enabled extension installation"));
        };
        if release != input.expected_release_id {
            return Err(RepositoryError::InvalidExtension(
                "extension release changed; revalidate the operation request".into(),
            ));
        }
        let manifest = installed_release_manifest_on(&mut transaction, release).await?;
        let operation = manifest
            .server
            .as_ref()
            .and_then(|server| {
                server
                    .operations
                    .iter()
                    .find(|operation| operation.id == input.operation_id)
            })
            .ok_or_else(|| {
                RepositoryError::InvalidExtension(
                    "operation is not declared by the pinned release".into(),
                )
            })?;
        if serde_json::to_vec(&input.input).map_or(true, |bytes| {
            bytes.len() > operation.max_request_bytes as usize
        }) {
            return Err(RepositoryError::InvalidExtension(
                "operation input exceeds declared bound".into(),
            ));
        }

        let source_reference = input.source_reference.clone();
        let abi = crate::extensions::SUPPORTED_HOST_API;
        let id = Uuid::new_v4();
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO extension_operation_runs(id,workspace_id,extension_id,installed_release_id,abi_version,operation_id,actor_user_id,actor_token_id,configuration_snapshot,input,source_reference,destination_reference,idempotency_key,schedule_id,connector_job_id,connector_blueprint_id,connector_context_id,connector_blueprint_version,connector_channel_id,connector_connection,connector_mode,connector_record_ids) VALUES($1,$2,$3,$4,$13,$5,$6,$7,$8,$9,$10,$11,$12,$14,$15,$16,$17,$18,$19,$20,$21,$22) ON CONFLICT(workspace_id,extension_id,installed_release_id,operation_id,idempotency_key) DO NOTHING RETURNING id",
        )
        .bind(id)
        .bind(self.workspace_id())
        .bind(&input.extension_id)
        .bind(release)
        .bind(&input.operation_id)
        .bind(self.audit_context.as_ref().and_then(|audit| audit.actor_user_id))
        .bind(self.audit_context.as_ref().and_then(|audit| audit.actor_token_id))
        .bind(input.configuration_snapshot.unwrap_or(configuration))
        .bind(input.input)
        .bind(redact(&input.source_reference))
        .bind(redact(&input.destination_reference))
        .bind(&input.idempotency_key)
        .bind(abi)
        .bind(input.schedule_id)
        .bind(scope.as_ref().map(|s| s.job_id))
        .bind(scope.as_ref().map(|s| s.blueprint_id))
        .bind(scope.as_ref().map(|s| s.context_id))
        .bind(scope.as_ref().map(|s| s.blueprint_version))
        .bind(scope.as_ref().and_then(|s| s.channel_id))
        .bind(scope.as_ref().and_then(|s| s.connection.clone()))
        .bind(scope.as_ref().map(|s| s.mode.as_str()))
        .bind(scope.as_ref().and_then(|s| s.record_ids.clone()))
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some(run_id) = inserted {
            self.attach_extension_operation_input_file(
                &mut transaction,
                run_id,
                &input.extension_id,
                release,
                &source_reference,
            )
            .await?;
            self.enqueue_extension_operation_task(&mut transaction, run_id)
                .await?;
            transaction.commit().await?;
            Ok(run_id)
        } else {
            let existing = sqlx::query_scalar(
                "SELECT id FROM extension_operation_runs WHERE workspace_id=$1 AND extension_id=$2 AND installed_release_id=$3 AND operation_id=$4 AND idempotency_key=$5",
            )
            .bind(self.workspace_id())
            .bind(&input.extension_id)
            .bind(release)
            .bind(&input.operation_id)
            .bind(&input.idempotency_key)
            .fetch_one(&mut *transaction)
            .await?;
            transaction.commit().await?;
            Ok(existing)
        }
    }

    /// Attaches the claimed envelope to the run before invoking untrusted
    /// code. The task fence is the sole authority for a checkpoint commit.
    pub async fn begin_extension_operation_task(
        &self,
        task: &ClaimedTask,
    ) -> Result<Option<ClaimedExtensionOperationRun>, RepositoryError> {
        if task.kind != TaskKind::ExtensionOperationRunV1
            || task.workspace_id != self.workspace_id()
        {
            return Err(RepositoryError::InvalidExtension(
                "operation task mismatch".into(),
            ));
        }
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let row: Option<ClaimedOperationRunRow> = sqlx::query_as(
            "SELECT status,cancellation_requested,lifecycle_started,extension_id,installed_release_id,operation_id,configuration_snapshot,input,checkpoint,batch_number,abi_version,created_at FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((
            status,
            cancelling,
            lifecycle_started,
            extension_id,
            release,
            operation_id,
            configuration,
            input,
            checkpoint,
            batch_number,
            abi_version,
            created_at,
        )) = row
        else {
            return Err(RepositoryError::InvalidExtension(
                "operation task subject missing".into(),
            ));
        };
        if stored_code::<RunStatus>(status)?.is_terminal() {
            transaction.commit().await?;
            return Ok(None);
        }
        let manifest = self
            .cached_release_manifest_on(&mut transaction, release)
            .await?;
        let handler = manifest
            .server
            .as_ref()
            .and_then(|server| {
                server
                    .operations
                    .iter()
                    .find(|operation| operation.id == operation_id)
                    .map(|operation| (operation.handler.clone(), operation.max_checkpoint_bytes))
            })
            .ok_or_else(|| {
                RepositoryError::InvalidExtension(
                    "pinned operation is not declared by release".into(),
                )
            })?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='leased',attempts=attempts+1,lease_token=$3,lease_owner=$4,lease_until=$5,started_at=COALESCE(started_at,clock_timestamp()),updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status IN ('pending','leased')",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(task.lease_token)
        .bind(&task.lease_owner)
        .bind(task.lease_until)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run is not runnable".into(),
            ));
        }
        transaction.commit().await?;
        Ok(Some(ClaimedExtensionOperationRun {
            id: task.subject_id,
            extension_id,
            installed_release_id: release,
            operation_id,
            operation_handler: handler.0,
            abi_version: abi_version.clone(),
            configuration,
            input,
            checkpoint,
            batch_key: format!("{}:{}", task.subject_id, batch_number),
            max_checkpoint_bytes: handler.1,
            lifecycle_started,
            cancelling,
            created_at,
        }))
    }

    /// Releases a run whose pinned release is currently disabled, quarantined,
    /// upgraded, or missing grants. The envelope remains queued for a future
    /// authorization change but never substitutes a newer release.
    pub async fn pause_extension_operation_task(
        &self,
        task: &ClaimedTask,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='pending',lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$3",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(task.lease_token)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Commits exactly one batch while the task token is still live. A stale
    /// worker fails the task-fence check before it can overwrite a checkpoint.
    pub async fn checkpoint_extension_operation_task(
        &self,
        task: &ClaimedTask,
        run: &ClaimedExtensionOperationRun,
        checkpoint: Value,
        progress: Value,
        done: bool,
    ) -> Result<bool, RepositoryError> {
        self.checkpoint_extension_operation_task_until(task, run, checkpoint, progress, done, None)
            .await
    }

    /// [`Self::checkpoint_extension_operation_task`] for a batch that asked to
    /// be resumed at `resume_at` rather than at once.
    pub async fn checkpoint_extension_operation_task_until(
        &self,
        task: &ClaimedTask,
        run: &ClaimedExtensionOperationRun,
        checkpoint: Value,
        progress: Value,
        done: bool,
        resume_at: Option<chrono::DateTime<Utc>>,
    ) -> Result<bool, RepositoryError> {
        bounded_object(&checkpoint, "checkpoint")?;
        bounded_object(&progress, "progress")?;
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        // A committed batch has recovered from any earlier failure, so the
        // run no longer reports one.
        let changed: Option<String> = sqlx::query_scalar(
            "UPDATE extension_operation_runs SET checkpoint=$3,progress=$4,lifecycle_started=true,batch_number=batch_number+1,deferrals=0,status=CASE WHEN cancellation_requested AND cancellation_delivered THEN 'cancelled' WHEN cancellation_requested THEN 'pending' WHEN $5 THEN 'completed' ELSE 'pending' END,completed_at=CASE WHEN $5 AND NOT cancellation_requested THEN clock_timestamp() ELSE completed_at END,cancelled_at=CASE WHEN cancellation_requested AND cancellation_delivered THEN clock_timestamp() ELSE cancelled_at END,resume_at=$7,last_error_code=NULL,last_error_message=NULL,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$6 RETURNING status",
        )
        .bind(run.id)
        .bind(self.workspace_id())
        // Checkpoints are execution state and must round-trip unchanged; they
        // are never returned by management projections. Progress is operator
        // visible, so redact it before persisting it.
        .bind(checkpoint)
        .bind(redact(&progress))
        .bind(done)
        .bind(task.lease_token)
        .bind(resume_at)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(status) = changed else {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        };
        transaction.commit().await?;
        Ok(matches!(
            stored_code::<RunStatus>(status)?,
            RunStatus::Completed | RunStatus::Cancelled
        ))
    }

    /// Records that the cooperative cancellation export has returned while
    /// this worker's task lease remains valid. The checkpoint transition only
    /// makes a requested cancellation terminal after this durable delivery.
    pub async fn mark_extension_operation_cancellation_delivered(
        &self,
        task: &ClaimedTask,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET cancellation_delivered=true,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$3 AND cancellation_requested",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(task.lease_token)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation cancellation delivery lost its lease".into(),
            ));
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Reads the cancellation flag again while holding the task fence. This is
    /// called immediately before and after an untrusted component invocation.
    pub async fn extension_operation_cancellation_requested(
        &self,
        task: &ClaimedTask,
    ) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let requested: Option<bool> = sqlx::query_scalar(
            "SELECT cancellation_requested FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$3 FOR UPDATE",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(task.lease_token)
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        requested
            .ok_or_else(|| RepositoryError::InvalidExtension("operation run lost its lease".into()))
    }

    /// Atomically consumes the task failure budget and transitions the run so
    /// a process crash cannot leave a dead-lettered envelope looking runnable.
    pub async fn fail_extension_operation_task(
        &self,
        task: &ClaimedTask,
        error: &str,
    ) -> Result<bool, RepositoryError> {
        self.retry_extension_operation_task(task, error, Utc::now() + Duration::seconds(1))
            .await
    }

    /// Dead-letters a run and its envelope together once the failure budget
    /// is spent, however the run was left: a run whose last holder crashed is
    /// still leased under that holder's token. Returns false when the run had
    /// already ended, which leaves the envelope to the caller.
    pub async fn dead_letter_extension_operation_task(
        &self,
        task: &ClaimedTask,
        error: &str,
    ) -> Result<bool, RepositoryError> {
        let error = self.run_failure_diagnostic(task.subject_id, error).await;
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='dead_letter',last_error_code='operation',last_error_message=$3,resume_at=NULL,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status IN ('pending','leased')",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(&error)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Ok(false);
        }
        self.dead_letter_task_in_transaction(&mut transaction, task, "operation", &error)
            .await?;
        transaction.commit().await?;
        Ok(true)
    }

    /// Releases a failed batch for a retry at `at` without committing a
    /// checkpoint, so the same batch key replays. The envelope's failure
    /// budget decides whether the run is retried or dead-lettered.
    pub async fn retry_extension_operation_task(
        &self,
        task: &ClaimedTask,
        error: &str,
        at: chrono::DateTime<Utc>,
    ) -> Result<bool, RepositoryError> {
        let error = self.run_failure_diagnostic(task.subject_id, error).await;
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let terminal = self
            .retry_task_at_in_transaction(
                &mut transaction,
                task.id,
                &task.lease_owner,
                task.lease_token,
                at,
                "operation",
                &error,
            )
            .await?
            == TaskStatus::DeadLetter;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status=CASE WHEN $3 THEN 'dead_letter' ELSE 'pending' END,last_error_code='operation',last_error_message=$4,resume_at=CASE WHEN $3 THEN NULL ELSE $6 END,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$5",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(terminal)
        .bind(&error)
        .bind(task.lease_token)
        .bind(at)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        }
        transaction.commit().await?;
        Ok(terminal)
    }

    /// Re-runs the same batch at `at` without spending the failure budget,
    /// for a batch that asked to wait (a typed retry with an explicit delay,
    /// such as a destination's 429). The run and its task are released in
    /// one transaction. A run may wait at most `limit` times in a row
    /// without completing a batch; past that nothing changes and this
    /// returns false, so the caller spends the failure budget instead.
    /// Without a limit the wait is progress: like a checkpoint, it starts
    /// the count of waits in a row again.
    pub async fn defer_extension_operation_task(
        &self,
        task: &ClaimedTask,
        message: &str,
        at: chrono::DateTime<Utc>,
        limit: Option<i32>,
    ) -> Result<bool, RepositoryError> {
        let message = self.run_failure_diagnostic(task.subject_id, message).await;
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let deferrals: Option<i32> = sqlx::query_scalar("SELECT deferrals FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$3 FOR UPDATE")
            .bind(task.subject_id).bind(self.workspace_id()).bind(task.lease_token)
            .fetch_optional(&mut *transaction).await?;
        let Some(deferrals) = deferrals else {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        };
        if limit.is_some_and(|limit| deferrals >= limit) {
            return Ok(false);
        }
        // no-workspace-filter: fenced by the id and lease token of a task this worker claimed
        let task_changed = sqlx::query("UPDATE tasks SET status='queued',available_at=$4,lease_owner=NULL,lease_token=NULL,lease_until=NULL,updated_at=now() WHERE id=$1 AND status='leased' AND lease_owner=$2 AND lease_token=$3")
            .bind(task.id).bind(&task.lease_owner).bind(task.lease_token).bind(at)
            .execute(&mut *transaction).await?.rows_affected();
        let run_changed = sqlx::query("UPDATE extension_operation_runs SET status='pending',deferrals=CASE WHEN $6 THEN deferrals+1 ELSE 0 END,last_error_code='retry',last_error_message=$4,resume_at=$5,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$3")
            .bind(task.subject_id).bind(self.workspace_id()).bind(task.lease_token)
            .bind(&message).bind(at).bind(limit.is_some())
            .execute(&mut *transaction).await?.rows_affected();
        if task_changed != 1 || run_changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        }
        transaction.commit().await?;
        Ok(true)
    }

    /// Dead-letters a run whose batch reported a permanent (rejected)
    /// failure. Nothing is retried; an operator may replay the run.
    pub async fn reject_extension_operation_task(
        &self,
        task: &ClaimedTask,
        error: &str,
    ) -> Result<(), RepositoryError> {
        let error = self.run_failure_diagnostic(task.subject_id, error).await;
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='dead_letter',last_error_code=$5,last_error_message=$3,resume_at=NULL,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$4",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(&error)
        .bind(task.lease_token)
        .bind(RUN_REJECTED_ERROR_CODE)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        }
        self.dead_letter_task_in_transaction(&mut transaction, task, "rejected", &error)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn cancel_extension_operation(&self, id: Uuid) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(self.workspace_id())
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(status) = status else {
            transaction.commit().await?;
            return Ok(false);
        };
        let changed = self
            .cancel_locked_extension_operation(&mut transaction, id, stored_code(status)?)
            .await?;
        transaction.commit().await?;
        Ok(changed)
    }

    /// Cancels a run whose row the transaction holds. A worker may already
    /// hold a pending run's task, so it is then asked to cancel like a leased
    /// run.
    async fn cancel_locked_extension_operation(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        id: Uuid,
        status: RunStatus,
    ) -> Result<bool, RepositoryError> {
        let queued_task: Option<Uuid> = if status == RunStatus::Pending {
            sqlx::query_scalar("SELECT id FROM tasks WHERE workspace_id=$1 AND kind='extension_operation_run.v1' AND subject_id=$2 AND status='queued' ORDER BY generation DESC LIMIT 1 FOR UPDATE")
                .bind(self.workspace_id()).bind(id).fetch_optional(&mut **transaction).await?
        } else {
            None
        };
        let changed = match (status, queued_task) {
            (RunStatus::Pending, Some(task_id)) => {
                let changed = sqlx::query("UPDATE extension_operation_runs SET status='cancelled',cancelled_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2")
                    .bind(id).bind(self.workspace_id()).execute(&mut **transaction).await?.rows_affected();
                self.cancel_queued_task(transaction, task_id).await?;
                changed
            }
            (RunStatus::Pending | RunStatus::Leased, _) => sqlx::query("UPDATE extension_operation_runs SET cancellation_requested=true,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2")
                .bind(id).bind(self.workspace_id()).execute(&mut **transaction).await?.rows_affected(),
            (RunStatus::Completed | RunStatus::DeadLetter | RunStatus::Cancelled, _) => 0,
        };
        Ok(changed == 1)
    }

    /// Ends a superseded release's unfinished runs: they can never resume, and
    /// would otherwise count as overlap for its schedules and jobs.
    pub(crate) async fn cancel_extension_operations_of_release(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        extension_id: &str,
        release_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let runs: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,status FROM extension_operation_runs WHERE workspace_id=$1 AND extension_id=$2 AND installed_release_id=$3 AND status IN ('pending','leased') FOR UPDATE",
        )
        .bind(self.workspace_id())
        .bind(extension_id)
        .bind(release_id)
        .fetch_all(&mut **transaction)
        .await?;
        for (id, status) in runs {
            self.cancel_locked_extension_operation(transaction, id, stored_code(status)?)
                .await?;
        }
        Ok(())
    }

    /// Cancels a leased run asked to cancel whose release is no longer the
    /// installed one, so no code remains to deliver the cancellation to.
    /// Answers whether it did.
    pub async fn cancel_superseded_extension_operation_task(
        &self,
        task: &ClaimedTask,
    ) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.for_task(task)
            .ensure_task_fence(&mut transaction)
            .await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs r SET status='cancelled',cancelled_at=clock_timestamp(),lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE r.id=$1 AND r.workspace_id=$2 AND r.status='leased' AND r.lease_token=$3 AND r.cancellation_requested AND NOT EXISTS(SELECT 1 FROM extension_installations i WHERE i.workspace_id=r.workspace_id AND i.extension_id=r.extension_id AND i.installed_release_id=r.installed_release_id)",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id())
        .bind(task.lease_token)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        transaction.commit().await?;
        Ok(changed == 1)
    }

    /// A replayed run starts with a fresh failure and deferral budget.
    /// Returns `InvalidContext` when an interactive run's selection context
    /// was deleted after it failed: replaying it could never read its
    /// selection. The share lock serializes with `delete_context`.
    pub async fn replay_extension_operation(&self, id: Uuid) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let context_id: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT selection_context_id FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2 AND status='dead_letter' FOR UPDATE",
        )
        .bind(id)
        .bind(self.workspace_id())
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some(Some(context_id)) = context_id {
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM attribute_contexts WHERE id=$1 AND workspace_id=$2 FOR SHARE",
            )
            .bind(context_id)
            .bind(self.workspace_id())
            .fetch_optional(&mut *transaction)
            .await?;
            if exists.is_none() {
                return Err(RepositoryError::InvalidContext);
            }
        }
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='pending',cancellation_requested=false,cancellation_delivered=false,attempts=0,deferrals=0,resume_at=NULL,last_error_code=NULL,last_error_message=NULL,completed_at=NULL,cancelled_at=NULL,lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='dead_letter' AND NOT outputs_expired",
        )
        .bind(id)
        .bind(self.workspace_id())
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed == 0 {
            transaction.commit().await?;
            return Ok(false);
        }
        let task_id: Uuid = sqlx::query_scalar("SELECT id FROM tasks WHERE workspace_id=$1 AND kind='extension_operation_run.v1' AND subject_id=$2 AND status='dead_letter' ORDER BY generation DESC LIMIT 1 FOR UPDATE")
            .bind(self.workspace_id()).bind(id).fetch_one(&mut *transaction).await?;
        self.replay_task(&mut transaction, task_id).await?;
        transaction.commit().await?;
        Ok(true)
    }

    pub async fn list_extension_operation_runs(
        &self,
    ) -> Result<Vec<ExtensionOperationRun>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT id,schedule_id,connector_job_id,connector_channel_id,extension_id,installed_release_id,abi_version,operation_id,status,outputs_expired,progress,checkpoint,attempts,last_error_code,last_error_message,created_at,completed_at FROM extension_operation_runs WHERE workspace_id=$1 ORDER BY created_at DESC,id DESC LIMIT 200",
        )
        .bind(self.workspace_id())
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn extension_operation_runs_page(
        &self,
        extension_id: Option<&str>,
        connector_job_id: Option<Uuid>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<ExtensionOperationRun>, bool), RepositoryError> {
        let mut rows = sqlx::query_as("SELECT id,schedule_id,connector_job_id,connector_channel_id,extension_id,installed_release_id,abi_version,operation_id,status,outputs_expired,progress,checkpoint,attempts,last_error_code,last_error_message,created_at,completed_at FROM extension_operation_runs WHERE workspace_id=$1 AND ($2::text IS NULL OR extension_id=$2) AND ($3::uuid IS NULL OR connector_job_id=$3) ORDER BY created_at DESC,id DESC LIMIT $4 OFFSET $5")
            .bind(self.workspace_id()).bind(extension_id).bind(connector_job_id)
            .bind(limit + 1).bind(offset).fetch_all(&self.pool).await?;
        let has_more = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        Ok((rows, has_more))
    }

    pub async fn extension_operation_run(
        &self,
        id: Uuid,
    ) -> Result<Option<ExtensionOperationRun>, RepositoryError> {
        sqlx::query_as("SELECT id,schedule_id,connector_job_id,connector_channel_id,extension_id,installed_release_id,abi_version,operation_id,status,outputs_expired,progress,checkpoint,attempts,last_error_code,last_error_message,created_at,completed_at FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2")
            .bind(id).bind(self.workspace_id()).fetch_optional(&self.pool).await.map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_removes_nested_credential_named_values() {
        let value = json!({"token": "top-secret", "nested": {"apiKey": "also-secret", "safe": 1}});
        assert_eq!(
            redact(&value),
            json!({"token": "[redacted]", "nested": {"apiKey": "[redacted]", "safe": 1}})
        );
    }

    #[test]
    fn bounded_objects_reject_scalars_and_oversized_values() {
        assert!(bounded_object(&json!("not an object"), "input").is_err());
        assert!(bounded_object(&json!({"payload": "x".repeat(MAX_JSON_BYTES)}), "input").is_err());
    }

    #[test]
    fn failure_text_is_kept_without_the_extensions_secret_values() {
        let secrets = ["top-secret".to_owned(), "q\"uote".to_owned(), String::new()];
        assert_eq!(
            bounded_message("GET /invoices.json?api_token=top-secret: 401", &secrets),
            r#"{"message":"GET /invoices.json?api_token=[redacted]: 401"}"#
        );
        assert_eq!(
            bounded_message(
                r#"{"password":"x","detail":"sent q\"uote and top-secret"}"#,
                &secrets
            ),
            r#"{"password":"[redacted]","detail":"sent [redacted] and [redacted]"}"#
        );
        assert_eq!(
            bounded_message(r#"{"password":"top","safe":"detail"}"#, &[]),
            r#"{"password":"[redacted]","safe":"detail"}"#
        );
    }

    #[test]
    fn long_failure_text_is_shortened_inside_its_diagnostic() {
        let message = bounded_message(&"\u{0105}\n".repeat(1024), &[]);
        assert!(message.len() <= MAX_TASK_ERROR_MESSAGE_BYTES);
        let value: Value = serde_json::from_str(&message).unwrap();
        assert!(value["message"].as_str().unwrap().starts_with('\u{0105}'));
    }

    #[test]
    fn multibyte_failure_diagnostics_fit_the_task_error_byte_limit() {
        let message = bounded_message(&json!({"detail": "\u{0105}".repeat(1024)}).to_string(), &[]);
        assert!(message.len() <= 1024);
        assert!(message.starts_with(r#"{"detail":""#));
        assert!(message.ends_with('\u{0105}'));
    }
}

#[cfg(test)]
mod diagnostic_tests {
    use super::run_diagnostic_parts;

    fn parts(code: Option<&str>, diagnostic: Option<&str>) -> (Option<String>, Option<String>) {
        run_diagnostic_parts(code.map(Into::into), diagnostic.map(Into::into))
    }

    #[test]
    fn a_typed_failure_shows_its_own_code_and_message() {
        assert_eq!(
            parts(
                Some("rejected"),
                Some(r#"{"message":"NIP is invalid","rejection_code":"client_rejected"}"#)
            ),
            (
                Some("client_rejected".into()),
                Some("NIP is invalid".into())
            )
        );
        assert_eq!(
            parts(Some("retry"), Some(r#"{"message":"Fakturownia is down"}"#)),
            (Some("retry".into()), Some("Fakturownia is down".into()))
        );
    }

    #[test]
    fn other_diagnostics_are_shown_whole() {
        assert_eq!(
            parts(Some("operation"), Some(r#"{"status":503}"#)),
            (Some("operation".into()), Some(r#"{"status":503}"#.into()))
        );
        assert_eq!(
            parts(
                Some("operation"),
                Some("operation failure (diagnostics redacted)")
            ),
            (
                Some("operation".into()),
                Some("operation failure (diagnostics redacted)".into())
            )
        );
        assert_eq!(
            parts(Some("rejected"), Some("{}")),
            (Some("rejected".into()), None)
        );
        assert_eq!(parts(None, None), (None, None));
    }
}

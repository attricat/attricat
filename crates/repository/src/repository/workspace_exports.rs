//! Full workspace exports: one ZIP archive with every blueprint revision,
//! record, comment, publication, history entry, saved view, context and
//! stored file of a workspace, for customers who take their data elsewhere.
//!
//! An owner starts one from the web app or the API, and the operator can
//! start one for any workspace, a suspended one included, so the data can be
//! handed over after a customer leaves. A `workspace_export.v1` task writes
//! the archive as a multipart upload to object storage, one part at a time:
//! each uploaded part commits the writer's position with it ([`runner`]), so a
//! restarted worker continues after the last part and memory stays bounded
//! by one part however large the workspace is. A finished archive can be
//! downloaded until its retention period ends; maintenance then deletes it.
//!
//! The archive's format is described by the README it contains
//! (`workspace_exports/README.md`) and in `docs/workspace-exports.md`.

mod runner;
mod sections;
mod zip_writer;

use attricat_domain::states::{WorkspaceExportRequester, WorkspaceExportStatus};
use attricat_storage::{ObjectStore, ObjectStoreError};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, SystemRepository, operator_workspaces::operator_metadata,
    stored_code,
};
use crate::task_queue::{TaskInsert, TaskKind};

pub use runner::{WorkspaceExportLimits, WorkspaceExportRun};

/// The `format` the archive's manifest names.
pub const WORKSPACE_EXPORT_FORMAT: &str = "attricat-workspace-export";
/// Raised when the archive's layout changes in a way readers must know.
pub const WORKSPACE_EXPORT_FORMAT_VERSION: u32 = 1;
/// How long a finished archive can be downloaded unless the deployment sets
/// `WORKSPACE_EXPORT_RETENTION_DAYS`.
pub const DEFAULT_WORKSPACE_EXPORT_RETENTION_DAYS: u32 = 7;
/// The longest retention a deployment may set.
pub const MAX_WORKSPACE_EXPORT_RETENTION_DAYS: u32 = 90;
/// The media type of the archive.
pub const WORKSPACE_EXPORT_MEDIA_TYPE: &str = "application/zip";
/// Exports a list returns, newest first.
pub const MAX_LISTED_WORKSPACE_EXPORTS: i64 = 20;
/// Exports one maintenance pass expires or cleans up.
pub const WORKSPACE_EXPORT_EXPIRY_BATCH: i64 = 50;

/// The audit actions of exports.
const START_ACTION: &str = "workspace.export.start";
const DOWNLOAD_ACTION: &str = "workspace.export.download";
/// The task payload key naming the export.
const EXPORT_ID_KEY: &str = "export_id";
/// The failure an export records when its task runs out of retries.
const EXHAUSTED_FAILURE: &str = "the export stopped after repeated failures";
/// Why an export stops when its workspace is deleted.
const WORKSPACE_DELETION_FAILURE: (&str, &str) = (
    super::ErrorCode::WorkspaceDeletionInProgress.as_str(),
    "the workspace is being deleted",
);

/// An export as members and the operator see it.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct WorkspaceExport {
    pub id: Uuid,
    #[sqlx(try_from = "String")]
    pub status: WorkspaceExportStatus,
    #[sqlx(try_from = "String")]
    pub requested_by: WorkspaceExportRequester,
    pub requested_by_user_id: Option<Uuid>,
    pub records_total: i64,
    pub records_done: i64,
    pub files_total: i64,
    pub files_done: i64,
    /// Bytes of the archive uploaded so far.
    pub bytes_written: i64,
    /// The finished archive's size.
    pub byte_size: Option<i64>,
    /// Why a failed export stopped.
    pub failure_code: Option<String>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    /// The archive is deleted at this time.
    pub expires_at: Option<DateTime<Utc>>,
}

const EXPORT_COLUMNS: &str = "e.id, e.status, e.requested_by, e.requested_by_user_id, \
     e.records_total, e.records_done, e.files_total, e.files_done, e.bytes_written, e.byte_size, \
     e.failure_code, e.created_at, e.started_at, e.completed_at, e.expires_at";

/// What a download streams.
#[derive(Clone, Debug)]
pub struct WorkspaceExportDownload {
    pub object_key: String,
    pub byte_size: u64,
    /// The name the archive is saved under.
    pub file_name: String,
}

/// The object key of an export's archive. Keys are never shown to clients.
fn object_key(workspace_id: Uuid, export_id: Uuid) -> String {
    format!("workspace-exports/{workspace_id}/{export_id}.zip")
}

/// The export a `workspace_export.v1` task payload names.
pub fn workspace_export_task_id(payload: &Value) -> Option<Uuid> {
    payload
        .get(EXPORT_ID_KEY)
        .and_then(Value::as_str)
        .and_then(|value| value.parse().ok())
}

/// What a download reads of an export and its workspace.
#[derive(sqlx::FromRow)]
struct DownloadRow {
    status: String,
    byte_size: Option<i64>,
    object_key: String,
    login_identifier: String,
    created_at: DateTime<Utc>,
    past_expiry: bool,
}

impl AttricatRepository {
    /// Starts an export of the whole workspace, or returns the one already
    /// running with `false`. Only one runs at a time. `user_id` names the
    /// member who asked; the operator passes `None`.
    pub async fn start_workspace_export(
        &self,
        user_id: Option<Uuid>,
    ) -> Result<(WorkspaceExport, bool), RepositoryError> {
        let requester = if user_id.is_some() {
            WorkspaceExportRequester::Member
        } else {
            WorkspaceExportRequester::Operator
        };
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        let deleting: Option<bool> = sqlx::query_scalar(
            "SELECT deletion_requested_at IS NOT NULL FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *transaction)
        .await?;
        match deleting {
            None => return Err(RepositoryError::NotFound("workspace")),
            Some(true) => return Err(RepositoryError::WorkspaceDeletionInProgress),
            Some(false) => {}
        }
        let id = Uuid::new_v4();
        let inserted = sqlx::query(
            "INSERT INTO workspace_exports (id, workspace_id, status, requested_by, requested_by_user_id, object_key, part_bytes) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (workspace_id) WHERE status IN ('queued', 'running') DO NOTHING",
        )
        .bind(id)
        .bind(workspace_id)
        .bind(WorkspaceExportStatus::Queued.as_str())
        .bind(requester.as_str())
        .bind(user_id)
        .bind(object_key(workspace_id, id))
        .bind(WorkspaceExportLimits::default().part_bytes as i64)
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            == 1;
        if !inserted {
            let working = sqlx::query_as::<_, WorkspaceExport>(sqlx::AssertSqlSafe(format!(
                "SELECT {EXPORT_COLUMNS} FROM workspace_exports e WHERE e.workspace_id = $1 AND e.status IN ('queued', 'running')"
            )))
            .bind(workspace_id)
            .fetch_one(&mut *transaction)
            .await?;
            transaction.rollback().await?;
            return Ok((working, false));
        }
        self.enqueue_task(
            &mut transaction,
            TaskInsert {
                workspace_id,
                kind: TaskKind::WorkspaceExportV1,
                subject_id: id,
                generation: 0,
                payload: json!({ EXPORT_ID_KEY: id.to_string() }),
                correlation_id: Some(id),
                causation_id: None,
            },
        )
        .await?;
        let target = json!({ "type": "workspace_export", "id": id });
        let metadata = json!({ "requested_by": requester.as_str() });
        let audited = match requester {
            WorkspaceExportRequester::Member => {
                self.with_workspace_audit_action(START_ACTION, target, metadata)
            }
            WorkspaceExportRequester::Operator => {
                self.with_workspace_audit_action(START_ACTION, target, operator_metadata(metadata))
            }
        };
        audited.commit_mutation(transaction).await?;
        let export = self
            .workspace_export(id)
            .await?
            .ok_or(RepositoryError::NotFound("workspace export"))?;
        Ok((export, true))
    }

    /// The workspace's most recent exports, newest first.
    pub async fn list_workspace_exports(&self) -> Result<Vec<WorkspaceExport>, RepositoryError> {
        Ok(sqlx::query_as::<_, WorkspaceExport>(sqlx::AssertSqlSafe(format!(
            "SELECT {EXPORT_COLUMNS} FROM workspace_exports e WHERE e.workspace_id = $1 ORDER BY e.created_at DESC, e.id DESC LIMIT $2"
        )))
        .bind(self.workspace_id.0)
        .bind(MAX_LISTED_WORKSPACE_EXPORTS)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn workspace_export(
        &self,
        export_id: Uuid,
    ) -> Result<Option<WorkspaceExport>, RepositoryError> {
        Ok(sqlx::query_as::<_, WorkspaceExport>(sqlx::AssertSqlSafe(format!(
            "SELECT {EXPORT_COLUMNS} FROM workspace_exports e WHERE e.workspace_id = $1 AND e.id = $2"
        )))
        .bind(self.workspace_id.0)
        .bind(export_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// What to stream for a finished export, recording the download in the
    /// audit log. `operator` says the operator downloads it.
    pub async fn download_workspace_export(
        &self,
        export_id: Uuid,
        operator: bool,
    ) -> Result<WorkspaceExportDownload, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let row = sqlx::query_as::<_, DownloadRow>(
            "SELECT e.status, e.byte_size, e.object_key, w.login_identifier, e.created_at, e.expires_at IS NOT NULL AND e.expires_at <= now() AS past_expiry FROM workspace_exports e JOIN workspaces w ON w.id = e.workspace_id WHERE e.workspace_id = $1 AND e.id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(export_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let DownloadRow {
            status,
            byte_size,
            object_key,
            login_identifier,
            created_at,
            past_expiry,
        } = row.ok_or(RepositoryError::NotFound("workspace export"))?;
        let status: WorkspaceExportStatus = stored_code(status)?;
        let byte_size = match (status, byte_size) {
            (WorkspaceExportStatus::Ready, Some(size)) if !past_expiry => size,
            (WorkspaceExportStatus::Ready, _) => {
                return Err(RepositoryError::WorkspaceExportNotReady(
                    WorkspaceExportStatus::Expired,
                ));
            }
            (status, _) => return Err(RepositoryError::WorkspaceExportNotReady(status)),
        };
        let target = json!({ "type": "workspace_export", "id": export_id });
        let metadata = json!({ "byte_size": byte_size });
        let audited = if operator {
            self.with_workspace_audit_action(DOWNLOAD_ACTION, target, operator_metadata(metadata))
        } else {
            self.with_workspace_audit_action(DOWNLOAD_ACTION, target, metadata)
        };
        audited.commit_mutation(transaction).await?;
        Ok(WorkspaceExportDownload {
            object_key,
            byte_size: byte_size as u64,
            file_name: format!(
                "attricat-{}-{}.zip",
                login_identifier.replace(|ch: char| !ch.is_ascii_alphanumeric(), "-"),
                created_at.format("%Y-%m-%d")
            ),
        })
    }

    /// Marks an export whose task ran out of retries as failed. Maintenance
    /// discards its unfinished upload.
    pub async fn dead_letter_workspace_export(
        &self,
        export_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.fail_export_on(
            &mut transaction,
            export_id,
            super::ErrorCode::InternalError.as_str(),
            EXHAUSTED_FAILURE,
        )
        .await?;
        self.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn fail_export_on(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        export_id: Uuid,
        code: &str,
        message: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE workspace_exports SET status = $3, failure_code = $4, failure_message = $5, progress = '{}'::jsonb, completed_at = now(), updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status IN ('queued', 'running')")
            .bind(self.workspace_id.0)
            .bind(export_id)
            .bind(WorkspaceExportStatus::Failed.as_str())
            .bind(code)
            .bind(super::tasks::bounded_task_error_message(message))
            .execute(&mut **transaction)
            .await?;
        sqlx::query(
            "DELETE FROM workspace_export_parts WHERE workspace_id = $1 AND export_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(export_id)
        .execute(&mut **transaction)
        .await?;
        sqlx::query(
            "DELETE FROM workspace_export_entries WHERE workspace_id = $1 AND export_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(export_id)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct ExpiringExport {
    id: Uuid,
    workspace_id: Uuid,
    #[sqlx(try_from = "String")]
    status: WorkspaceExportStatus,
    object_key: String,
    upload_id: Option<String>,
}

impl SystemRepository {
    /// Deletes archives whose retention ended and discards the unfinished
    /// uploads of failed exports and of exports in a workspace being deleted,
    /// which can no longer run. Returns how many exports it settled; an
    /// object storage outage leaves the rest for the next pass.
    pub async fn expire_workspace_exports(
        &self,
        store: &dyn ObjectStore,
        batch: i64,
    ) -> Result<u64, RepositoryError> {
        let due = sqlx::query_as::<_, ExpiringExport>(
            // no-workspace-filter: maintenance settles expired exports of every workspace
            "SELECT e.id, e.workspace_id, e.status, e.object_key, e.upload_id FROM workspace_exports e JOIN workspaces w ON w.id = e.workspace_id WHERE (e.status = 'ready' AND e.expires_at <= now()) OR (e.status = 'failed' AND e.upload_id IS NOT NULL) OR (e.status IN ('queued', 'running') AND w.deletion_requested_at IS NOT NULL) ORDER BY e.expires_at NULLS FIRST, e.id LIMIT $1",
        )
        .bind(batch)
        .fetch_all(&self.pool)
        .await?;
        let mut settled = 0;
        for export in due {
            let removed = match (export.status, &export.upload_id) {
                (WorkspaceExportStatus::Ready, _) => store.delete(&export.object_key).await,
                (_, Some(upload_id)) => store.abort_multipart(&export.object_key, upload_id).await,
                (_, None) => Ok(()),
            };
            match removed {
                Ok(()) | Err(ObjectStoreError::NotFound) => {}
                Err(error) => {
                    tracing::warn!(%error, export_id = %export.id, "workspace export cleanup waits for object storage");
                    break;
                }
            }
            let (next_status, failure) = match export.status {
                WorkspaceExportStatus::Ready => (WorkspaceExportStatus::Expired, None),
                WorkspaceExportStatus::Queued | WorkspaceExportStatus::Running => (
                    WorkspaceExportStatus::Failed,
                    Some(WORKSPACE_DELETION_FAILURE),
                ),
                status => (status, None),
            };
            settled += sqlx::query("UPDATE workspace_exports SET status = $3, upload_id = NULL, failure_code = COALESCE($5, failure_code), failure_message = COALESCE($6, failure_message), progress = CASE WHEN $5::text IS NULL THEN progress ELSE '{}'::jsonb END, updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status = $4")
                .bind(export.workspace_id)
                .bind(export.id)
                .bind(next_status.as_str())
                .bind(export.status.as_str())
                .bind(failure.map(|(code, _)| code))
                .bind(failure.map(|(_, message)| message))
                .execute(&self.pool)
                .await?
                .rows_affected();
        }
        Ok(settled)
    }
}

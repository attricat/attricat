//! Holding new uploads for a malware scan.
//!
//! While a scanner is configured ([`AttricatRepository::with_upload_scanning`]),
//! a new upload is stored as [`FileStatus::Scanning`] with one
//! [`FileJobKind::MalwareScan`] job and nothing else. Until the file worker
//! records it clean, nothing reads its bytes ([`AttricatRepository::file_object`]),
//! renders or extracts it (no processing job exists yet), or attaches it
//! ([`ensure_files_scanned`]). A clean file then gets the processing jobs
//! every upload gets without scanning; an infected one becomes
//! [`FileStatus::Infected`], is audited, and loses its objects.

use super::*;
use sqlx::PgConnection;

/// The audit action recorded when the scanner finds an upload infected.
const MALWARE_DETECTED_ACTION: &str = "file.malware_detected";
/// `files.processing_error` of an infected file.
const MALWARE_DETECTED_ERROR: &str = "malware detected";

/// The lease a running scan job holds, rechecked when its outcome commits so
/// a job that lost its lease records nothing.
#[derive(Clone, Copy, Debug)]
pub struct FileScanFence {
    pub job_id: Uuid,
    pub lease_token: Uuid,
}

/// The file a scan job checks.
#[derive(Clone, Debug)]
pub struct FileScanTarget {
    pub object_key: String,
    pub status: FileStatus,
}

/// What the scanner found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MalwareScanOutcome {
    Clean,
    Infected {
        /// The scanner's name for what it found.
        signature: String,
        /// Which scanner found it, such as `clamd`.
        scanner: String,
    },
}

/// Queues one job of `kind` for the file.
async fn queue_file_job(
    connection: &mut PgConnection,
    workspace_id: Uuid,
    file_id: Uuid,
    kind: FileJobKind,
) -> Result<(), RepositoryError> {
    sqlx::query("INSERT INTO file_processing_jobs (id, workspace_id, file_id, kind, status) VALUES ($1,$2,$3,$4,$5)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(file_id)
        .bind(kind.as_str())
        .bind(FileJobStatus::Queued.as_str())
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Queues what every usable upload needs: its metadata job, which renders
/// image variants and marks the file ready, and text extraction for a
/// document.
pub(in crate::repository) async fn queue_file_processing(
    connection: &mut PgConnection,
    workspace_id: Uuid,
    file_id: Uuid,
    mime_type: &str,
) -> Result<(), RepositoryError> {
    queue_file_job(connection, workspace_id, file_id, FileJobKind::Metadata).await?;
    if is_text_extraction_mime(mime_type) {
        queue_file_job(
            connection,
            workspace_id,
            file_id,
            FileJobKind::TextExtraction,
        )
        .await?;
    }
    Ok(())
}

/// Queues the malware scan of a new upload, the only job it has until the
/// scan finds it clean.
pub(in crate::repository) async fn queue_malware_scan(
    connection: &mut PgConnection,
    workspace_id: Uuid,
    file_id: Uuid,
) -> Result<(), RepositoryError> {
    queue_file_job(connection, workspace_id, file_id, FileJobKind::MalwareScan).await
}

/// Refuses to let any of `file_ids` be attached or read while it waits for
/// its scan or after the scanner found it infected. Callers check that the
/// files are theirs to use first, so the error never names another
/// workspace's or person's file.
pub(in crate::repository) async fn ensure_files_scanned(
    connection: &mut PgConnection,
    workspace_id: Uuid,
    file_ids: &[Uuid],
) -> Result<(), RepositoryError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    let held: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status FROM files WHERE workspace_id = $1 AND id = ANY($2) AND status = ANY($3) ORDER BY status = $4 DESC, id LIMIT 1",
    )
    .bind(workspace_id)
    .bind(file_ids)
    .bind([FileStatus::Scanning.as_str(), FileStatus::Infected.as_str()])
    .bind(FileStatus::Infected.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    match held {
        None => Ok(()),
        Some((file_id, status)) => Err(unscanned_file_error(file_id, stored_code(status)?)
            .unwrap_or(RepositoryError::NotFound("file"))),
    }
}

/// The error for using a file in `status`, when that status holds it back.
pub(in crate::repository) fn unscanned_file_error(
    file_id: Uuid,
    status: FileStatus,
) -> Option<RepositoryError> {
    match status {
        FileStatus::Scanning => Some(RepositoryError::FileScanPending { file_id }),
        FileStatus::Infected => Some(RepositoryError::FileInfected { file_id }),
        _ => None,
    }
}

impl SystemRepository {
    /// The file a scan job checks, or `None` when it was deleted.
    pub async fn malware_scan_target(
        &self,
        workspace_id: Uuid,
        file_id: Uuid,
    ) -> Result<Option<FileScanTarget>, RepositoryError> {
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT original_key, status FROM files WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
        )
        .bind(file_id)
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(object_key, status)| {
            Ok(FileScanTarget {
                object_key,
                status: stored_code(status)?,
            })
        })
        .transpose()
    }

    /// Records a scan's outcome for a file still waiting for it, while
    /// `fence` still holds the job's lease. A clean file is released: it gets
    /// its processing jobs (an extension input, which needs none, becomes
    /// ready at once), and any claim window restarts, so time spent waiting
    /// for the scanner does not use up the time its uploader had to attach
    /// it. An infected file is marked [`FileStatus::Infected`] and audited.
    /// Returns `false` when nothing was recorded because the lease was lost
    /// or the file no longer waits.
    pub async fn record_malware_scan(
        &self,
        fence: FileScanFence,
        workspace_id: Uuid,
        file_id: Uuid,
        outcome: &MalwareScanOutcome,
    ) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let leased: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM file_processing_jobs WHERE id = $1 AND workspace_id = $4 AND status = $2 AND lease_token = $3 FOR UPDATE)",
        )
        .bind(fence.job_id)
        .bind(FileJobStatus::Running.as_str())
        .bind(fence.lease_token)
        .bind(workspace_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !leased {
            return Ok(false);
        }
        // Locking the file serializes this with reconciliation, which locks
        // files before marking them deleted.
        let file: Option<ScanningFile> = sqlx::query_as(
            "SELECT display_filename, mime_type, byte_size, sha256, extension_input_user_id, COALESCE(staged_upload_user_id, conversation_upload_user_id, extension_input_user_id) AS uploaded_by FROM files WHERE id = $1 AND workspace_id = $2 AND status = $3 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(file_id)
        .bind(workspace_id)
        .bind(FileStatus::Scanning.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(file) = file else {
            return Ok(false);
        };
        match outcome {
            MalwareScanOutcome::Clean => {
                let status = if file.extension_input_user_id.is_some() {
                    FileStatus::Ready
                } else {
                    queue_file_processing(&mut transaction, workspace_id, file_id, &file.mime_type)
                        .await?;
                    FileStatus::Queued
                };
                sqlx::query(
                    "UPDATE files SET status = $3, attachment_expires_at = CASE WHEN attachment_expires_at IS NULL THEN NULL ELSE GREATEST(attachment_expires_at, now() + (attachment_expires_at - created_at)) END, updated_at = now() WHERE id = $1 AND workspace_id = $2",
                )
                .bind(file_id)
                .bind(workspace_id)
                .bind(status.as_str())
                .execute(&mut *transaction)
                .await?;
                transaction.commit().await?;
            }
            MalwareScanOutcome::Infected { signature, scanner } => {
                sqlx::query(
                    "UPDATE files SET status = $3, processing_error = $4, updated_at = now() WHERE id = $1 AND workspace_id = $2",
                )
                .bind(file_id)
                .bind(workspace_id)
                .bind(FileStatus::Infected.as_str())
                .bind(MALWARE_DETECTED_ERROR)
                .execute(&mut *transaction)
                .await?;
                self.for_workspace(workspace_id)
                    .with_workspace_audit_action(
                        MALWARE_DETECTED_ACTION,
                        serde_json::json!({ "type": "file", "id": file_id }),
                        serde_json::json!({
                            "signature": signature,
                            "scanner": scanner,
                            "filename": file.display_filename,
                            "mime_type": file.mime_type,
                            "byte_size": file.byte_size,
                            "sha256": file.sha256,
                            "uploaded_by": file.uploaded_by,
                        }),
                    )
                    .commit_mutation(transaction)
                    .await?;
            }
        }
        Ok(true)
    }

    /// The stored objects of an infected file, original first: what its scan
    /// job deletes. Empty unless the file is infected.
    pub async fn infected_file_objects(
        &self,
        workspace_id: Uuid,
        file_id: Uuid,
    ) -> Result<Vec<String>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT object_key FROM (SELECT f.original_key AS object_key, 0 AS position FROM files f WHERE f.id = $1 AND f.workspace_id = $2 AND f.status = $3 UNION ALL SELECT v.object_key, 1 FROM file_variants v JOIN files f ON f.id = v.file_id AND f.workspace_id = v.workspace_id WHERE f.id = $1 AND f.workspace_id = $2 AND f.status = $3) objects ORDER BY position, object_key",
        )
        .bind(file_id)
        .bind(workspace_id)
        .bind(FileStatus::Infected.as_str())
        .fetch_all(&self.pool)
        .await?)
    }
}

#[derive(sqlx::FromRow)]
struct ScanningFile {
    display_filename: String,
    mime_type: String,
    byte_size: i64,
    sha256: String,
    extension_input_user_id: Option<Uuid>,
    uploaded_by: Option<Uuid>,
}

//! Shared-task handler for full workspace exports.
//!
//! Delivery, retries, heartbeats, expiry recovery, and shutdown are owned by
//! `task_worker`; every part the export uploads commits its progress fenced
//! by the task lease, so a retry continues after the last part. Exports also
//! run while the operator has the workspace suspended
//! (`TaskKind::RUN_WHILE_SUSPENDED`).

use std::sync::Arc;

use crate::{
    repository::{
        ClaimedTask, RepositoryError, SystemRepository, WorkspaceExportLimits, WorkspaceExportRun,
        workspace_export_task_id,
    },
    storage::ObjectStore,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};
use async_trait::async_trait;
use chrono::Utc;

/// The error code a failed export task records.
const TASK_ERROR_CODE: &str = "workspace_export";

pub struct WorkspaceExportTaskHandler {
    repository: SystemRepository,
    store: Arc<dyn ObjectStore>,
    limits: WorkspaceExportLimits,
}

impl WorkspaceExportTaskHandler {
    pub fn new(
        repository: impl Into<SystemRepository>,
        store: Arc<dyn ObjectStore>,
        limits: WorkspaceExportLimits,
    ) -> Self {
        Self {
            repository: repository.into(),
            store,
            limits,
        }
    }
}

#[async_trait]
impl TaskHandler for WorkspaceExportTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::WorkspaceExportV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let export_id =
            workspace_export_task_id(&task.payload).ok_or_else(|| TaskHandlerError {
                code: "invalid_payload",
                message: "workspace export task payload has no valid export_id".to_owned(),
            })?;
        if export_id != task.subject_id {
            return Err(TaskHandlerError {
                code: "subject_mismatch",
                message: "workspace export task subject does not match payload".to_owned(),
            });
        }
        let run = self
            .repository
            .for_workspace(task.workspace_id)
            .for_task(&task)
            .run_workspace_export_task(self.store.as_ref(), export_id, self.limits)
            .await
            .map_err(task_error)?;
        Ok(match run {
            WorkspaceExportRun::Completed | WorkspaceExportRun::Settled => TaskOutcome::Complete,
            // Other work gets the worker between slices of a long export.
            WorkspaceExportRun::Paused => TaskOutcome::Reschedule { at: Utc::now() },
        })
    }

    /// Keeps the export in step when the queue's failure budget runs out.
    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        _message: &str,
    ) -> Result<bool, TaskHandlerError> {
        self.repository
            .for_workspace(task.workspace_id)
            .for_task(task)
            .dead_letter_workspace_export(task.subject_id)
            .await
            .map_err(task_error)?;
        Ok(false)
    }
}

fn task_error(error: RepositoryError) -> TaskHandlerError {
    TaskHandlerError {
        code: TASK_ERROR_CODE,
        message: error.to_string(),
    }
}

//! Shared-task handler for CSV import previews and imports.
//!
//! Delivery, retries, heartbeats, expiry recovery, and shutdown are owned by
//! `task_worker`; each chunk an import commits is fenced by the task lease.

use crate::{
    repository::{ClaimedTask, SystemRepository, record_import_task_id},
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome, payload_subject},
};
use async_trait::async_trait;

/// The error code a failed import task records.
const TASK_ERROR_CODE: &str = "record_import";

pub struct RecordImportTaskHandler {
    repository: SystemRepository,
}

impl RecordImportTaskHandler {
    pub fn new(repository: impl Into<SystemRepository>) -> Self {
        Self {
            repository: repository.into(),
        }
    }
}

#[async_trait]
impl TaskHandler for RecordImportTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::RecordImportV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let import_id = payload_subject(
            &task,
            record_import_task_id(&task.payload),
            "record import",
            "import_id",
        )?;
        self.repository
            .for_workspace(task.workspace_id)
            .for_task(&task)
            .run_record_import_task(import_id, task.generation)
            .await
            .map(|()| TaskOutcome::Complete)
            .map_err(TaskHandlerError::with_code(TASK_ERROR_CODE))
    }

    /// Keeps the import in step when the queue's failure budget runs out.
    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        _message: &str,
    ) -> Result<bool, TaskHandlerError> {
        self.repository
            .for_workspace(task.workspace_id)
            .for_task(task)
            .dead_letter_record_import(task.subject_id)
            .await
            .map_err(TaskHandlerError::with_code(TASK_ERROR_CODE))?;
        Ok(false)
    }
}

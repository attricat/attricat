//! Shared-task handler that runs reviewed solution-pack installs.

use async_trait::async_trait;
use uuid::Uuid;

use crate::{
    repository::{ClaimedTask, ErrorClass, RepositoryError, SystemRepository},
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};
use attricat_repository::solution_pack_installs::{SolutionPackSources, run_solution_pack_install};

const INSTALL_ERROR_CODE: &str = "solution_pack_install";

pub struct SolutionPackInstallTaskHandler {
    repository: SystemRepository,
    sources: SolutionPackSources,
}

impl SolutionPackInstallTaskHandler {
    pub fn new(repository: impl Into<SystemRepository>, sources: SolutionPackSources) -> Self {
        Self {
            repository: repository.into(),
            sources,
        }
    }

    async fn run(&self, task: &ClaimedTask, install_id: Uuid) -> Result<(), RepositoryError> {
        let repository = self
            .repository
            .for_workspace(task.workspace_id)
            .for_task(task);
        let Some(run) = repository.begin_solution_pack_install(install_id).await? else {
            return Ok(());
        };
        let repository = repository.with_audit_context(run.audit);
        match run_solution_pack_install(&repository, &self.sources, &run.install).await {
            Ok(()) => repository.complete_solution_pack_install(install_id).await,
            Err(error) => {
                let retry = is_transient(&error);
                repository
                    .record_solution_pack_install_failure(install_id, &error, !retry)
                    .await?;
                if retry { Err(error) } else { Ok(()) }
            }
        }
    }
}

/// Whether trying again, without anyone changing anything, may succeed.
fn is_transient(error: &RepositoryError) -> bool {
    matches!(
        error.describe().class,
        ErrorClass::Unavailable | ErrorClass::Internal
    )
}

#[async_trait]
impl TaskHandler for SolutionPackInstallTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::SolutionPackInstallV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        self.run(&task, task.subject_id)
            .await
            .map(|()| TaskOutcome::Complete)
            .map_err(task_error)
    }

    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        message: &str,
    ) -> Result<bool, TaskHandlerError> {
        self.repository
            .for_workspace(task.workspace_id)
            .exhaust_solution_pack_install(task.subject_id, message)
            .await
            .map_err(task_error)?;
        Ok(false)
    }
}

fn task_error(error: RepositoryError) -> TaskHandlerError {
    TaskHandlerError {
        code: INSTALL_ERROR_CODE,
        message: error.to_string(),
    }
}

//! Shared-task handler for durable agent runs.
use attricat_domain::states::AgentRunStatus;
use attricat_extension_runtime::ExtensionRuntime;
use std::sync::Arc;

use crate::{
    agent_provider::OpenAiCompatibleClient,
    agent_runner,
    agents::AgentProviderConfig,
    repository::{ClaimedTask, RepositoryError, SystemRepository},
    storage::ObjectStore,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};

/// Shared-queue handler. Provider work is deliberately terminal on every
/// error: an uncertain provider request is never retried by the task runtime.
pub struct AgentTaskHandler {
    repository: SystemRepository,
    config: AgentProviderConfig,
    object_store: Arc<dyn ObjectStore>,
    /// Runs the commands of extension actions the agent was approved to run.
    extensions: ExtensionRuntime,
}

impl AgentTaskHandler {
    pub fn new(
        repository: impl Into<SystemRepository>,
        config: AgentProviderConfig,
        object_store: Arc<dyn ObjectStore>,
        extensions: ExtensionRuntime,
    ) -> Self {
        Self {
            repository: repository.into(),
            config,
            object_store,
            extensions,
        }
    }
}

#[async_trait::async_trait]
impl TaskHandler for AgentTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::AgentRunV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let repository = self.repository.for_workspace(task.workspace_id);
        let repository = repository.for_task(&task);
        let Some(run) = repository
            .claim_queued_agent_run(task.subject_id)
            .await
            .map_err(|error| TaskHandlerError {
                code: "claim",
                message: error.to_string(),
            })?
        else {
            return Ok(TaskOutcome::Complete);
        };
        // A demo workspace's visitors share accounts, so its agent only reads.
        let demo = repository
            .workspace_controls()
            .await
            .map_err(|error| TaskHandlerError {
                code: "controls",
                message: error.to_string(),
            })?
            .demo;
        let provider = OpenAiCompatibleClient::new(&self.config)
            .map_err(|error| TaskHandlerError {
                code: "provider",
                message: error.to_string(),
            })?
            .read_only_if(demo);
        let result = tokio::time::timeout(self.config.run_timeout, async {
            match repository.decided_agent_tool_calls(task.subject_id).await {
                Ok(calls) if calls.is_empty() => {
                    agent_runner::run_claimed(
                        &repository,
                        &provider,
                        &self.object_store,
                        task.subject_id,
                        run.conversation_id,
                    )
                    .await
                }
                Ok(_) => {
                    agent_runner::resume_claimed(
                        &repository,
                        &provider,
                        &self.object_store,
                        &self.extensions,
                        task.subject_id,
                    )
                    .await
                }
                Err(error) => Err(error.into()),
            }
        })
        .await;
        match result {
            Ok(Ok(())) => Ok(TaskOutcome::Complete),
            Ok(Err(error)) => {
                repository
                    .transition_agent_run(
                        task.subject_id,
                        AgentRunStatus::Failed,
                        Some("runner_error"),
                        Some(&error.to_string()),
                    )
                    .await
                    .map_err(|error| TaskHandlerError {
                        code: "transition",
                        message: error.to_string(),
                    })?;
                Ok(TaskOutcome::Complete)
            }
            Err(_) => {
                agent_runner::fail_run(
                    &repository,
                    task.subject_id,
                    "run_timeout",
                    "agent run exceeded configured timeout",
                )
                .await
                .map_err(|error| TaskHandlerError {
                    code: "timeout",
                    message: error.to_string(),
                })?;
                Ok(TaskOutcome::Complete)
            }
        }
    }

    /// A run the worker gives up on must not keep showing as running.
    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        message: &str,
    ) -> Result<bool, TaskHandlerError> {
        let repository = self
            .repository
            .for_workspace(task.workspace_id)
            .for_task(task);
        // Claiming fails a run left running, and only a queued run comes back.
        let settled = async {
            if repository
                .claim_queued_agent_run(task.subject_id)
                .await?
                .is_some()
            {
                agent_runner::fail_run(&repository, task.subject_id, "runner_error", message)
                    .await?;
            }
            Ok::<(), RepositoryError>(())
        };
        match settled.await {
            Err(error @ RepositoryError::Database(_)) => Err(TaskHandlerError {
                code: "transition",
                message: error.to_string(),
            }),
            // Otherwise the run has ended; only the envelope remains.
            _ => Ok(false),
        }
    }

    async fn on_lease_lost(&self, _: ClaimedTask) {
        // The stale handler must not write lifecycle state after its token is
        // lost. The next fenced claimant terminalizes an uncertain run.
    }
}

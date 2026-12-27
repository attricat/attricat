//! Workflow intake and schedule advancement are producers. Execution is owned
//! exclusively by the shared task worker after the workflow task cutover.
use crate::coordinator::{DISCOVERY_ERROR_BACKOFF, IDLE_POLL, STANDBY_POLL};
use crate::preparation_backoff::PreparationBackoff;
use crate::repository::CoordinatorLeadership;
use crate::{
    domain_events::{ALL_EVENT_TYPES_V1, DomainEvent},
    event_dispatcher::{EventHandler, EventHandlerCommandContext},
    repository::{
        AttricatRepository, CAUSAL_DEPTH_METADATA_KEY, ClaimedTask, MAX_WORKFLOW_CAUSAL_DEPTH,
        SystemRepository,
    },
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};
use async_trait::async_trait;
use attricat_domain::states::RunStatus;
use attricat_repository::round_trips::measure;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::watch;
use uuid::Uuid;

/// The task error code of a failed workflow run.
const TASK_ERROR_CODE: &str = "workflow_run";

pub(crate) struct WorkflowIntakeHandler;
#[async_trait]
impl EventHandler for WorkflowIntakeHandler {
    fn name(&self) -> &'static str {
        attricat_events::WORKFLOWS_EVENT_CONSUMER
    }
    fn event_types(&self) -> &'static [&'static str] {
        ALL_EVENT_TYPES_V1
    }
    async fn handle(
        &self,
        event: DomainEvent,
        context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        context.repository().fan_out_workflow_runs(&event).await?;
        Ok(())
    }
}

pub fn add_to_registry(
    registry: crate::event_dispatcher::EventHandlerRegistry,
) -> crate::event_dispatcher::EventHandlerRegistry {
    registry
        .with_handler(Arc::new(WorkflowIntakeHandler))
        .expect("workflow handler name is unique")
}

pub(crate) struct WorkflowTaskHandler {
    repository: SystemRepository,
}

pub fn task_handler(repository: impl Into<SystemRepository>) -> Arc<dyn TaskHandler> {
    Arc::new(WorkflowTaskHandler {
        repository: repository.into(),
    })
}

#[async_trait]
impl TaskHandler for WorkflowTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::WorkflowRunV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let scoped = self.repository.for_workspace(task.workspace_id);
        let run = match scoped.workflow_run_for_task(&task).await {
            Ok(run) => run,
            Err(error) => return fail_workflow_run(&scoped, &task, error.to_string()).await,
        };
        // A crash after the token-fenced domain completion but before generic
        // acknowledgement is replay-safe: no action is re-executed.
        if run.run.status == RunStatus::DeadLetter {
            // Repair an older split terminal transition by terminalizing the
            // reclaimed envelope, never by incorrectly acknowledging it.
            scoped
                .dead_letter_task(
                    &task,
                    TASK_ERROR_CODE,
                    "workflow run is already dead-lettered",
                )
                .await
                .map_err(|error| {
                    TaskHandlerError::with_code(TASK_ERROR_CODE)(
                        crate::repository::RepositoryError::from(error),
                    )
                })?;
            return Ok(TaskOutcome::DeadLettered);
        }
        if matches!(run.run.status, RunStatus::Completed | RunStatus::Cancelled) {
            return Ok(TaskOutcome::Complete);
        }
        match execute(&scoped, &run, &task).await {
            Ok(()) => match scoped.complete_workflow_run_task(&task).await {
                Ok(()) => Ok(TaskOutcome::Complete),
                Err(error) => fail_workflow_run(&scoped, &task, error.to_string()).await,
            },
            Err(error) => fail_workflow_run(&scoped, &task, error.to_string()).await,
        }
    }

    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        message: &str,
    ) -> Result<bool, TaskHandlerError> {
        match self
            .repository
            .for_workspace(task.workspace_id)
            .dead_letter_workflow_run_task(
                task,
                &crate::repository::bounded_task_error_message(message),
            )
            .await
        {
            Ok(()) => Ok(true),
            Err(error @ crate::repository::RepositoryError::Database(_)) => {
                Err(TaskHandlerError::with_code(TASK_ERROR_CODE)(error))
            }
            // The run has already ended; only the envelope remains.
            Err(_) => Ok(false),
        }
    }
}

async fn fail_workflow_run(
    scoped: &AttricatRepository,
    task: &ClaimedTask,
    message: String,
) -> Result<TaskOutcome, TaskHandlerError> {
    if task.failures + 1 >= task.max_failures {
        scoped
            .dead_letter_workflow_run_task(
                task,
                &crate::repository::bounded_task_error_message(&message),
            )
            .await
            .map_err(TaskHandlerError::with_code(TASK_ERROR_CODE))?;
        Ok(TaskOutcome::DeadLettered)
    } else {
        // The generic task worker owns retries before the failure budget is
        // exhausted; the workflow run remains pending and replayable.
        Err(TaskHandlerError {
            code: TASK_ERROR_CODE,
            message,
        })
    }
}

/// How often a workflow coordinator makes a full schedule pass per workspace.
const FULL_SCHEDULE_PASS: Duration = Duration::from_secs(10 * 60);

/// The only workflow schedule coordinator. It never claims workflow runs;
/// task-worker instances are the sole execution claimers.
pub fn start_schedule_coordinator(
    repository: SystemRepository,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Workspaces this coordinator has prepared, with the last full pass.
        let mut prepared: HashMap<Uuid, Instant> = HashMap::new();
        let mut backoff = PreparationBackoff::default();
        // Only one replica runs schedules; the others stand by.
        let mut leadership = CoordinatorLeadership::new("workflow_schedule");
        loop {
            if !leadership.is_leader(&repository).await {
                tokio::select! { _ = tokio::time::sleep(STANDBY_POLL) => continue, _ = shutdown.changed() => return }
            }
            let delay = measure("worker:workflow_schedule", async {
                let (workspaces, delay) = match repository.polled_workspace_ids().await {
                    Ok(workspaces) => {
                        let workspaces = workspaces.as_ref().clone();
                        metrics::gauge!("attricat_schedule_coordinator_healthy", "kind" => "workflow")
                            .set(1.0);
                        (workspaces, IDLE_POLL)
                    }
                    Err(error) => {
                        metrics::gauge!("attricat_schedule_coordinator_healthy", "kind" => "workflow")
                            .set(0.0);
                        tracing::warn!(%error, "workflow scheduler cannot discover workspaces");
                        (Vec::new(), DISCOVERY_ERROR_BACKOFF)
                    }
                };
                // One statement finds every workspace with a due cursor, so
                // an idle tick does not grow with the number of workspaces.
                let due = if workspaces.is_empty() {
                    HashSet::new()
                } else {
                    repository
                        .workspaces_with_due_workflow_schedules()
                        .await
                        .unwrap_or_else(|error| {
                            tracing::error!(%error, "workflow schedule poll failed");
                            HashSet::new()
                        })
                };
                for workspace in workspaces {
                    let scoped = repository.for_workspace(workspace);
                        // A full pass schedules every workflow of a
                        // workspace; between them an idle tick only checks
                        // whether any schedule cursor is due.
                        // A workspace counts as prepared, and a full pass
                        // as done, only once it succeeds; a failure is
                        // retried after a per-workspace backoff, during
                        // which a prepared workspace still runs due
                        // schedules and an unprepared one is skipped.
                        let last_full = prepared.get(&workspace).copied();
                        let retry_ready = backoff.ready(workspace, Instant::now());
                        if last_full.is_none() && !retry_ready {
                            continue;
                        }
                        // A full pass also creates cursors for schedules
                        // enabled before cursors were created on enable.
                        let full = retry_ready
                            && last_full.is_none_or(|last| last.elapsed() >= FULL_SCHEDULE_PASS);
                        let result = if full || due.contains(&workspace) {
                            scoped.schedule_workflow_runs().await.map(drop)
                        } else {
                            Ok(())
                        };
                        if let Err(error) = &result {
                            tracing::error!(%error, "workflow schedule poll failed");
                        }
                        if full {
                            if result.is_ok() {
                                backoff.succeeded(workspace);
                                prepared.insert(workspace, Instant::now());
                            } else {
                                backoff.failed(workspace, Instant::now());
                            }
                        }
                }
                delay
            })
            .await;
            tokio::select! { _ = tokio::time::sleep(delay) => {}, _ = shutdown.changed() => return }
        }
    })
}

async fn execute(
    repository: &AttricatRepository,
    run: &crate::repository::ClaimedWorkflowRun,
    task: &ClaimedTask,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let event: DomainEvent = serde::Deserialize::deserialize(&run.trigger_event)?;
    if event.aggregate_kind != "record"
        || (run.run.source == "event" && event.source_name.starts_with("workflow:"))
        || (run.run.source == "event" && causal_depth(&event) >= MAX_WORKFLOW_CAUSAL_DEPTH)
        || i64::from(run.run.causal_depth) >= MAX_WORKFLOW_CAUSAL_DEPTH
    {
        return Ok(());
    }
    let plan: attricat_workflow::CompiledWorkflow =
        serde::Deserialize::deserialize(&run.compiled_plan)?;
    let worker = repository
        .for_event_handler(&event, &format!("workflow:{}", run.run.workflow_id))
        .for_task(task);
    for (index, action) in plan.actions.iter().enumerate() {
        let action_worker = worker.for_workflow_run(
            run.run.workflow_id,
            run.run.workflow_version,
            run.run.id,
            index,
        );
        match action_worker
            .execute_workflow_action(run, index as i32, action, &event)
            .await?
        {
            crate::repository::WorkflowActionResult::Executed
            | crate::repository::WorkflowActionResult::AlreadyCompleted => {}
            crate::repository::WorkflowActionResult::Cancelled => return Ok(()),
        }
    }
    Ok(())
}

fn causal_depth(event: &DomainEvent) -> i64 {
    event
        .metadata
        .get(CAUSAL_DEPTH_METADATA_KEY)
        .and_then(Value::as_i64)
        .filter(|depth| (0..=MAX_WORKFLOW_CAUSAL_DEPTH).contains(depth))
        .unwrap_or(0)
}

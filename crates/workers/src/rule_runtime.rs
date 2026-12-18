//! Rule intake and schedule advancement are producers. Evaluation is owned by
//! the shared task worker after the rule task cutover.
use crate::coordinator::{DISCOVERY_ERROR_BACKOFF, IDLE_POLL, STANDBY_POLL};
use crate::preparation_backoff::PreparationBackoff;
use crate::repository::CoordinatorLeadership;
use crate::{
    domain_events::{ALL_EVENT_TYPES_V1, DomainEvent},
    event_dispatcher::{EventHandler, EventHandlerCommandContext},
    repository::{
        AttricatRepository, ClaimedRuleRun, RepositoryError, RuleCandidateResult, SystemRepository,
    },
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};
use async_trait::async_trait;
use attricat_repository::round_trips::measure;
use chrono::Utc;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Instant,
};
use tokio::sync::watch;
use uuid::Uuid;

const PAGE_SIZE: i64 = attricat_rules::MAX_PAGE_SIZE as i64;
/// The task error code of a failed rule run.
const TASK_ERROR_CODE: &str = "rule_run";

pub(crate) struct RuleIntakeHandler;
#[async_trait]
impl EventHandler for RuleIntakeHandler {
    fn name(&self) -> &'static str {
        attricat_events::RULES_EVENT_CONSUMER
    }

    fn event_types(&self) -> &'static [&'static str] {
        ALL_EVENT_TYPES_V1
    }

    async fn handle(
        &self,
        event: DomainEvent,
        context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        context.repository().fan_out_rule_runs(&event).await?;
        Ok(())
    }
}

pub fn add_to_registry(
    registry: crate::event_dispatcher::EventHandlerRegistry,
) -> crate::event_dispatcher::EventHandlerRegistry {
    registry
        .with_handler(Arc::new(RuleIntakeHandler))
        .expect("rule handler name is unique")
}

pub(crate) struct RuleTaskHandler {
    repository: SystemRepository,
}

pub fn task_handler(repository: impl Into<SystemRepository>) -> Arc<dyn TaskHandler> {
    Arc::new(RuleTaskHandler {
        repository: repository.into(),
    })
}

#[async_trait]
impl TaskHandler for RuleTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::RuleRunV1
    }

    async fn handle(
        &self,
        task: crate::repository::ClaimedTask,
    ) -> Result<TaskOutcome, TaskHandlerError> {
        let scoped = self.repository.for_workspace(task.workspace_id);
        let run = match scoped.begin_rule_run_task(&task).await {
            Ok(run) => run,
            Err(error) => return fail_rule_run(&scoped, &task, error).await,
        };
        let Some(run) = run else {
            // A legacy split terminal transition is repaired by dead-lettering
            // the reclaimed generic envelope, never by acknowledging it.
            if scoped
                .rule_run_is_dead_letter_for_task(&task)
                .await
                .map_err(TaskHandlerError::with_code(TASK_ERROR_CODE))?
            {
                scoped
                    .dead_letter_task(&task, TASK_ERROR_CODE, "rule run is already dead-lettered")
                    .await
                    .map_err(|error| {
                        TaskHandlerError::with_code(TASK_ERROR_CODE)(
                            crate::repository::RepositoryError::from(error),
                        )
                    })?;
                return Ok(TaskOutcome::DeadLettered);
            }
            return Ok(TaskOutcome::Complete);
        };
        match evaluate_page(&scoped, &run).await {
            Ok(page) => match scoped
                .checkpoint_rule_page_task(
                    &task,
                    &run,
                    page.results,
                    page.next_cursor,
                    page.done,
                    page.truncated,
                )
                .await
            {
                Ok(outcome) if outcome => Ok(TaskOutcome::Complete),
                Ok(_) => {
                    // Yield after every page. The shared queue keeps this from
                    // monopolising a worker or consuming a failure budget.
                    Ok(TaskOutcome::Reschedule { at: Utc::now() })
                }
                Err(error) => fail_rule_run(&scoped, &task, error).await,
            },
            Err(error) => fail_rule_run(&scoped, &task, error).await,
        }
    }

    async fn on_exhausted(
        &self,
        task: &crate::repository::ClaimedTask,
        message: &str,
    ) -> Result<bool, TaskHandlerError> {
        match self
            .repository
            .for_workspace(task.workspace_id)
            .fail_rule_run_task(
                task,
                &crate::repository::bounded_task_error_message(message),
            )
            .await
        {
            Ok(terminal) => Ok(terminal),
            Err(error @ RepositoryError::Database(_)) => {
                Err(TaskHandlerError::with_code(TASK_ERROR_CODE)(error))
            }
            // The run has already ended; only the envelope remains.
            Err(_) => Ok(false),
        }
    }
}

async fn fail_rule_run(
    scoped: &AttricatRepository,
    task: &crate::repository::ClaimedTask,
    error: RepositoryError,
) -> Result<TaskOutcome, TaskHandlerError> {
    let message = crate::repository::bounded_task_error_message(&error.to_string());
    if scoped
        .fail_rule_run_task(task, &message)
        .await
        .map_err(TaskHandlerError::with_code(TASK_ERROR_CODE))?
    {
        Ok(TaskOutcome::DeadLettered)
    } else {
        // The generic task worker owns retries before the failure budget is
        // exhausted. The repository has returned the run to pending first.
        Err(TaskHandlerError {
            code: TASK_ERROR_CODE,
            message,
        })
    }
}

/// One evaluated candidate page.
struct EvaluatedPage {
    results: Vec<RuleCandidateResult>,
    next_cursor: Option<Uuid>,
    done: bool,
    /// The run stopped at the candidate cap while candidates remained.
    truncated: bool,
}

async fn evaluate_page(
    repo: &AttricatRepository,
    run: &ClaimedRuleRun,
) -> Result<EvaluatedPage, RepositoryError> {
    let compiled: attricat_rules::CompiledRule =
        serde::Deserialize::deserialize(&run.compiled_plan)
            .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))?;
    // Only a dry run stops at the cap. Editing or re-enabling a rule resolves its
    // findings and relies on a full run to restore them for every record, and
    // this worker yields the queue after each page anyway.
    let candidate_limit = if run.dry_run {
        attricat_rules::MAX_CANDIDATES_PER_RUN as i64
    } else {
        i64::MAX
    };
    let remaining = (candidate_limit - run.candidates_evaluated).max(0);
    if remaining == 0 {
        let truncated = run.scope_record_id.is_none()
            && candidates_remain(repo, run, run.candidate_cursor).await?;
        return Ok(EvaluatedPage {
            results: Vec::new(),
            next_cursor: run.candidate_cursor,
            done: true,
            truncated,
        });
    }
    let page_size = PAGE_SIZE.min(remaining);
    let pool = repo.pool_for_runtime();
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM records WHERE workspace_id=$1 AND blueprint_id=$2 AND deleted_at IS NULL AND ($3::uuid IS NULL OR id>$3) AND ($4::uuid IS NULL OR id=$4) ORDER BY id LIMIT $5",
    )
    .bind(repo.workspace_id())
    .bind(run.blueprint_id)
    .bind(run.candidate_cursor)
    .bind(run.scope_record_id)
    .bind(page_size)
    .fetch_all(&pool)
    .await?;
    let results = repo
        .evaluate_rule_candidates(run.blueprint_id, run.context_id, &compiled, &candidates)
        .await?;
    let exhausted = candidates.len() < page_size as usize || run.scope_record_id.is_some();
    let capped = run.candidates_evaluated + candidates.len() as i64 >= candidate_limit;
    let next_cursor = candidates.last().copied();
    // A run that reaches the cap with a full page may have missed candidates;
    // an enforcing rule cannot be enabled on such a dry run.
    let truncated = !exhausted && capped && candidates_remain(repo, run, next_cursor).await?;
    Ok(EvaluatedPage {
        results,
        next_cursor,
        done: exhausted || capped,
        truncated,
    })
}

/// Whether the run's blueprint has live candidates after `cursor`.
async fn candidates_remain(
    repo: &AttricatRepository,
    run: &ClaimedRuleRun,
    cursor: Option<Uuid>,
) -> Result<bool, RepositoryError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND blueprint_id=$2 AND deleted_at IS NULL AND ($3::uuid IS NULL OR id>$3))",
    )
    .bind(repo.workspace_id())
    .bind(run.blueprint_id)
    .bind(cursor)
    .fetch_one(&repo.pool_for_runtime())
    .await?)
}

/// The only rule schedule coordinator. It never claims rule runs; task-worker
/// instances are the sole execution claimers.
pub fn start_schedule_coordinator(
    repository: SystemRepository,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Workspaces this coordinator has prepared, with the last full pass.
        let mut prepared: HashMap<Uuid, Instant> = HashMap::new();
        let mut backoff = PreparationBackoff::default();
        // Only one replica runs schedules; the others stand by.
        let mut leadership = CoordinatorLeadership::new("rule_schedule");
        loop {
            if !leadership.is_leader(&repository).await {
                tokio::select! { _ = tokio::time::sleep(STANDBY_POLL) => continue, _ = shutdown.changed() => return }
            }
            let delay = measure("worker:rule_schedule", async {
                let (workspaces, delay) = match repository.polled_workspace_ids().await {
                    Ok(workspaces) => {
                        let workspaces = workspaces.as_ref().clone();
                        metrics::gauge!("attricat_schedule_coordinator_healthy", "kind" => "rule")
                            .set(1.0);
                        (workspaces, IDLE_POLL)
                    }
                    Err(error) => {
                        metrics::gauge!("attricat_schedule_coordinator_healthy", "kind" => "rule")
                            .set(0.0);
                        tracing::warn!(%error, "rule scheduler cannot discover workspaces");
                        (Vec::new(), DISCOVERY_ERROR_BACKOFF)
                    }
                };
                // One statement finds every workspace with a due cursor, so
                // an idle tick does not grow with the number of workspaces.
                let due = if workspaces.is_empty() {
                    HashSet::new()
                } else {
                    repository
                        .workspaces_with_due_rule_schedules()
                        .await
                        .unwrap_or_else(|error| {
                            tracing::error!(%error, "rule schedule poll failed");
                            HashSet::new()
                        })
                };
                for workspace in workspaces {
                    let scoped = repository.for_workspace(workspace);
                    // The first pass schedules every rule of a workspace;
                    // afterwards a tick runs only workspaces with a due
                    // schedule cursor. A workspace counts as prepared once
                    // that first full pass succeeds; a failure is retried
                    // after a per-workspace backoff.
                    let first = !prepared.contains_key(&workspace);
                    if first && !backoff.ready(workspace, Instant::now()) {
                        continue;
                    }
                    let result = if first || due.contains(&workspace) {
                        scoped.schedule_rule_runs().await.map(drop)
                    } else {
                        Ok(())
                    };
                    if let Err(error) = &result {
                        tracing::error!(%error, "rule schedule poll failed");
                    }
                    if first {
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

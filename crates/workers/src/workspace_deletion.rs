//! Runs the workspace deletions the operator requests. The job, its order
//! and its guarantees are described in the repository's `workspace_deletion`
//! module; this loop only advances whichever deletion is due.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use attricat_domain::states::WorkspaceDeletionPhase;
use attricat_repository::repository::{
    DeletionPlan, RepositoryError, RowStep, SystemRepository, WORKSPACE_DELETION_OBJECT_BATCH,
    WORKSPACE_DELETION_ROW_BATCH, WorkspaceDeletionError, WorkspaceDeletionLease,
};
use attricat_repository::round_trips::measure;
use attricat_storage::ObjectStore;
use chrono::{TimeDelta, Utc};
use tokio::sync::watch;
use uuid::Uuid;

/// How long a step may run before another worker may take the deletion over.
const LEASE: Duration = Duration::from_secs(120);
/// How often an idle worker looks for a deletion.
const IDLE_POLL: Duration = Duration::from_secs(5);
/// How long to wait for work that was running at suspension to end.
const RUNNING_WORK_WAIT: Duration = Duration::from_secs(5);
/// How long to wait after a failed step, such as an object storage outage.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Steps one claim takes before handing the deletion back, so several
/// deletions, and the other replicas, take turns.
const STEPS_PER_CLAIM: usize = 200;
/// How long one claim keeps taking steps before handing the deletion back,
/// well inside [`LEASE`] so the lease cannot run out under a slow claim.
const CLAIM_TIME_BUDGET: Duration = Duration::from_secs(LEASE.as_secs() / 2);

/// The sizes and limits one run uses. Tests shrink them to stop a deletion
/// midway.
#[derive(Clone, Copy, Debug)]
pub struct DeletionRunLimits {
    pub row_batch: i64,
    pub object_batch: i64,
    pub steps: usize,
}

impl Default for DeletionRunLimits {
    fn default() -> Self {
        Self {
            row_batch: WORKSPACE_DELETION_ROW_BATCH,
            object_batch: WORKSPACE_DELETION_OBJECT_BATCH,
            steps: STEPS_PER_CLAIM,
        }
    }
}

/// What one run did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeletionRun {
    /// No deletion was due.
    Idle,
    /// The deletion finished.
    Completed,
    /// The deletion was handed back to continue later: its step budget ran
    /// out, it waits for running work, or a step failed and will be retried.
    Paused,
}

pub fn start(
    repository: SystemRepository,
    store: Arc<dyn ObjectStore>,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let worker_id = format!("workspace-deletion:{}", Uuid::new_v4());
        loop {
            let run = measure(
                "worker:workspace_deletion",
                run_once(
                    &repository,
                    store.as_ref(),
                    &worker_id,
                    DeletionRunLimits::default(),
                ),
            );
            let run = tokio::select! {
                _ = shutdown.changed() => return,
                run = run => run,
            };
            let delay = match run {
                Ok(DeletionRun::Idle) => IDLE_POLL,
                Ok(_) => Duration::ZERO,
                Err(error) => {
                    tracing::warn!(%error, "workspace deletion could not be claimed");
                    IDLE_POLL
                }
            };
            tokio::select! {
                _ = shutdown.changed() => return,
                _ = tokio::time::sleep(delay) => {}
            }
        }
    })
}

/// Claims one due deletion and advances it until it completes, has to wait,
/// or uses up `limits.steps` or [`CLAIM_TIME_BUDGET`].
pub async fn run_once(
    repository: &SystemRepository,
    store: &dyn ObjectStore,
    worker_id: &str,
    limits: DeletionRunLimits,
) -> Result<DeletionRun, RepositoryError> {
    let Some(lease) = repository
        .claim_workspace_deletion(worker_id, LEASE)
        .await?
    else {
        return Ok(DeletionRun::Idle);
    };
    let claimed_at = Instant::now();
    let outcome = match repository.workspace_deletion_plan().await {
        Ok(plan) => advance(repository, store, &lease, &plan, limits, claimed_at).await,
        Err(error) => Err(error),
    };
    let step = match outcome {
        Ok(step) => step,
        Err(RepositoryError::NotFound(_)) => {
            // Another worker took the lease over after this one stalled.
            return Ok(DeletionRun::Paused);
        }
        Err(error) => {
            tracing::warn!(workspace_id = %lease.workspace_id, %error, "workspace deletion step failed; it will be retried");
            Step::Failed(WorkspaceDeletionError::Rows)
        }
    };
    match step {
        Step::Completed => {
            tracing::info!(workspace_id = %lease.workspace_id, "workspace deleted");
            metrics::counter!("attricat_workspace_deletions_total", "outcome" => "completed")
                .increment(1);
            Ok(DeletionRun::Completed)
        }
        Step::Continue => {
            release(repository, &lease, Duration::ZERO, None).await;
            Ok(DeletionRun::Paused)
        }
        Step::Wait => {
            release(repository, &lease, RUNNING_WORK_WAIT, None).await;
            Ok(DeletionRun::Paused)
        }
        Step::Failed(error) => {
            metrics::counter!("attricat_workspace_deletions_total", "outcome" => error.as_str())
                .increment(1);
            release(repository, &lease, RETRY_AFTER, Some(error)).await;
            Ok(DeletionRun::Paused)
        }
    }
}

enum Step {
    Completed,
    /// The step or time budget ran out; carry on at once.
    Continue,
    /// Running work holds a lease; carry on shortly.
    Wait,
    Failed(WorkspaceDeletionError),
}

async fn advance(
    repository: &SystemRepository,
    store: &dyn ObjectStore,
    lease: &WorkspaceDeletionLease,
    plan: &DeletionPlan,
    limits: DeletionRunLimits,
    claimed_at: Instant,
) -> Result<Step, RepositoryError> {
    let mut phase = lease.phase;
    for _ in 0..limits.steps {
        if claimed_at.elapsed() >= CLAIM_TIME_BUDGET {
            return Ok(Step::Continue);
        }
        match phase {
            WorkspaceDeletionPhase::Rows => {
                match repository
                    .delete_workspace_rows_step(lease, plan, limits.row_batch)
                    .await?
                {
                    RowStep::Deleted(_) => {}
                    RowStep::WaitingForRunningWork => return Ok(Step::Wait),
                    RowStep::Finished => phase = WorkspaceDeletionPhase::Objects,
                }
            }
            WorkspaceDeletionPhase::Objects => {
                let keys = repository
                    .workspace_deletion_object_keys(lease, limits.object_batch)
                    .await?;
                let mut deleted = Vec::with_capacity(keys.len());
                let mut failed = false;
                for key in keys {
                    match store.delete(&key).await {
                        Ok(()) => deleted.push(key),
                        Err(error) => {
                            tracing::warn!(workspace_id = %lease.workspace_id, %error, "stored object of a deleted workspace could not be deleted yet");
                            failed = true;
                            break;
                        }
                    }
                }
                if repository
                    .confirm_workspace_deletion_objects(lease, &deleted)
                    .await?
                {
                    return Ok(Step::Completed);
                }
                if failed {
                    return Ok(Step::Failed(WorkspaceDeletionError::ObjectStorage));
                }
            }
            WorkspaceDeletionPhase::Completed => return Ok(Step::Completed),
        }
    }
    Ok(Step::Continue)
}

async fn release(
    repository: &SystemRepository,
    lease: &WorkspaceDeletionLease,
    after: Duration,
    error: Option<WorkspaceDeletionError>,
) {
    let retry_at = Utc::now() + TimeDelta::from_std(after).unwrap_or_default();
    if let Err(release_error) = repository
        .release_workspace_deletion(lease, retry_at, error)
        .await
    {
        // The lease runs out on its own and another claim carries on.
        tracing::warn!(workspace_id = %lease.workspace_id, error = %release_error, "workspace deletion lease could not be handed back");
    }
}

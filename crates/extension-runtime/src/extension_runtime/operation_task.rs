//! Task handler that runs extension operations.

use super::*;

/// Whether an extension keeps export mappings, so a rejection it reports for
/// a record is that record's export status. Other extensions' rejections stay
/// handler outcomes only.
pub(super) fn exports_mappings(installation: &ExtensionRuntimeInstallation) -> bool {
    installation
        .capability_grants
        .contains(EXPORT_MAPPINGS_CAPABILITY)
}

impl ExtensionOperationTaskHandler {
    pub fn new(repository: impl Into<SystemRepository>, runtime: ExtensionRuntime) -> Self {
        Self {
            repository: repository.into(),
            runtime,
        }
    }

    pub(super) async fn fail_for_revoked_initiator(
        &self,
        repository: &AttricatRepository,
        task: &ClaimedTask,
        extension_id: &str,
    ) -> Result<TaskOutcome, TaskHandlerError> {
        repository
            .fail_extension_operation_for_revoked_initiator(task)
            .await
            .map_err(operation_task_error)?;
        counter!(
            "attricat_extension_operations_total",
            "extension" => extension_id.to_owned(),
            "outcome" => "initiator_revoked"
        )
        .increment(1);
        Ok(TaskOutcome::DeadLettered)
    }
}

#[async_trait]
impl TaskHandler for ExtensionOperationTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::ExtensionOperationRunV1
    }

    /// A run left pending or leased behind a dead task would block its schedule
    /// and connector job, and could not be replayed.
    async fn on_exhausted(
        &self,
        task: &ClaimedTask,
        message: &str,
    ) -> Result<bool, TaskHandlerError> {
        self.repository
            .for_workspace(task.workspace_id)
            .dead_letter_extension_operation_task(task, message)
            .await
            .map_err(operation_task_error)
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let repository = self.repository.for_workspace(task.workspace_id);
        let repository = repository.for_task(&task);
        // Abandoned streams are aborted by the workspace coordinator's
        // periodic sweep; a run does not repeat that workspace-wide sweep.
        let Some(run) = repository
            .begin_extension_operation_task(&task)
            .await
            .map_err(operation_task_error)?
        else {
            return Ok(TaskOutcome::Complete);
        };
        counter!(
            "attricat_extension_operations_total",
            "extension" => run.extension_id.clone(),
            "outcome" => "started"
        )
        .increment(1);
        let operation_started = Instant::now();
        let Some(installation) = repository
            .runtime_extension_installation(&run.extension_id, run.installed_release_id)
            .await
            .map_err(operation_task_error)?
        else {
            // Disable, upgrade, grant change, and quarantine never switch an
            // in-flight run to a different release. It remains resumable only
            // when its exact pinned release becomes authorized again.
            if repository
                .cancel_superseded_extension_operation_task(&task)
                .await
                .map_err(operation_task_error)?
            {
                return Ok(TaskOutcome::Complete);
            }
            repository
                .pause_extension_operation_task(&task)
                .await
                .map_err(operation_task_error)?;
            return Ok(TaskOutcome::Reschedule {
                at: chrono::Utc::now() + PAUSED_OPERATION_RECHECK_DELAY,
            });
        };
        // Read under the run's row lock when the batch began.
        let cancellation_requested = run.cancelling;
        // An interactive run acts only while its initiator remains an active
        // member; it never continues under the installer's grants alone. A
        // cancellation the initiator requested is still delivered so the
        // extension can clean up; its host calls recheck access and fail.
        let initiator_revoked = match repository
            .interactive_run_scope(run.id)
            .await
            .map_err(operation_task_error)?
        {
            Some(scope) => !repository
                .interactive_actor_active(scope.actor)
                .await
                .map_err(operation_task_error)?,
            None => false,
        };
        if initiator_revoked && !cancellation_requested {
            return self
                .fail_for_revoked_initiator(&repository, &task, &run.extension_id)
                .await;
        }
        let (deferrable, result) = self
            .runtime
            .invoke_operation_batch(
                &installation,
                repository.clone(),
                &run,
                cancellation_requested,
            )
            .await;
        let batch = match result {
            Ok(batch) => batch,
            Err(_) if initiator_revoked => {
                return self
                    .fail_for_revoked_initiator(&repository, &task, &run.extension_id)
                    .await;
            }
            Err(error) => {
                return self
                    .handle_batch_failure(
                        &repository,
                        &task,
                        &run,
                        deferrable,
                        error,
                        operation_started,
                    )
                    .await;
            }
        };
        // Cancellation may arrive while a batch runs. The database never
        // terminalizes a requested cancellation until this callback succeeds
        // and this task lease records delivery. If it races the checkpoint,
        // the run stays pending and a later lease invokes `cancel`.
        let cancellation_delivered = if cancellation_requested {
            true
        } else {
            repository
                .extension_operation_cancellation_requested(&task)
                .await
                .map_err(operation_task_error)?
        };
        if cancellation_delivered {
            if !cancellation_requested {
                self.runtime
                    .invoke_operation_batch(&installation, repository.clone(), &run, true)
                    .await
                    .1
                    .map_err(operation_task_error)?;
            }
            repository
                .mark_extension_operation_cancellation_delivered(&task)
                .await
                .map_err(operation_task_error)?;
        }
        // A deferred batch resumes later; cancellation resumes at once.
        let resume_at = batch
            .resume_after
            .filter(|_| !cancellation_delivered)
            .and_then(|delay| chrono::TimeDelta::from_std(delay).ok())
            .map(|delay| chrono::Utc::now() + delay);
        let terminal = repository
            .checkpoint_extension_operation_task_until(
                &task,
                &run,
                batch.checkpoint,
                batch.progress,
                batch.done,
                resume_at,
            )
            .await
            .map_err(operation_task_error)?;
        let outcome = if terminal {
            "completed"
        } else if resume_at.is_some() {
            "deferred"
        } else {
            "rescheduled"
        };
        counter!(
            "attricat_extension_operations_total",
            "extension" => run.extension_id.clone(),
            "outcome" => outcome
        )
        .increment(1);
        histogram!(
            "attricat_extension_operation_duration_seconds",
            "extension" => run.extension_id.clone(),
            "outcome" => outcome
        )
        .record(operation_started.elapsed().as_secs_f64());
        if terminal {
            Ok(TaskOutcome::Complete)
        } else {
            Ok(TaskOutcome::Reschedule {
                at: resume_at.unwrap_or_else(chrono::Utc::now),
            })
        }
    }
}

impl ExtensionOperationTaskHandler {
    /// Applies a failed batch: a typed retry re-runs the same batch after a
    /// backoff, a rejection dead-letters the run at once, and anything else
    /// fails it through the envelope's failure budget. Only a 1.1 component's
    /// fault (a trap, invalid output or a typed `fault`) also quarantines its
    /// installation; an error a lifecycle export returns only fails the run.
    pub(super) async fn handle_batch_failure(
        &self,
        repository: &AttricatRepository,
        task: &ClaimedTask,
        run: &ClaimedExtensionOperationRun,
        deferrable: bool,
        error: BatchError,
        operation_started: Instant,
    ) -> Result<TaskOutcome, TaskHandlerError> {
        // A run whose release lost its authorization mid-batch (it was
        // disabled, quarantined or lost a grant) pauses like one that finds
        // it unauthorized before the batch, whatever the batch reported.
        let Some(installation) = repository
            .runtime_extension_installation(&run.extension_id, run.installed_release_id)
            .await
            .map_err(operation_task_error)?
        else {
            repository
                .pause_extension_operation_task(task)
                .await
                .map_err(operation_task_error)?;
            return Ok(TaskOutcome::Reschedule {
                at: chrono::Utc::now() + PAUSED_OPERATION_RECHECK_DELAY,
            });
        };
        let outcome = match error {
            // A retry with an explicit delay is the batch asking to wait,
            // like a deferral, so it does not spend the failure budget until
            // the run has waited `MAX_RETRY_DEFERRALS` times in a row.
            BatchError::Failure(InvocationFailure::Retry { message, after }) => {
                let message = outcomes::retry_diagnostic(&message);
                let delay = after.unwrap_or_else(|| retry_backoff(task.failures.max(0) as u32 + 1));
                let at = chrono::Utc::now()
                    + chrono::TimeDelta::from_std(delay).unwrap_or(chrono::TimeDelta::zero());
                let deferred = after.is_some()
                    && repository
                        .defer_extension_operation_task(
                            task,
                            &message,
                            at,
                            Some(MAX_RETRY_DEFERRALS),
                        )
                        .await
                        .map_err(operation_task_error)?;
                if deferred {
                    "deferred"
                } else {
                    let terminal = repository
                        .retry_extension_operation_task(task, &message, at)
                        .await
                        .map_err(operation_task_error)?;
                    if terminal { "failed" } else { "retrying" }
                }
            }
            BatchError::Failure(InvocationFailure::Rejected(rejection)) => {
                let message = rejection.diagnostic();
                let exports = exports_mappings(&installation);
                let mut recorded = None;
                if let Some(record_id) = rejection.record_id
                    && exports
                {
                    // A run's rejection names no revision. When the run holds
                    // the record's lease, the revision it leased is settled;
                    // otherwise it is chosen below so that a newer result
                    // committed meanwhile is not overwritten.
                    let details = repository
                        .connector_run_details(run.id)
                        .await
                        .map_err(operation_task_error)?;
                    let channel = details.as_ref().and_then(|details| details.channel_id);
                    let revision = repository
                        .record_content_revision_at(record_id, run.created_at, channel)
                        .await
                        .map_err(operation_task_error)?;
                    // A connector run's rejection belongs to the run's
                    // connection unless it names another; any other run's
                    // without one to the default destination.
                    // A connector run writes only its own connection's
                    // mappings, so a rejection naming another is refused.
                    let own_connection = details.map(|details| details.connection);
                    let foreign = matches!(
                        (&own_connection, &rejection.connection),
                        (Some(own), Some(named)) if own.as_deref() != Some(named.as_str())
                    );
                    let connection = match rejection.connection {
                        Some(connection) => Some(connection),
                        None => own_connection.flatten(),
                    };
                    // A run settles only records it may map, like its
                    // mappings calls.
                    recorded = Some(RejectionRecord::Refused);
                    if !foreign
                        && transfer::ensure_run_reaches_record(
                            repository,
                            run.id,
                            record_id,
                            transfer::RunReach::Map,
                        )
                        .await
                        .is_ok()
                    {
                        let mapping = repository
                            .export_mapping_get(
                                &run.extension_id,
                                connection.as_deref(),
                                crate::repository::MappingKey::Record(record_id),
                            )
                            .await
                            .ok()
                            .flatten();
                        // The revision at the run's start is the oldest the
                        // batch can have read, so an edit made since is never
                        // taken for rejected and stays to be pushed. A result
                        // committed before the run started is one the run
                        // saw, even when its revision counts more than the
                        // record's own (an expanded related record), so the
                        // rejection settles past it.
                        let committed_before = mapping
                            .as_ref()
                            .filter(|mapping| {
                                mapping.settled_at.is_some_and(|at| at <= run.created_at)
                            })
                            .map_or(0, |mapping| mapping.record_revision);
                        let revision = revision.max(committed_before);
                        recorded = Some(
                            repository
                                .record_export_rejection(
                                    &run.extension_id,
                                    connection.as_deref(),
                                    record_id,
                                    Some(revision),
                                    Some(&run_lease_holder(run.id)),
                                    &rejection.code,
                                    &rejection.message,
                                )
                                .await
                                .map_err(operation_task_error)?,
                        );
                    }
                }
                // A rejection of one record settles that record, so the
                // batch replays and the component moves past it (its mapping
                // now reads as settled); the rest of the run continues. A
                // newly settled record is progress and is not counted; a
                // repeat or a record leased elsewhere waits like a deferral,
                // capped, so a component that keeps rejecting the same batch
                // is still dead-lettered. One that cannot be recorded would
                // only be rejected again, so it dead-letters the run.
                // A record another worker holds is replayed once its lease
                // ends, so a long push is waited for rather than counted down.
                let replay_at = chrono::Utc::now() + RECORD_REJECTION_REPLAY_DELAY;
                let deferral = match recorded {
                    Some(RejectionRecord::Settled) => Some((None, replay_at)),
                    Some(RejectionRecord::Unchanged) => {
                        Some((Some(MAX_RETRY_DEFERRALS), replay_at))
                    }
                    Some(RejectionRecord::Busy { until }) => {
                        Some((Some(MAX_RETRY_DEFERRALS), until.max(replay_at)))
                    }
                    Some(RejectionRecord::Refused) | None => None,
                };
                let settled_record = match deferral {
                    Some((limit, at)) => repository
                        .defer_extension_operation_task(task, &message, at, limit)
                        .await
                        .map_err(operation_task_error)?,
                    None => false,
                };
                if settled_record {
                    "record_rejected"
                } else {
                    repository
                        .reject_extension_operation_task(task, &message)
                        .await
                        .map_err(operation_task_error)?;
                    "rejected"
                }
            }
            error => {
                if deferrable && error.is_fault() {
                    tracing::warn!(
                        extension = %run.extension_id,
                        installed_release_id = %run.installed_release_id,
                        error = %error,
                        "extension operation faulted; quarantining extension"
                    );
                    quarantine_after_fault(repository, &run.extension_id)
                        .await
                        .map_err(operation_task_error)?;
                }
                let terminal = repository
                    .fail_extension_operation_task(task, &error.to_string())
                    .await
                    .map_err(operation_task_error)?;
                if terminal { "failed" } else { "retrying" }
            }
        };
        // A run that ends without finishing its batch leaves the records it
        // leased showing as retrying, as a handler that gives up does.
        if matches!(outcome, "failed" | "rejected") && exports_mappings(&installation) {
            repository
                .fail_export_leases(
                    &run.extension_id,
                    &run_lease_holder(run.id),
                    if outcome == "failed" {
                        "run_failed"
                    } else {
                        "run_rejected"
                    },
                    "the run ended before it settled this record",
                )
                .await
                .map_err(operation_task_error)?;
        }
        counter!(
            "attricat_extension_operations_total",
            "extension" => run.extension_id.clone(),
            "outcome" => outcome
        )
        .increment(1);
        histogram!(
            "attricat_extension_operation_duration_seconds",
            "extension" => run.extension_id.clone(),
            "outcome" => outcome
        )
        .record(operation_started.elapsed().as_secs_f64());
        // Only a failed or rejected run is dead-lettered; one that waits
        // resumes, so the task metric must not count it as a dead letter.
        Ok(match outcome {
            "deferred" | "record_rejected" => TaskOutcome::Settled {
                outcome: "rescheduled",
            },
            "retrying" => TaskOutcome::Settled { outcome: "retry" },
            _ => TaskOutcome::DeadLettered,
        })
    }
}

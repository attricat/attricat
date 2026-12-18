//! Task handler that delivers events to extension handlers, and the per-workspace delivery coordinator.

use super::*;

impl WasmExtensionTaskHandler {
    pub fn new(repository: impl Into<SystemRepository>, runtime: ExtensionRuntime) -> Self {
        Self {
            repository: repository.into(),
            runtime,
        }
    }

    /// Delivers `event` to every subscribed handler that has not settled it
    /// yet. Returns when the task should run again for handlers that are
    /// retrying or debouncing, or `None` once every handler has settled.
    pub(super) async fn invoke_event(
        &self,
        event: &DomainEvent,
        repository: AttricatRepository,
    ) -> Result<EventDispatch, Box<dyn std::error::Error + Send + Sync>> {
        let mut dispatch = EventDispatch::default();
        let mut completed: Vec<(String, String, Uuid)> = Vec::new();
        let installations = repository.enabled_extension_handlers(event).await?;
        dispatch.handled = !installations.is_empty();
        let mut attempts = if installations.is_empty() {
            Default::default()
        } else {
            repository.extension_handler_attempts(event.id).await?
        };
        let delivered: Result<(), Box<dyn std::error::Error + Send + Sync>> = async {
            for candidate in installations {
                let handler_ids: Vec<String> = candidate
                    .manifest
                    .server
                    .as_ref()
                    .into_iter()
                    .flat_map(|server| server.event_handlers.iter())
                    .filter(|handler| {
                        handler
                            .event_types
                            .iter()
                            .any(|event_type| event_type == &event.event_type)
                    })
                    .map(|handler| handler.id.clone())
                    .collect();
                for handler_id in handler_ids {
                    // The list above is only a dispatch hint. Re-read enabled state,
                    // exact installed release, configuration, and required grants
                    // immediately before every component invocation.
                    let Some(installation) = repository
                        .runtime_extension_installation(
                            &candidate.extension_id,
                            candidate.installed_release_id,
                        )
                        .await?
                    else {
                        continue;
                    };
                    let Some(handler) = installation.manifest.server.as_ref().and_then(|server| {
                        server.event_handlers.iter().find(|handler| {
                            handler.id == handler_id
                                && handler
                                    .event_types
                                    .iter()
                                    .any(|event_type| event_type == &event.event_type)
                        })
                    }) else {
                        continue;
                    };
                    match self
                        .deliver_to_handler(
                            &repository,
                            &installation,
                            handler,
                            event,
                            attempts
                                .remove(&(installation.extension_id.clone(), handler.id.clone())),
                            &mut dispatch,
                        )
                        .await?
                    {
                        HandlerStep::Completed => completed.push((
                            installation.extension_id.clone(),
                            handler.id.clone(),
                            installation.installed_release_id,
                        )),
                        HandlerStep::Settled => {}
                        HandlerStep::Faulted(error) => return Err(error),
                    }
                }
            }
            Ok(())
        }
        .await;
        if let Err(error) = delivered {
            // Completed handlers are not invoked again when this delivery is
            // retried, whether a component faulted or the repository failed.
            if let Err(remember) = Self::remember_completed(&repository, event, &completed).await {
                tracing::warn!(event = %event.id, error = %remember, "completed handlers could not be recorded");
            }
            return Err(error);
        }
        if dispatch.resume_at.is_some() {
            Self::remember_completed(&repository, event, &completed).await?;
        }
        Ok(dispatch)
    }

    pub(super) async fn remember_completed(
        repository: &AttricatRepository,
        event: &DomainEvent,
        completed: &[(String, String, Uuid)],
    ) -> Result<(), RepositoryError> {
        for (extension_id, handler_id, release) in completed {
            repository
                .record_extension_handler_attempt(HandlerAttemptOutcome {
                    event_id: event.id,
                    extension_id,
                    handler_id,
                    installed_release_id: *release,
                    status: HandlerAttemptStatus::Completed,
                    attempts: 1,
                    next_attempt_at: None,
                    error_code: None,
                    error_message: None,
                    record_id: None,
                })
                .await?;
        }
        Ok(())
    }

    /// Delivers one event to one handler, honoring its stored outcome and
    /// debounce window, and records the new outcome.
    pub(super) async fn deliver_to_handler(
        &self,
        repository: &AttricatRepository,
        installation: &ExtensionRuntimeInstallation,
        handler: &ManifestEventHandler,
        event: &DomainEvent,
        previous: Option<crate::repository::HandlerAttempt>,
        dispatch: &mut EventDispatch,
    ) -> Result<HandlerStep, RepositoryError> {
        let now = chrono::Utc::now();
        let record = |status: HandlerAttemptStatus,
                      attempts: i32,
                      next_attempt_at: Option<chrono::DateTime<chrono::Utc>>| {
            HandlerAttemptOutcome {
                event_id: event.id,
                extension_id: &installation.extension_id,
                handler_id: &handler.id,
                installed_release_id: installation.installed_release_id,
                status,
                attempts,
                next_attempt_at,
                error_code: None,
                error_message: None,
                record_id: None,
            }
        };
        let attempts = previous.as_ref().map_or(0, |attempt| attempt.attempts);
        match previous.as_ref().map(|attempt| attempt.status) {
            Some(status) if status.is_settled() => {
                return Ok(HandlerStep::Settled);
            }
            Some(HandlerAttemptStatus::Retrying | HandlerAttemptStatus::Debouncing) => {
                if let Some(due) = previous
                    .as_ref()
                    .and_then(|attempt| attempt.next_attempt_at)
                    .filter(|due| *due > now)
                {
                    dispatch.resume_no_later_than(due);
                    return Ok(HandlerStep::Settled);
                }
            }
            _ => {}
        }
        // A debounced handler sees a record's event only after the record has
        // been quiet for the window; a newer event of the same record
        // supersedes it, unless the event has waited its longest while the
        // record is still changing. Once the newest event's own window has
        // passed, its delivery pushes the record, so an older event is
        // superseded however long it waited: delivering it then would only
        // push a stale revision, possibly after the newer one.
        if let Some((debounce, max_wait)) = handler.debounce()
            && event.aggregate_kind == "record"
        {
            let delay = |duration: Duration| {
                chrono::TimeDelta::from_std(duration).unwrap_or(chrono::TimeDelta::zero())
            };
            let due = event.occurred_at + delay(debounce);
            if previous.is_none() && due > now {
                repository
                    .record_extension_handler_attempt(record(
                        HandlerAttemptStatus::Debouncing,
                        0,
                        Some(due),
                    ))
                    .await?;
                dispatch.resume_no_later_than(due);
                return Ok(HandlerStep::Settled);
            }
            let newest = repository
                .newest_superseding_record_event_at(
                    &installation.extension_id,
                    event,
                    &handler.event_types,
                )
                .await?;
            if let Some(newest) = newest
                && (now < event.occurred_at + delay(max_wait) || newest + delay(debounce) <= now)
            {
                // The newer event's delivery pushes the record, so leases an
                // earlier attempt took end rather than hold it off.
                if exports_mappings(installation) {
                    repository
                        .release_export_leases(
                            &installation.extension_id,
                            &handler_lease_holder(event.id, &handler.id),
                        )
                        .await?;
                }
                repository
                    .record_extension_handler_attempt(record(
                        HandlerAttemptStatus::Superseded,
                        attempts,
                        None,
                    ))
                    .await?;
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "superseded"
                )
                .increment(1);
                return Ok(HandlerStep::Settled);
            }
        }
        // The last allowed attempt never reported back. This component may be
        // what ends the process, and it cannot be tried again either way.
        if attempts >= MAX_HANDLER_ATTEMPTS
            && previous.as_ref().is_some_and(|attempt| {
                attempt.error_code.as_deref() == Some(INTERRUPTED_ATTEMPT_CODE)
            })
        {
            let error =
                format!("the process ended during attempt {attempts}, the last it is allowed");
            tracing::warn!(
                extension = %installation.extension_id,
                handler = %handler.id,
                event_id = %event.id,
                error = %error,
                "extension handler keeps ending the process; quarantining extension"
            );
            quarantine_after_fault(repository, &installation.extension_id).await?;
            return Ok(HandlerStep::Faulted(Box::new(
                ExtensionRuntimeError::Runtime(error),
            )));
        }
        let attempt = attempts + 1;
        repository
            .record_extension_handler_attempt(HandlerAttemptOutcome {
                error_code: Some(INTERRUPTED_ATTEMPT_CODE),
                ..record(
                    HandlerAttemptStatus::Retrying,
                    attempt,
                    Some(
                        now + chrono::TimeDelta::from_std(retry_backoff(attempt as u32))
                            .unwrap_or(chrono::TimeDelta::zero()),
                    ),
                )
            })
            .await?;
        // A publication event concerns one channel, which a handler does not
        // export to by itself, so its delivery carries the record's revision
        // without publication events, on the scale of typed reads. Mapping
        // revisions then never run ahead of what a channel export reads.
        let record_revision = match event.record_content_revision() {
            Some(_)
                if [
                    attricat_events::RECORD_PUBLISHED_V1,
                    attricat_events::RECORD_UNPUBLISHED_V1,
                ]
                .contains(&event.event_type.as_str()) =>
            {
                Some(
                    repository
                        .record_content_revision_at(event.aggregate_id, event.occurred_at, None)
                        .await?,
                )
            }
            revision => revision,
        };
        let delivery = EventDeliveryAttempt {
            sequence: event.sequence,
            record_revision,
            attempt: attempt as u32,
        };
        let outcome = self
            .runtime
            .invoke_event_handler(
                installation,
                repository.for_extension(&installation.extension_id),
                handler,
                event,
                &delivery,
            )
            .await;
        let failure = match outcome {
            Ok(Ok(())) => {
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "completed"
                )
                .increment(1);
                return Ok(HandlerStep::Completed);
            }
            Ok(Err(failure)) => failure,
            // The handler never ran: the component could not be loaded, as in an
            // object-store outage, which is no reason to quarantine it. The
            // operation path treats these the same way.
            Err(error) => InvocationFailure::Retry {
                message: error.to_string(),
                after: None,
            },
        };
        match failure {
            InvocationFailure::Rejected(rejection) => {
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "rejected"
                )
                .increment(1);
                // A rejection that names no connection belongs to the
                // default destination. The record's status is written before
                // the handler's outcome, so a retried delivery that fails in
                // between writes it again rather than finding it settled.
                if let Some(record_id) = rejection.record_id
                    && exports_mappings(installation)
                {
                    let connection = rejection.connection;
                    // The delivery's revision is the event record's; another
                    // record's rejection concerns that record's revision when
                    // the event happened.
                    let revision = if record_id == event.aggregate_id {
                        delivery.record_revision
                    } else {
                        Some(
                            repository
                                .record_content_revision_at(record_id, event.occurred_at, None)
                                .await?,
                        )
                    };
                    repository
                        .record_export_rejection(
                            &installation.extension_id,
                            connection.as_deref(),
                            record_id,
                            revision,
                            Some(&handler_lease_holder(event.id, &handler.id)),
                            &rejection.code,
                            &rejection.message,
                        )
                        .await?;
                }
                // Other records the handler leased before it rejected were
                // not pushed either.
                if exports_mappings(installation) {
                    repository
                        .fail_export_leases(
                            &installation.extension_id,
                            &handler_lease_holder(event.id, &handler.id),
                            "handler_rejected",
                            &rejection.message,
                        )
                        .await?;
                }
                repository
                    .record_extension_handler_attempt(HandlerAttemptOutcome {
                        error_code: Some(&rejection.code),
                        error_message: Some(&rejection.message),
                        record_id: rejection.record_id,
                        ..record(HandlerAttemptStatus::Rejected, attempt, None)
                    })
                    .await?;
                Ok(HandlerStep::Settled)
            }
            InvocationFailure::Retry { message, .. } if attempt >= MAX_HANDLER_ATTEMPTS => {
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "exhausted"
                )
                .increment(1);
                // Records the handler still leases show as retrying, so an
                // operator finds and retries them, and its leases end.
                if exports_mappings(installation) {
                    repository
                        .fail_export_leases(
                            &installation.extension_id,
                            &handler_lease_holder(event.id, &handler.id),
                            "retries_exhausted",
                            &message,
                        )
                        .await?;
                }
                repository
                    .record_extension_handler_attempt(HandlerAttemptOutcome {
                        error_code: Some("retries_exhausted"),
                        error_message: Some(&message),
                        ..record(HandlerAttemptStatus::Exhausted, attempt, None)
                    })
                    .await?;
                Ok(HandlerStep::Settled)
            }
            InvocationFailure::Retry { message, after } => {
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "retrying"
                )
                .increment(1);
                let delay = after.unwrap_or_else(|| retry_backoff(attempt as u32));
                let due =
                    now + chrono::TimeDelta::from_std(delay).unwrap_or(chrono::TimeDelta::zero());
                repository
                    .record_extension_handler_attempt(HandlerAttemptOutcome {
                        error_code: Some("retry"),
                        error_message: Some(&message),
                        ..record(HandlerAttemptStatus::Retrying, attempt, Some(due))
                    })
                    .await?;
                dispatch.resume_no_later_than(due);
                Ok(HandlerStep::Settled)
            }
            InvocationFailure::Fault(error) => {
                counter!(
                    "attricat_extension_invocations_total",
                    "extension" => installation.extension_id.clone(),
                    "hook" => ExtensionHook::Event.label(),
                    "outcome" => "failed"
                )
                .increment(1);
                tracing::warn!(
                    extension = %installation.extension_id,
                    installed_release_id = %installation.installed_release_id,
                    handler = %handler.id,
                    event_id = %event.id,
                    event_sequence = event.sequence,
                    event_type = %event.event_type,
                    aggregate_kind = %event.aggregate_kind,
                    aggregate_id = %event.aggregate_id,
                    correlation_id = %event.correlation_id,
                    error = %error,
                    "extension handler failed; quarantining extension"
                );
                // Records it was pushing show as retrying rather than keep a
                // lease and an older status.
                if exports_mappings(installation) {
                    repository
                        .fail_export_leases(
                            &installation.extension_id,
                            &handler_lease_holder(event.id, &handler.id),
                            "handler_fault",
                            &error,
                        )
                        .await?;
                }
                quarantine_after_fault(repository, &installation.extension_id).await?;
                Ok(HandlerStep::Faulted(Box::new(
                    ExtensionRuntimeError::Runtime(error),
                )))
            }
        }
    }
}

impl EventDispatch {
    pub(super) fn resume_no_later_than(&mut self, at: chrono::DateTime<chrono::Utc>) {
        self.resume_at = Some(self.resume_at.map_or(at, |current| current.min(at)));
    }
}

#[async_trait]
impl TaskHandler for WasmExtensionTaskHandler {
    fn kind(&self) -> TaskKind {
        TaskKind::EventDeliveryV1
    }

    async fn handle(&self, task: ClaimedTask) -> Result<TaskOutcome, TaskHandlerError> {
        let repository = self.repository.for_workspace(task.workspace_id);
        let Some(delivery) =
            repository
                .begin_task_event_delivery(&task)
                .await
                .map_err(|error| TaskHandlerError {
                    code: "receipt",
                    message: error.to_string(),
                })?
        else {
            return Ok(TaskOutcome::Complete);
        };
        let context =
            repository.for_event_delivery_task(&delivery.event, WASM_EVENT_CONSUMER, &task);
        let dispatch = self
            .invoke_event(&delivery.event, context)
            .await
            .map_err(|error| TaskHandlerError {
                code: "extension",
                message: error.to_string(),
            })?;
        // Retrying and debouncing handlers keep the delivery open; it runs
        // again when the earliest of them is due.
        if let Some(at) = dispatch.resume_at {
            return Ok(TaskOutcome::Reschedule { at });
        }
        repository
            .complete_task_event_delivery(&task)
            .await
            .map_err(|error| TaskHandlerError {
                code: "receipt",
                message: error.to_string(),
            })?;
        // Cleared when a handler took the event, which covers every outcome
        // this delivery stored. One stored by an earlier run for a handler
        // whose extension has since been disabled is left to the retention
        // sweep, so events no handler takes cost no write.
        if dispatch.handled {
            repository
                .clear_extension_handler_attempts(delivery.event.id)
                .await
                .map_err(|error| TaskHandlerError {
                    code: "receipt",
                    message: error.to_string(),
                })?;
        }
        Ok(TaskOutcome::Complete)
    }
}

pub(super) async fn coordinate_workspace(
    repository: &SystemRepository,
    object_store: &Arc<dyn ObjectStore>,
    workspace_id: Uuid,
    state: &mut CoordinatedWorkspace,
    pending: Pending,
) -> Result<(), RepositoryError> {
    let scoped = repository.for_workspace(workspace_id);
    let sweep_due = state
        .last_sweep
        .is_none_or(|last| last.elapsed() >= COORDINATOR_SWEEP_INTERVAL);
    if sweep_due {
        state.last_sweep = Some(Instant::now());
    }
    // A workspace that never used extension operations has nothing to sweep.
    if sweep_due && pending.operations {
        // Incomplete operation output has no committed object key; this
        // periodic lifecycle sweep makes interrupted streams unavailable even
        // when no subsequent operation task runs.
        scoped.expire_extension_operation_storage().await?;
        for key in scoped.abort_stale_extension_operation_artifacts().await? {
            if object_store.delete(&key).await.is_ok() {
                scoped
                    .confirm_extension_operation_object_deletion(&key)
                    .await?;
            }
        }
        scoped.produce_due_extension_operation_schedules().await?;
        scoped.produce_due_blueprint_connector_jobs().await?;
    }
    intake(&scoped, state, pending.events).await
}

/// What the coordinator found waiting in one workspace.
pub(super) struct Pending {
    /// Events after the intake consumer's watermark.
    pub(super) events: bool,
    /// Extension operation state the periodic sweep looks after.
    pub(super) operations: bool,
}

async fn intake(
    scoped: &AttricatRepository,
    state: &mut CoordinatedWorkspace,
    has_unread_events: bool,
) -> Result<(), RepositoryError> {
    if !state.registered {
        scoped.ensure_event_consumer(WASM_EVENT_CONSUMER).await?;
        state.registered = true;
    }
    // A consumer created just now starts at the high-water mark, so it was
    // not behind when the coordinator looked.
    if !has_unread_events {
        return Ok(());
    }
    let event_types = scoped.enabled_extension_event_types().await?;
    scoped
        .materialize_event_delivery_tasks(WASM_EVENT_CONSUMER, &event_types)
        .await?;
    Ok(())
}

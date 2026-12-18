//! Durable, at-least-once dispatcher for internal domain-event handlers.
//!
//! Handlers must be idempotent: a lease can expire after a handler has made a
//! durable change but before its acknowledgement commits, and delivery order is
//! intentionally not guaranteed.
use attricat_domain::states::RunStatus;
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use attricat_repository::round_trips::measure;
use futures_util::{StreamExt, stream};
use uuid::Uuid;

use crate::{
    domain_events::DomainEvent,
    repository::{AttricatRepository, RepositoryError, SystemRepository},
};

#[derive(Clone, Debug)]
pub struct DispatcherConfig {
    lease_duration: Duration,
    retry_initial_delay: Duration,
    retry_max_delay: Duration,
    max_attempts: i32,
    poll_interval: Duration,
    workspace_concurrency: usize,
    claim_batch: usize,
}

/// Workspaces one handler dispatches at once in each API process.
pub const DEFAULT_WORKSPACE_CONCURRENCY: usize = 4;
/// Upper bound on `EVENT_DISPATCHER_WORKSPACE_CONCURRENCY`.
pub const MAX_WORKSPACE_CONCURRENCY: usize = 64;
/// Deliveries leased in one claim, before the handler's pace shrinks it.
pub const DEFAULT_CLAIM_BATCH: usize = 16;

impl DispatcherConfig {
    pub fn new(
        lease_duration: Duration,
        retry_initial_delay: Duration,
        retry_max_delay: Duration,
        max_attempts: i32,
        poll_interval: Duration,
    ) -> Result<Self, String> {
        if lease_duration.is_zero()
            || retry_initial_delay.is_zero()
            || retry_max_delay.is_zero()
            || poll_interval.is_zero()
            || max_attempts <= 0
        {
            return Err("dispatcher durations and max attempts must be positive".to_owned());
        }
        Ok(Self {
            lease_duration,
            retry_initial_delay,
            retry_max_delay,
            max_attempts,
            poll_interval,
            workspace_concurrency: DEFAULT_WORKSPACE_CONCURRENCY,
            claim_batch: DEFAULT_CLAIM_BATCH,
        })
    }

    /// Sets how many workspaces one handler dispatches at once and how many
    /// deliveries one claim leases.
    pub fn with_throughput(
        mut self,
        workspace_concurrency: usize,
        claim_batch: usize,
    ) -> Result<Self, String> {
        if !(1..=MAX_WORKSPACE_CONCURRENCY).contains(&workspace_concurrency) {
            return Err(format!(
                "dispatcher workspace concurrency must be from 1 to {MAX_WORKSPACE_CONCURRENCY}"
            ));
        }
        if !(1..=MAX_DELIVERIES_PER_TICK).contains(&claim_batch) {
            return Err(format!(
                "dispatcher claim batch must be from 1 to {MAX_DELIVERIES_PER_TICK}"
            ));
        }
        self.workspace_concurrency = workspace_concurrency;
        self.claim_batch = claim_batch;
        Ok(self)
    }

    /// Workspaces one handler dispatches at once.
    pub fn workspace_concurrency(&self) -> usize {
        self.workspace_concurrency
    }

    /// Parses the `EVENT_DISPATCHER_*` settings, defaulting each unset one.
    pub fn from_values(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let positive = |name: &str, default: u64| -> Result<u64, String> {
            match get(name) {
                Some(value) => value
                    .parse::<u64>()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or_else(|| format!("{name} must be a positive integer")),
                None => Ok(default),
            }
        };
        Self::new(
            Duration::from_secs(positive("EVENT_DISPATCHER_LEASE_SECONDS", 30)?),
            Duration::from_secs(positive("EVENT_DISPATCHER_RETRY_INITIAL_SECONDS", 1)?),
            Duration::from_secs(positive("EVENT_DISPATCHER_RETRY_MAX_SECONDS", 60)?),
            positive("EVENT_DISPATCHER_MAX_ATTEMPTS", 5)?
                .try_into()
                .map_err(|_| "EVENT_DISPATCHER_MAX_ATTEMPTS is too large".to_owned())?,
            Duration::from_millis(positive("EVENT_DISPATCHER_POLL_MILLIS", 250)?),
        )?
        .with_throughput(
            positive(
                "EVENT_DISPATCHER_WORKSPACE_CONCURRENCY",
                DEFAULT_WORKSPACE_CONCURRENCY as u64,
            )?
            .try_into()
            .unwrap_or(usize::MAX),
            positive("EVENT_DISPATCHER_CLAIM_BATCH", DEFAULT_CLAIM_BATCH as u64)?
                .try_into()
                .unwrap_or(usize::MAX),
        )
        .map_err(|error| format!("EVENT_DISPATCHER_*: {error}"))
    }

    fn retry_delay(&self, attempts: i32) -> Duration {
        self.retry_initial_delay
            .saturating_mul(2_u32.saturating_pow((attempts.saturating_sub(1) as u32).min(16)))
            .min(self.retry_max_delay)
    }
}

/// The repository supplied to a handler emits worker-originated events which
/// retain the triggering correlation id and use the triggering event as their
/// causation id.
pub struct EventHandlerCommandContext {
    repository: AttricatRepository,
}

impl EventHandlerCommandContext {
    pub fn repository(&self) -> &AttricatRepository {
        &self.repository
    }
}

#[async_trait]
pub trait EventHandler: Send + Sync {
    /// A stable, deployment-independent consumer name.
    fn name(&self) -> &'static str;

    /// Exact event versions this handler understands. Unknown versions are not
    /// delivered to the handler.
    fn event_types(&self) -> &'static [&'static str];

    async fn handle(
        &self,
        event: DomainEvent,
        context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

#[derive(Clone, Default)]
pub struct EventHandlerRegistry {
    handlers: Vec<Arc<dyn EventHandler>>,
}

impl EventHandlerRegistry {
    pub fn new(handlers: Vec<Arc<dyn EventHandler>>) -> Result<Self, &'static str> {
        let mut names = HashSet::new();
        if handlers.iter().any(|handler| {
            handler.name().is_empty()
                || handler.event_types().is_empty()
                || !names.insert(handler.name())
        }) {
            return Err("event handlers need unique names and at least one event type");
        }
        Ok(Self { handlers })
    }

    /// The built-in handlers. There are none today; workflow and rule
    /// handlers are added by their runtimes.
    pub fn default_handlers() -> Self {
        Self::default()
    }

    pub fn with_handler(mut self, handler: Arc<dyn EventHandler>) -> Result<Self, &'static str> {
        if handler.name().is_empty()
            || handler.event_types().is_empty()
            || self
                .handlers
                .iter()
                .any(|existing| existing.name() == handler.name())
        {
            return Err("event handlers need unique names and at least one event type");
        }
        self.handlers.push(handler);
        Ok(self)
    }
}

/// Deliveries one handler processes per workspace before yielding to the
/// next workspace.
const MAX_DELIVERIES_PER_TICK: usize = 64;
/// Time one handler spends on a workspace's deliveries per tick before
/// yielding to the next workspace. Slow deliveries in a workspace with a
/// backlog would otherwise hold every other workspace's events for
/// `MAX_DELIVERIES_PER_TICK` of them.
pub const WORKSPACE_DELIVERY_SLICE: Duration = Duration::from_millis(250);
/// A claimed batch hands out no further delivery once this share of the lease
/// has passed since the claim. With the handler timeout of half a lease, the
/// last delivery of a batch then ends well inside its lease.
const BATCH_LEASE_DIVISOR: u32 = 4;
/// How often queue-depth gauges are refreshed.
const HEALTH_INTERVAL: Duration = Duration::from_secs(5);

pub fn start(
    repository: impl Into<SystemRepository>,
    registry: EventHandlerRegistry,
    config: DispatcherConfig,
    shutdown: tokio::sync::watch::Receiver<()>,
) -> Vec<tokio::task::JoinHandle<()>> {
    let repository = repository.into();
    registry.handlers.into_iter().enumerate().map(|(index, handler)| {
        let repository = repository.clone();
        let config = config.clone();
        let mut shutdown = shutdown.clone();
        // One handler publishes the workspace-wide queue gauges.
        let publishes_health = index == 0;
        tokio::spawn(async move {
            let mut state = DispatchState::default();
            loop {
                let delay = match measure(
                    format!("worker:event_dispatcher:{}", handler.name()),
                    dispatch_handler(&repository, handler.as_ref(), &config, &mut state, publishes_health),
                )
                .await
                {
                    // A workspace stopped at its time slice with deliveries
                    // left: start the next round at once.
                    Ok(Backlog::Remaining) => Duration::ZERO,
                    Ok(Backlog::Drained) => config.poll_interval,
                    Err(error) => {
                        tracing::error!(handler = handler.name(), %error, "event handler poll failed");
                        config.retry_initial_delay
                    }
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {},
                    _ = shutdown.changed() => {
                        tracing::info!(handler = handler.name(), "event handler stopped");
                        return;
                    }
                }
            }
        })
    }).collect()
}

/// Whether a dispatch round left deliveries it could have claimed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backlog {
    Drained,
    Remaining,
}

/// Per-handler loop state.
#[derive(Default)]
struct DispatchState {
    /// Workspaces whose consumer row exists; it is never removed afterwards.
    registered: HashSet<Uuid>,
    last_health: Option<Instant>,
    /// Rotates which busy workspace a round starts with.
    round: usize,
    pace: DeliveryPace,
}

/// A running average of how long the handler takes per delivery, so a claim
/// leases about as many deliveries as fit in the time slice.
#[derive(Default)]
struct DeliveryPace {
    micros: AtomicU64,
}

impl DeliveryPace {
    /// Weight of a new observation, as `1 / SMOOTHING`.
    const SMOOTHING: u64 = 4;

    fn observe(&self, elapsed: Duration) {
        let sample = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        let previous = self.micros.load(Ordering::Relaxed);
        let next = if previous == 0 {
            sample
        } else {
            previous - previous / Self::SMOOTHING + sample / Self::SMOOTHING
        };
        self.micros.store(next.max(1), Ordering::Relaxed);
    }

    /// Deliveries to claim with `remaining` of the slice left: at least one,
    /// at most `limit`.
    fn batch(&self, remaining: Duration, limit: usize) -> usize {
        match self.micros.load(Ordering::Relaxed) {
            0 => limit,
            micros => {
                usize::try_from(u64::try_from(remaining.as_micros()).unwrap_or(u64::MAX) / micros)
                    .unwrap_or(usize::MAX)
                    .clamp(1, limit)
            }
        }
    }
}

async fn dispatch_handler(
    repository: &SystemRepository,
    handler: &dyn EventHandler,
    config: &DispatcherConfig,
    state: &mut DispatchState,
    publishes_health: bool,
) -> Result<Backlog, RepositoryError> {
    let publish_health = publishes_health
        && state
            .last_health
            .is_none_or(|last| last.elapsed() >= HEALTH_INTERVAL);
    if publish_health {
        state.last_health = Some(Instant::now());
    }
    let workspaces = repository.polled_workspace_ids().await?;
    // A new consumer starts at the high-water mark, so register it before
    // anything else delays that.
    for &workspace_id in workspaces.iter() {
        if !state.registered.contains(&workspace_id) {
            repository
                .for_workspace(workspace_id)
                .ensure_event_consumer(handler.name())
                .await?;
            state.registered.insert(workspace_id);
        }
    }
    if publish_health {
        for &workspace_id in workspaces.iter() {
            record_delivery_health(&repository.for_workspace(workspace_id), workspace_id).await?;
        }
    }
    // Two statements find the workspaces with work, so an idle tick does not
    // grow with the number of workspaces and a busy workspace is reached
    // without first polling every idle one.
    let mut busy = repository
        .workspaces_with_unread_events(handler.name())
        .await?;
    busy.extend(
        repository
            .workspaces_with_claimable_deliveries(handler.name())
            .await?,
    );
    let mut busy: Vec<Uuid> = workspaces
        .iter()
        .copied()
        .filter(|workspace_id| busy.contains(workspace_id))
        .collect();
    if busy.is_empty() {
        return Ok(Backlog::Drained);
    }
    // Every busy workspace gets one time slice per round, several at once.
    // Within a workspace deliveries stay one at a time and in claim order.
    let start = state.round % busy.len();
    busy.rotate_left(start);
    state.round = state.round.wrapping_add(1);
    let pace = &state.pace;
    let outcomes: Vec<Result<Backlog, RepositoryError>> = stream::iter(busy)
        .map(|workspace_id| {
            let repository = repository.for_workspace(workspace_id);
            async move { dispatch_workspace(&repository, handler, config, pace).await }
        })
        .buffer_unordered(config.workspace_concurrency)
        .collect()
        .await;
    let mut backlog = Backlog::Drained;
    for outcome in outcomes {
        if outcome? == Backlog::Remaining {
            backlog = Backlog::Remaining;
        }
    }
    Ok(backlog)
}

/// Delivers one workspace's due deliveries for one time slice, claiming them
/// in batches. Deliveries are handed to the handler one at a time, in claim
/// order; successful ones are acknowledged together after their batch.
async fn dispatch_workspace(
    repository: &AttricatRepository,
    handler: &dyn EventHandler,
    config: &DispatcherConfig,
    pace: &DeliveryPace,
) -> Result<Backlog, RepositoryError> {
    let slice = Instant::now();
    let mut delivered = 0;
    loop {
        let budget = MAX_DELIVERIES_PER_TICK - delivered;
        let remaining = WORKSPACE_DELIVERY_SLICE.saturating_sub(slice.elapsed());
        if budget == 0 || remaining.is_zero() {
            return Ok(Backlog::Remaining);
        }
        let limit = pace.batch(remaining, config.claim_batch).min(budget);
        let claimed = repository
            .claim_event_deliveries(
                handler.name(),
                handler.event_types(),
                &Uuid::new_v4().to_string(),
                config.lease_duration,
                limit,
            )
            .await?;
        if claimed.is_empty() {
            return Ok(Backlog::Drained);
        }
        let full = claimed.len() == limit;
        let claimed_at = Instant::now();
        let mut completed = Vec::with_capacity(claimed.len());
        let mut pending = claimed.into_iter();
        let mut stopped = false;
        let mut failure = None;
        while let Some(delivery) = pending.next() {
            // Always hand out the first delivery of a slice; stop at the end
            // of the slice, or before a later one could outlast the batch's
            // lease.
            if delivered > 0
                && (slice.elapsed() >= WORKSPACE_DELIVERY_SLICE
                    || claimed_at.elapsed() >= config.lease_duration / BATCH_LEASE_DIVISOR)
            {
                let unhandled: Vec<_> = std::iter::once(delivery).chain(pending).collect();
                if let Err(error) = repository.release_event_deliveries(&unhandled).await {
                    failure = Some(error);
                }
                stopped = true;
                break;
            }
            let started = Instant::now();
            let outcome = deliver(repository, handler, config, &delivery).await;
            pace.observe(started.elapsed());
            delivered += 1;
            match outcome {
                Ok(true) => completed.push(delivery),
                Ok(false) => {}
                Err(error) => {
                    // Acknowledge what succeeded and give back the rest; if
                    // that fails too, their leases run out instead.
                    let unhandled: Vec<_> = pending.collect();
                    let _ = repository.release_event_deliveries(&unhandled).await;
                    failure = Some(error);
                    break;
                }
            }
        }
        // Acknowledge before reporting a failure, so handled deliveries are
        // not handed out again.
        repository.complete_event_deliveries(&completed).await?;
        metrics::counter!("attricat_event_deliveries_total", "outcome" => "completed")
            .increment(completed.len() as u64);
        if let Some(error) = failure {
            return Err(error);
        }
        if stopped {
            return Ok(Backlog::Remaining);
        }
        if !full {
            // The claim found fewer deliveries than it asked for.
            return Ok(Backlog::Drained);
        }
    }
}

/// Hands one claimed delivery to its handler. `Ok(true)` means it succeeded
/// and awaits acknowledgement; `Ok(false)` that its failure was recorded for
/// a retry or as a dead letter.
async fn deliver(
    repository: &AttricatRepository,
    handler: &dyn EventHandler,
    config: &DispatcherConfig,
    delivery: &crate::repository::EventDelivery,
) -> Result<bool, RepositoryError> {
    metrics::counter!("attricat_event_deliveries_total", "outcome" => "claimed").increment(1);
    tracing::info!(handler = handler.name(), event_id = %delivery.event.id, attempt = delivery.attempts, "event delivery claimed");
    let context = EventHandlerCommandContext {
        repository: repository.for_event_handler(&delivery.event, handler.name()),
    };
    // Bound handler execution below the lease so a stalled dependency
    // cannot indefinitely block deliveries in every later workspace.
    // Handlers must be idempotent: cancellation can follow a durable write.
    let result = tokio::time::timeout(
        config.lease_duration / 2,
        handler.handle(delivery.event.clone(), context),
    )
    .await;
    let error = match result {
        Ok(Ok(())) => return Ok(true),
        Ok(Err(error)) => error.to_string(),
        Err(_) => "event handler timed out".to_owned(),
    };
    tracing::warn!(handler = handler.name(), event_id = %delivery.event.id, %error, "event handler failed");
    repository
        .retry_event_delivery(
            delivery,
            &error,
            config.retry_delay(delivery.attempts),
            config.max_attempts,
        )
        .await?;
    metrics::counter!("attricat_event_deliveries_total", "outcome" => if delivery.attempts >= config.max_attempts { "dead_letter" } else { "retry" }).increment(1);
    Ok(false)
}

/// Publishes queue depth per workspace, consumer and status. Statuses absent
/// from the aggregate are reset so a drained queue does not keep reporting its
/// last non-zero depth.
async fn record_delivery_health(
    repository: &AttricatRepository,
    workspace_id: Uuid,
) -> Result<(), RepositoryError> {
    const STATUSES: [RunStatus; 4] = [
        RunStatus::Pending,
        RunStatus::Leased,
        RunStatus::Completed,
        RunStatus::DeadLetter,
    ];
    let health = repository.event_delivery_health_by_consumer().await?;
    let workspace = workspace_id.to_string();
    let consumers = health
        .iter()
        .map(|(consumer, _, _)| consumer.as_str())
        .collect::<HashSet<_>>();
    for consumer in consumers {
        for status in STATUSES.map(RunStatus::as_str) {
            let count = health
                .iter()
                .find(|(name, state, _)| name == consumer && state == status)
                .map_or(0, |(_, _, count)| *count);
            metrics::gauge!(
                "attricat_event_delivery_queue_depth",
                "workspace_id" => workspace.clone(),
                "consumer" => consumer.to_owned(),
                "status" => status
            )
            .set(count as f64);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delay_is_bounded_exponential() {
        let config = DispatcherConfig::from_values(|_| None).unwrap();
        assert_eq!(config.retry_delay(1), Duration::from_secs(1));
        assert_eq!(config.retry_delay(2), Duration::from_secs(2));
        assert_eq!(config.retry_delay(20), Duration::from_secs(60));
    }
}

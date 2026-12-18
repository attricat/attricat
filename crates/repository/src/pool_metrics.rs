//! Database connection pool metrics.
//!
//! [`start`] refreshes `attricat_db_pool_connections{process, pool, state}`
//! and `attricat_db_pool_max_connections{process, pool}` every
//! [`POOL_METRICS_INTERVAL`]. Pools built from [`pool_options`] report how
//! long each connection took to acquire through a SQLx tracing event, which
//! the telemetry layer hands to [`observe_acquire`] for
//! `attricat_db_pool_acquire_seconds{process}`. Every query, `begin()` and
//! `acquire()` on such a pool is measured, wherever it is issued; an acquire
//! that times out records nothing.

use std::{sync::OnceLock, time::Duration};

use sqlx::{PgPool, Postgres, pool::PoolOptions, postgres::PgPoolOptions};
use tokio::{sync::watch, task::JoinHandle};

pub const POOL_CONNECTIONS_METRIC: &str = "attricat_db_pool_connections";
pub const POOL_MAX_CONNECTIONS_METRIC: &str = "attricat_db_pool_max_connections";
pub const POOL_ACQUIRE_SECONDS_METRIC: &str = "attricat_db_pool_acquire_seconds";

/// How often the pool gauges are refreshed.
pub const POOL_METRICS_INTERVAL: Duration = Duration::from_secs(5);

/// The `tracing` target and field of SQLx's per-acquire timing event.
const ACQUIRE_EVENT_TARGET: &str = "sqlx::pool::acquire";
const ACQUIRE_ELAPSED_FIELD: &str = "acquired_after_secs";

const PROCESS_LABEL: &str = "process";
const POOL_LABEL: &str = "pool";
const STATE_LABEL: &str = "state";

/// The binary a metric came from, the `process` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceProcess {
    Api,
    FileWorker,
}

impl ServiceProcess {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::FileWorker => "file_worker",
        }
    }
}

/// A process's database pool, the `pool` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabasePool {
    /// Serves HTTP requests.
    Request,
    /// Serves the API's background workers.
    Task,
    /// Serves the API's event dispatcher.
    Dispatcher,
    /// The file worker's only pool.
    FileJobs,
}

impl DatabasePool {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Task => "task",
            Self::Dispatcher => "dispatcher",
            Self::FileJobs => "file_jobs",
        }
    }
}

/// What an open connection is doing, the `state` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectionState {
    Idle,
    InUse,
}

impl ConnectionState {
    const ALL: [Self; 2] = [Self::Idle, Self::InUse];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::InUse => "in_use",
        }
    }
}

/// The process acquisition timings are labelled with, set by [`start`].
static PROCESS: OnceLock<ServiceProcess> = OnceLock::new();

/// Options for a pool whose connection acquisitions are timed.
pub fn pool_options() -> PoolOptions<Postgres> {
    // SQLx emits the timing as a TRACE event, or as its usual WARN when the
    // acquire was slow; the log filter decides whether either is printed.
    PgPoolOptions::new().acquire_time_level(log::LevelFilter::Trace)
}

/// Publishes the gauges of one pool now.
pub fn record(process: ServiceProcess, name: DatabasePool, pool: &PgPool) {
    let open = pool.size();
    let idle = u32::try_from(pool.num_idle()).unwrap_or(u32::MAX).min(open);
    for state in ConnectionState::ALL {
        let count = match state {
            ConnectionState::Idle => idle,
            ConnectionState::InUse => open - idle,
        };
        metrics::gauge!(
            POOL_CONNECTIONS_METRIC,
            PROCESS_LABEL => process.as_str(),
            POOL_LABEL => name.as_str(),
            STATE_LABEL => state.as_str()
        )
        .set(f64::from(count));
    }
    metrics::gauge!(
        POOL_MAX_CONNECTIONS_METRIC,
        PROCESS_LABEL => process.as_str(),
        POOL_LABEL => name.as_str()
    )
    .set(f64::from(pool.options().get_max_connections()));
}

/// Refreshes the gauges of `pools` every [`POOL_METRICS_INTERVAL`] until
/// `shutdown` changes, and labels acquisition timings with `process` from now
/// on.
pub fn start(
    process: ServiceProcess,
    pools: Vec<(DatabasePool, PgPool)>,
    mut shutdown: watch::Receiver<()>,
) -> JoinHandle<()> {
    let _ = PROCESS.set(process);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(POOL_METRICS_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    for (name, pool) in &pools {
                        record(process, *name, pool);
                    }
                }
                _ = shutdown.changed() => return,
            }
        }
    })
}

/// Records SQLx's acquisition timing when `event` is one. Returns whether it
/// was, so the caller can stop looking at it.
pub fn observe_acquire(event: &tracing::Event<'_>) -> bool {
    if event.metadata().target() != ACQUIRE_EVENT_TARGET {
        return false;
    }
    let mut elapsed = AcquireElapsed::default();
    event.record(&mut elapsed);
    if let (Some(seconds), Some(process)) = (elapsed.seconds, PROCESS.get()) {
        record_acquire(*process, seconds);
    }
    true
}

fn record_acquire(process: ServiceProcess, seconds: f64) {
    metrics::histogram!(POOL_ACQUIRE_SECONDS_METRIC, PROCESS_LABEL => process.as_str())
        .record(seconds);
}

#[derive(Default)]
struct AcquireElapsed {
    seconds: Option<f64>,
}

impl tracing::field::Visit for AcquireElapsed {
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        if field.name() == ACQUIRE_ELAPSED_FIELD {
            self.seconds = Some(value);
        }
    }

    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

#[cfg(test)]
mod tests {
    use metrics::{Key, Label};
    use metrics_util::{
        CompositeKey, MetricKind,
        debugging::{DebugValue, DebuggingRecorder},
    };

    use super::*;

    fn gauge(labels: &[(&'static str, &'static str)], name: &'static str) -> CompositeKey {
        CompositeKey::new(
            MetricKind::Gauge,
            Key::from_parts(
                name,
                labels
                    .iter()
                    .map(|(key, value)| Label::new(*key, *value))
                    .collect::<Vec<_>>(),
            ),
        )
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn pool_gauges_split_open_connections_by_state(pool: PgPool) {
        let held = pool.acquire().await.unwrap();
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        metrics::with_local_recorder(&recorder, || {
            record(ServiceProcess::Api, DatabasePool::Request, &pool);
        });
        let recorded: Vec<_> = snapshotter
            .snapshot()
            .into_vec()
            .into_iter()
            .map(|(key, _, _, value)| (key, value))
            .collect();
        let value = |key: CompositeKey| {
            recorded
                .iter()
                .find(|(recorded, _)| *recorded == key)
                .map(|(_, value)| value)
        };
        let labels = |state| {
            [
                (PROCESS_LABEL, "api"),
                (POOL_LABEL, "request"),
                (STATE_LABEL, state),
            ]
        };
        let in_use = value(gauge(&labels("in_use"), POOL_CONNECTIONS_METRIC));
        assert!(matches!(in_use, Some(DebugValue::Gauge(count)) if count.into_inner() >= 1.0));
        assert!(value(gauge(&labels("idle"), POOL_CONNECTIONS_METRIC)).is_some());
        let max = value(gauge(
            &[(PROCESS_LABEL, "api"), (POOL_LABEL, "request")],
            POOL_MAX_CONNECTIONS_METRIC,
        ));
        let configured = f64::from(pool.options().get_max_connections());
        assert!(matches!(max, Some(DebugValue::Gauge(count)) if count.into_inner() == configured));
        drop(held);
    }

    /// Hands every event to [`observe_acquire`], like the telemetry layer.
    struct AcquireSubscriber;

    impl tracing::Subscriber for AcquireSubscriber {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            observe_acquire(event);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn timed_pools_record_each_acquisition(pool: PgPool) {
        let _ = PROCESS.set(ServiceProcess::Api);
        let timed = pool_options()
            .max_connections(1)
            .connect_with(pool.connect_options().as_ref().clone())
            .await
            .unwrap();
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        let _metrics = metrics::set_default_local_recorder(&recorder);
        let _tracing = tracing::subscriber::set_default(AcquireSubscriber);
        for _ in 0..2 {
            sqlx::query("SELECT 1").execute(&timed).await.unwrap();
        }
        let key = CompositeKey::new(
            MetricKind::Histogram,
            Key::from_parts(
                POOL_ACQUIRE_SECONDS_METRIC,
                vec![Label::new(PROCESS_LABEL, "api")],
            ),
        );
        let samples = snapshotter
            .snapshot()
            .into_vec()
            .into_iter()
            .find(|(recorded, _, _, _)| *recorded == key)
            .map(|(_, _, _, value)| value);
        assert!(matches!(samples, Some(DebugValue::Histogram(samples)) if samples.len() == 2));
    }
}

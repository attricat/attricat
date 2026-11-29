//! CPU, memory and disk metrics of the running process.
//!
//! [`start`] refreshes, every [`RESOURCE_METRICS_INTERVAL`]:
//!
//! - the standard Prometheus process series, such as
//!   `process_cpu_seconds_total`, `process_resident_memory_bytes`,
//!   `process_open_fds` and `process_threads`;
//! - `attricat_temp_dir_free_bytes` and `attricat_temp_dir_size_bytes`, the
//!   space left on the file system of the temp directory, where uploads and
//!   extension artifacts stage before they reach the object store;
//! - `attricat_database_size_bytes`, the size of the connected database,
//!   when the process is given a pool to measure it with.
//!
//! Host-wide figures come from `node_exporter` and per-container ones from
//! cAdvisor; see `deploy/monitoring`.

use std::{path::Path, time::Duration};

use sqlx::PgPool;
use tokio::{sync::watch, task::JoinHandle};

pub const TEMP_DIR_FREE_BYTES_METRIC: &str = "attricat_temp_dir_free_bytes";
pub const TEMP_DIR_SIZE_BYTES_METRIC: &str = "attricat_temp_dir_size_bytes";
pub const DATABASE_SIZE_BYTES_METRIC: &str = "attricat_database_size_bytes";

/// How often the resource gauges are refreshed.
pub const RESOURCE_METRICS_INTERVAL: Duration = Duration::from_secs(15);

/// Publishes the free and total bytes of the file system holding `directory`.
pub fn record_disk_space(directory: &Path) -> rustix::io::Result<()> {
    let stats = rustix::fs::statvfs(directory)?;
    // Free space for unprivileged users, which the process runs as.
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    let size = stats.f_blocks.saturating_mul(stats.f_frsize);
    // Gauges are f64; precision loss past 2^53 bytes does not matter here.
    #[allow(clippy::cast_precision_loss)]
    {
        metrics::gauge!(TEMP_DIR_FREE_BYTES_METRIC).set(free as f64);
        metrics::gauge!(TEMP_DIR_SIZE_BYTES_METRIC).set(size as f64);
    }
    Ok(())
}

/// Publishes the size of the database `pool` is connected to.
pub async fn record_database_size(pool: &PgPool) -> Result<(), sqlx::Error> {
    let bytes: i64 = sqlx::query_scalar("SELECT pg_database_size(current_database())")
        .fetch_one(pool)
        .await?;
    #[allow(clippy::cast_precision_loss)]
    metrics::gauge!(DATABASE_SIZE_BYTES_METRIC).set(bytes as f64);
    Ok(())
}

/// Refreshes the resource gauges every [`RESOURCE_METRICS_INTERVAL`] until
/// `shutdown` changes. `database` is measured when given; one process per
/// deployment role is enough, since every replica sees the same database.
pub fn start(database: Option<PgPool>, mut shutdown: watch::Receiver<()>) -> JoinHandle<()> {
    let collector = metrics_process::Collector::default();
    collector.describe();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(RESOURCE_METRICS_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    let collector = collector.clone();
                    // Both read the operating system synchronously.
                    let local = tokio::task::spawn_blocking(move || {
                        collector.collect();
                        record_disk_space(&std::env::temp_dir())
                    })
                    .await;
                    if let Ok(Err(error)) = local {
                        tracing::debug!(%error, "temp directory space could not be read");
                    }
                    if let Some(pool) = &database
                        && let Err(error) = record_database_size(pool).await
                    {
                        tracing::debug!(%error, "database size could not be read");
                    }
                }
                _ = shutdown.changed() => return,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use metrics::Key;
    use metrics_util::{
        CompositeKey, MetricKind,
        debugging::{DebugValue, DebuggingRecorder},
    };

    use super::*;

    fn gauges(record: impl FnOnce()) -> Vec<(CompositeKey, DebugValue)> {
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        metrics::with_local_recorder(&recorder, record);
        snapshotter
            .snapshot()
            .into_vec()
            .into_iter()
            .map(|(key, _, _, value)| (key, value))
            .collect()
    }

    fn gauge(recorded: &[(CompositeKey, DebugValue)], name: &'static str) -> f64 {
        let key = CompositeKey::new(MetricKind::Gauge, Key::from_name(name));
        match recorded.iter().find(|(recorded, _)| *recorded == key) {
            Some((_, DebugValue::Gauge(value))) => value.into_inner(),
            other => panic!("{name} was not recorded: {other:?}"),
        }
    }

    #[test]
    fn temp_dir_space_is_reported_in_bytes() {
        let recorded = gauges(|| record_disk_space(&std::env::temp_dir()).unwrap());
        let free = gauge(&recorded, TEMP_DIR_FREE_BYTES_METRIC);
        let size = gauge(&recorded, TEMP_DIR_SIZE_BYTES_METRIC);
        assert!(size > 0.0);
        assert!((0.0..=size).contains(&free));
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn database_size_is_reported_in_bytes(pool: PgPool) {
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        let _metrics = metrics::set_default_local_recorder(&recorder);
        record_database_size(&pool).await.unwrap();
        let recorded: Vec<_> = snapshotter
            .snapshot()
            .into_vec()
            .into_iter()
            .map(|(key, _, _, value)| (key, value))
            .collect();
        assert!(gauge(&recorded, DATABASE_SIZE_BYTES_METRIC) > 0.0);
    }
}

//! Keeps workspace usage current: folds each transaction's usage changes into
//! the workspace's total, recounts it after catalog changes, starts grace
//! periods and warns owners and administrators of the thresholds usage
//! reaches. See `AttricatRepository::refresh_usage`.

use std::time::Duration;

use tokio::sync::watch;

use attricat_repository::{repository::SystemRepository, round_trips::measure};

/// How soon a threshold warning follows the write that reached it. The first
/// tick runs at process startup.
const USAGE_REFRESH_INTERVAL: Duration = Duration::from_secs(60);

pub fn start(
    repository: SystemRepository,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(USAGE_REFRESH_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = shutdown.changed() => return,
                _ = interval.tick() => measure("worker:usage_maintenance", run_once(&repository)).await,
            }
        }
    })
}

pub(crate) async fn run_once(repository: &SystemRepository) {
    let workspaces = match repository.usage_refresh_workspaces().await {
        Ok(workspaces) => workspaces,
        Err(error) => {
            tracing::error!(%error, "could not list workspaces for usage maintenance");
            return;
        }
    };
    for workspace_id in workspaces {
        if let Err(error) = repository.for_workspace(workspace_id).refresh_usage().await {
            tracing::error!(%workspace_id, %error, "usage maintenance failed");
        }
    }
}

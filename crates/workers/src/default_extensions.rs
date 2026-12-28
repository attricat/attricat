//! Gives workspaces the first-party extensions they get by default. See
//! `attricat_repository::default_extensions`.

use std::{sync::Arc, time::Duration};

use tokio::{sync::watch, time::Instant};

use attricat_repository::{
    default_extensions::{
        DEFAULT_EXTENSIONS, DefaultExtension, DefaultExtensionError, provide_default_extension,
    },
    repository::{CoordinatorLeadership, SystemRepository},
    round_trips::measure,
    solution_pack_extensions::OfficialExtensionReleases,
};

use crate::storage::ObjectStore;

/// How soon a new workspace gets its extensions. The first tick runs at
/// process startup.
const CHECK_INTERVAL: Duration = Duration::from_secs(30);
/// How long to leave the registry alone after it offered no usable release.
const REGISTRY_RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);

pub fn start(
    repository: SystemRepository,
    object_store: Arc<dyn ObjectStore>,
    releases: Arc<dyn OfficialExtensionReleases>,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(CHECK_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut due: Vec<(&DefaultExtension, Instant)> = DEFAULT_EXTENSIONS
            .iter()
            .map(|extension| (extension, Instant::now()))
            .collect();
        // One replica is enough; two would only race to install the same thing.
        let mut leadership = CoordinatorLeadership::new("default_extensions");
        loop {
            tokio::select! {
                _ = shutdown.changed() => return,
                _ = interval.tick() => {}
            }
            if !leadership.is_leader(&repository).await {
                continue;
            }
            for (extension, next) in &mut due {
                if *next > Instant::now() {
                    continue;
                }
                let provided = provide_default_extension(
                    &repository,
                    &object_store,
                    releases.as_ref(),
                    extension,
                );
                if let Err(error) = measure("worker:default_extensions", provided).await {
                    if !matches!(error, DefaultExtensionError::Repository(_)) {
                        *next = Instant::now() + REGISTRY_RETRY_INTERVAL;
                    }
                    tracing::warn!(extension_id = extension.id, %error, "default extension is unavailable");
                }
            }
        }
    })
}

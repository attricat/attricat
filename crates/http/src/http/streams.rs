//! Admission and lifetime controls for long-lived response bodies.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_stream::stream;
use axum::response::sse::Event;
use tokio::sync::watch;
use tokio_stream::{Stream, StreamExt};
use uuid::Uuid;

use super::{auth::AuthenticatedSession, error::ApiError};

use crate::constants::{
    DEFAULT_HTTP_EVENT_STREAM_LIFETIME_SECONDS, DEFAULT_HTTP_MAX_EVENT_STREAMS,
    DEFAULT_HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL, DEFAULT_HTTP_MAX_RECORD_STREAMS,
    DEFAULT_HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL,
};

#[derive(Clone)]
pub struct StreamControl {
    inner: Arc<Inner>,
}

struct Inner {
    counts: Mutex<HashMap<(Uuid, Uuid), usize>>,
    max_total: usize,
    max_per_principal: usize,
    lifetime: Duration,
    shutdown: watch::Sender<bool>,
}

impl Default for StreamControl {
    fn default() -> Self {
        Self::new(
            DEFAULT_HTTP_MAX_EVENT_STREAMS,
            DEFAULT_HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL,
            Duration::from_secs(DEFAULT_HTTP_EVENT_STREAM_LIFETIME_SECONDS),
        )
    }
}

impl StreamControl {
    /// The default admission for record change streams.
    pub fn records() -> Self {
        Self::new(
            DEFAULT_HTTP_MAX_RECORD_STREAMS,
            DEFAULT_HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL,
            Duration::from_secs(DEFAULT_HTTP_EVENT_STREAM_LIFETIME_SECONDS),
        )
    }

    pub fn new(max_total: usize, max_per_principal: usize, lifetime: Duration) -> Self {
        assert!(max_total > 0 && max_per_principal > 0 && !lifetime.is_zero());
        Self {
            inner: Arc::new(Inner {
                counts: Mutex::new(HashMap::new()),
                max_total,
                max_per_principal,
                lifetime,
                shutdown: watch::channel(false).0,
            }),
        }
    }

    pub fn shutdown(&self) {
        self.inner.shutdown.send_replace(true);
    }

    pub(super) fn acquire(&self, workspace: Uuid, user: Uuid) -> Option<StreamPermit> {
        let mut counts = self.inner.counts.lock().unwrap_or_else(|e| e.into_inner());
        let key = (workspace, user);
        if *self.inner.shutdown.borrow()
            || counts.values().sum::<usize>() >= self.inner.max_total
            || counts.get(&key).copied().unwrap_or(0) >= self.inner.max_per_principal
        {
            return None;
        }
        *counts.entry(key).or_default() += 1;
        Some(StreamPermit {
            inner: self.inner.clone(),
            key,
        })
    }

    /// Ends `events` at shutdown or when the stream's lifetime runs out. The
    /// body captures `permit`, so a slow client, a disconnect, the deadline
    /// or shutdown all release the same admission.
    pub(super) fn bound<S: Stream>(
        &self,
        permit: StreamPermit,
        events: S,
    ) -> impl Stream<Item = S::Item> + use<S> {
        let mut shutdown = self.inner.shutdown.subscribe();
        let lifetime = self.inner.lifetime;
        stream! {
            let _permit = permit;
            tokio::pin!(events);
            let deadline = tokio::time::sleep(lifetime);
            tokio::pin!(deadline);
            loop {
                tokio::select! {
                    biased;
                    _ = async { let _ = shutdown.wait_for(|stopping| *stopping).await; } => break,
                    _ = &mut deadline => break,
                    event = events.next() => match event {
                        Some(event) => yield event,
                        None => break,
                    }
                }
            }
        }
    }
}

/// Ends a stream abnormally rather than because it finished; `EventSource`
/// surfaces this through its `error` handler.
pub(super) fn stream_failed(message: &'static str) -> Event {
    Event::default().event("error").data(message)
}

/// Fails unless the browser session a stream was opened with is still live
/// for the same user and an active workspace. Unlike request middleware, a
/// response body can outlive its credential, so a stream re-checks it.
pub(super) async fn require_live_session(
    repository: &crate::repository::AttricatRepository,
    user: Uuid,
    session: Option<&AuthenticatedSession>,
    workspace: Uuid,
) -> Result<(), ApiError> {
    if let Some(session) = session
        && !repository
            .validate_browser_session(&session.0)
            .await?
            .is_some_and(|active| {
                active.user_id == user
                    && active.workspace_id == workspace
                    && active.workspace_active
                    && !active.workspace_suspended
            })
    {
        return Err(ApiError::unauthenticated());
    }
    Ok(())
}

pub(super) struct StreamPermit {
    inner: Arc<Inner>,
    key: (Uuid, Uuid),
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        let mut counts = self.inner.counts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = counts.get_mut(&self.key) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_global_and_per_principal_and_release_on_drop() {
        let control = StreamControl::new(2, 1, Duration::from_secs(1));
        let workspace = Uuid::new_v4();
        let user = Uuid::new_v4();
        let first = control.acquire(workspace, user).unwrap();
        assert!(control.acquire(workspace, user).is_none());
        let second = control.acquire(workspace, Uuid::new_v4()).unwrap();
        assert!(control.acquire(workspace, Uuid::new_v4()).is_none());
        drop(first);
        assert!(control.acquire(workspace, user).is_some());
        drop(second);
        assert!(control.inner.counts.lock().unwrap().is_empty());
        control.shutdown();
        assert!(control.acquire(workspace, user).is_none());
    }
}

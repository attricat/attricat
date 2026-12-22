//! A record's change stream: tells an open record page when the record moved
//! on, whoever changed it (another editor, a rule, an extension's event
//! handler), so the page can read it again.
use std::{convert::Infallible, time::Duration};

use async_stream::stream;
use axum::{
    Extension,
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::time::Instant;
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::ApiPath,
    openapi::EventStream,
    streams::{require_live_session, stream_failed},
};
use crate::repository::AttricatRepository;
use attricat_domain::permissions::Permission;

/// The record's current version; sent when the stream opens and whenever the
/// version changes.
const RECORD_CHANGED_EVENT: &str = "record.changed";
/// The record was deleted; the stream ends after it.
const RECORD_DELETED_EVENT: &str = "record.deleted";
const RECORD_STREAM_FAILED: &str = "record change stream failed";

/// A record that just changed is polled often, a quiet one progressively less.
const RECORD_STREAM_POLL_MIN: Duration = Duration::from_secs(1);
const RECORD_STREAM_POLL_MAX: Duration = Duration::from_secs(5);
/// Access is checked again before anything is sent and, on a quiet stream, at
/// least this often, so withdrawn access closes it without a query per poll.
const RECORD_STREAM_REAUTHORIZE_AFTER: Duration = Duration::from_secs(10);

/// What a change event carries: only the version. The page reads the record
/// through its ordinary endpoints, which apply their own authorization.
#[derive(Serialize)]
struct RecordChange {
    record_id: Uuid,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct RecordDeletion {
    record_id: Uuid,
}

/// The request's authority, checked again while the stream is open: a
/// response body can outlive its session, its token and its grants.
async fn authorize_record_stream(
    repository: &AttricatRepository,
    principal: AuthenticatedPrincipal,
    session: Option<&AuthenticatedSession>,
    workspace: Uuid,
    record_id: Uuid,
) -> Result<(), ApiError> {
    require_live_session(repository, principal.0, session, workspace).await?;
    principal
        .require_permission_on(
            repository,
            workspace,
            Permission::RecordsRead,
            Some(record_id),
        )
        .await
}

fn event(name: &'static str, data: impl Serialize) -> Event {
    Event::default()
        .event(name)
        .json_data(data)
        .unwrap_or_else(|_| stream_failed(RECORD_STREAM_FAILED))
}

fn change_event(record_id: Uuid, updated_at: DateTime<Utc>) -> Event {
    event(
        RECORD_CHANGED_EVENT,
        RecordChange {
            record_id,
            updated_at,
        },
    )
}

/// `GET /records/{record_id}/events`: the record's version now and each time
/// it changes, until the record is deleted, access ends, the stream's
/// lifetime runs out or the server shuts down. A client reconnects to
/// continue; the first event always tells it the current version, so it
/// needs no `Last-Event-ID`.
pub(super) async fn stream_record_changes(
    State(state): State<AppState>,
    principal @ AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    session: Option<Extension<AuthenticatedSession>>,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
) -> Result<EventStream<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let session = session.map(|Extension(session)| session);
    let mut seen = repository
        .record_updated_at(record_id)
        .await?
        .ok_or_else(|| ApiError::not_found("record"))?;
    let permit = state
        .record_stream_control
        .acquire(workspace, user)
        .ok_or_else(|| ApiError::service_unavailable("too many active record streams"))?;
    let events = stream! {
        yield Ok(change_event(record_id, seen));
        let mut delay = RECORD_STREAM_POLL_MIN;
        // The request itself was authorized.
        let mut authorized_at = Instant::now();
        loop {
            tokio::time::sleep(delay).await;
            let current = match repository.record_updated_at(record_id).await {
                Ok(current) => current,
                Err(error) => {
                    tracing::error!(%error, %record_id, "record change stream failed");
                    yield Ok(stream_failed(RECORD_STREAM_FAILED));
                    return;
                }
            };
            let news = current != Some(seen);
            if news || authorized_at.elapsed() >= RECORD_STREAM_REAUTHORIZE_AFTER {
                if let Err(error) = authorize_record_stream(&repository, principal, session.as_ref(), workspace, record_id).await {
                    tracing::debug!(?error, %record_id, "record change stream authorization ended");
                    yield Ok(stream_failed(RECORD_STREAM_FAILED));
                    return;
                }
                authorized_at = Instant::now();
            }
            match current {
                Some(updated_at) if news => {
                    seen = updated_at;
                    delay = RECORD_STREAM_POLL_MIN;
                    yield Ok(change_event(record_id, updated_at));
                }
                Some(_) => delay = (delay * 2).min(RECORD_STREAM_POLL_MAX),
                None => {
                    yield Ok(event(RECORD_DELETED_EVENT, RecordDeletion { record_id }));
                    return;
                }
            }
        }
    };
    let bounded = state.record_stream_control.bound(permit, events);
    Ok(EventStream(
        Sse::new(bounded).keep_alive(KeepAlive::default()),
    ))
}

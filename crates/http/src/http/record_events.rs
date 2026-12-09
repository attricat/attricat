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
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::ApiPath,
};
use crate::repository::AttricatRepository;
use attricat_domain::permissions::Permission;

/// The record's current version; sent when the stream opens and whenever the
/// version changes.
pub(super) const RECORD_CHANGED_EVENT: &str = "record.changed";
/// The record was deleted; the stream ends after it.
pub(super) const RECORD_DELETED_EVENT: &str = "record.deleted";
/// The stream ended abnormally, for example because access was withdrawn.
const STREAM_FAILED_EVENT: &str = "error";

/// A record that just changed is polled often, a quiet one progressively less.
const RECORD_STREAM_POLL_MIN: Duration = Duration::from_secs(1);
const RECORD_STREAM_POLL_MAX: Duration = Duration::from_secs(5);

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

fn stream_failed() -> Event {
    Event::default()
        .event(STREAM_FAILED_EVENT)
        .data("record change stream failed")
}

/// The request's authority, checked again on every poll: a response body can
/// outlive its session, its token and its grants.
async fn authorize_record_stream(
    repository: &AttricatRepository,
    principal: AuthenticatedPrincipal,
    session: Option<&AuthenticatedSession>,
    workspace: Uuid,
    record_id: Uuid,
) -> Result<(), ApiError> {
    super::streams::require_live_session(repository, principal.0, session, workspace).await?;
    if repository
        .principal_may(
            principal.actor(),
            workspace,
            Permission::RecordsRead,
            Some(record_id),
            None,
        )
        .await?
    {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

fn change_event(record_id: Uuid, updated_at: DateTime<Utc>) -> Option<Event> {
    match Event::default()
        .event(RECORD_CHANGED_EVENT)
        .json_data(RecordChange {
            record_id,
            updated_at,
        }) {
        Ok(event) => Some(event),
        Err(error) => {
            tracing::error!(%error, %record_id, "record change could not be encoded");
            None
        }
    }
}

fn deletion_event(record_id: Uuid) -> Event {
    Event::default()
        .event(RECORD_DELETED_EVENT)
        .json_data(RecordDeletion { record_id })
        .unwrap_or_else(|_| stream_failed())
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
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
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
        match change_event(record_id, seen) {
            Some(event) => yield Ok(event),
            None => { yield Ok(stream_failed()); return; }
        }
        let mut delay = RECORD_STREAM_POLL_MIN;
        loop {
            tokio::time::sleep(delay).await;
            let current = repository.record_updated_at(record_id).await;
            // Authorize after reading, before telling the client anything new.
            if let Err(error) = authorize_record_stream(&repository, principal, session.as_ref(), workspace, record_id).await {
                tracing::debug!(?error, %record_id, "record change stream authorization ended");
                yield Ok(stream_failed());
                return;
            }
            match current {
                Ok(Some(updated_at)) if updated_at != seen => {
                    seen = updated_at;
                    delay = RECORD_STREAM_POLL_MIN;
                    match change_event(record_id, updated_at) {
                        Some(event) => yield Ok(event),
                        None => { yield Ok(stream_failed()); return; }
                    }
                }
                Ok(Some(_)) => delay = (delay * 2).min(RECORD_STREAM_POLL_MAX),
                Ok(None) => {
                    yield Ok(deletion_event(record_id));
                    return;
                }
                Err(error) => {
                    tracing::error!(%error, %record_id, "record change stream failed");
                    yield Ok(stream_failed());
                    return;
                }
            }
        }
    };
    let bounded = state.record_stream_control.bound(permit, events);
    Ok(Sse::new(bounded).keep_alive(KeepAlive::default()))
}

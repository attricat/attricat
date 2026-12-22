//! Recent extension failures, of one installed extension or of all: event
//! deliveries handlers rejected or gave up on, operation runs that failed or
//! wait to retry, and completed runs that report failed records.

use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use attricat_domain::permissions::Permission;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::ApiQuery,
    lists::{HandlerPosition, Page, position},
};
use crate::repository::{
    ExtensionRunFailure, HandlerFailure, HandlerFailureCursor, RunFailureState,
};

/// How many failures one page lists.
const FAILURE_PAGE_SIZE: usize = 50;

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct RunFailure {
    id: Uuid,
    extension_id: String,
    operation_id: String,
    state: RunFailureState,
    scheduled: bool,
    attempts: i32,
    error_code: Option<String>,
    error_message: Option<String>,
    /// For a completed run, how many records it reports as failed.
    failed_records: Option<i64>,
    updated_at: DateTime<Utc>,
}

impl From<ExtensionRunFailure> for RunFailure {
    fn from(run: ExtensionRunFailure) -> Self {
        let state = run.state();
        let (error_code, error_message) = run.error();
        Self {
            id: run.id,
            extension_id: run.extension_id,
            operation_id: run.operation_id,
            state,
            scheduled: run.schedule_id.is_some(),
            attempts: run.attempts,
            error_code,
            error_message,
            failed_records: run.failed_records,
            updated_at: run.updated_at,
        }
    }
}

/// The failures name records and carry the extension's error text, so the
/// caller needs a workspace-wide `records.read` grant as well as
/// `extensions.read`, like the export status.
async fn require_records_read(
    state: &AppState,
    principal: &AuthenticatedPrincipal,
    workspace: &ActiveWorkspace,
) -> Result<(), ApiError> {
    principal
        .require_workspace_permission(&state.repository, workspace.0, Permission::RecordsRead)
        .await
}

/// Which failures to list, and from where.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct FailuresQuery {
    /// Lists one extension's failures instead of every extension's.
    extension_id: Option<String>,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}

/// A page of failed, retrying and partly failed runs, of every extension or
/// of one.
pub(super) async fn run_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiQuery(query): ApiQuery<FailuresQuery>,
) -> Result<Json<Page<RunFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    let before = position::<(DateTime<Utc>, Uuid)>(query.cursor.as_deref())?;
    let rows = repository
        .extension_run_failures(
            query.extension_id.as_deref(),
            before,
            FAILURE_PAGE_SIZE as i64 + 1,
        )
        .await?;
    Ok(Json(
        Page::from_rows(rows, FAILURE_PAGE_SIZE, |run| (run.updated_at, run.id))
            .map(RunFailure::from),
    ))
}

/// A page of the event deliveries handlers rejected or gave up on, of every
/// extension or of one.
pub(super) async fn delivery_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiQuery(query): ApiQuery<FailuresQuery>,
) -> Result<Json<Page<HandlerFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    let before = position::<HandlerPosition>(query.cursor.as_deref())?.map(
        |(updated_at, event_id, extension_id, handler_id)| HandlerFailureCursor {
            updated_at,
            event_id,
            extension_id,
            handler_id,
        },
    );
    let rows = repository
        .extension_handler_failure_page(
            query.extension_id.as_deref(),
            before,
            FAILURE_PAGE_SIZE as i64 + 1,
        )
        .await?;
    Ok(Json(Page::from_rows(rows, FAILURE_PAGE_SIZE, |failure| {
        (
            failure.updated_at,
            failure.event_id,
            failure.extension_id.clone(),
            failure.handler_id.clone(),
        )
    })))
}

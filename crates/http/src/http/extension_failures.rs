//! Recent extension failures, of one installed extension or of all: event
//! deliveries handlers rejected or gave up on, operation runs that failed or
//! wait to retry, and completed runs that report failed records.

use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use attricat_domain::permissions::Permission;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiPath, ApiQuery},
    page_cursor::{HandlerPageQuery, Page, PageQuery},
};
use crate::repository::{ExtensionRunFailure, HandlerFailure, RunFailureState};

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

async fn run_failure_page(
    repository: &crate::repository::AttricatRepository,
    extension_id: Option<&str>,
    query: PageQuery,
) -> Result<Json<Page<RunFailure>>, ApiError> {
    let rows = repository
        .extension_run_failures(extension_id, query.before()?, FAILURE_PAGE_SIZE as i64 + 1)
        .await?;
    Ok(Json(
        Page::from_rows(rows, FAILURE_PAGE_SIZE).map(RunFailure::from),
    ))
}

async fn delivery_failure_page(
    repository: &crate::repository::AttricatRepository,
    extension_id: Option<&str>,
    query: HandlerPageQuery,
) -> Result<Json<Page<HandlerFailure>>, ApiError> {
    let rows = repository
        .extension_handler_failure_page(
            extension_id,
            query.before(extension_id)?,
            FAILURE_PAGE_SIZE as i64 + 1,
        )
        .await?;
    Ok(Json(Page::from_rows(rows, FAILURE_PAGE_SIZE)))
}

/// A page of the extension's failed, retrying and partly failed runs.
pub(super) async fn run_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(extension_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<RunFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    run_failure_page(&repository, Some(&extension_id), query).await
}

/// A page of the event deliveries the extension's handlers rejected or
/// gave up on.
pub(super) async fn delivery_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(extension_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<HandlerPageQuery>,
) -> Result<Json<Page<HandlerFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    delivery_failure_page(&repository, Some(&extension_id), query).await
}

/// A page of every extension's failed, retrying and partly failed runs.
pub(super) async fn all_run_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<RunFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    run_failure_page(&repository, None, query).await
}

/// A page of the event deliveries any extension's handlers rejected or gave
/// up on.
pub(super) async fn all_delivery_failures(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiQuery(query): ApiQuery<HandlerPageQuery>,
) -> Result<Json<Page<HandlerFailure>>, ApiError> {
    require_records_read(&state, &principal, &workspace).await?;
    delivery_failure_page(&repository, None, query).await
}

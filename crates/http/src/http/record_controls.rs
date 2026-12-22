//! Controlled-record reads and file retention holds: which status transitions
//! the caller may take, approval history, and retention holds.
use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::http::lists::{Items, Page, PageQuery};
use crate::http::openapi::Created;
use crate::model::Record;
use crate::repository::{
    FileRetentionHold, RECORD_CONTROL_PAGE_SIZE, RecordApproval, StatusTransitionAccess,
    UnlockRecordStatus,
};
use axum::{Json, extract::State};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TransitionQuery {
    context_id: Option<Uuid>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PlaceHold {
    days: i64,
    reason: String,
}

pub(super) async fn status_transitions(
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<TransitionQuery>,
) -> Result<Json<Items<StatusTransitionAccess>>, ApiError> {
    let items = repository
        .status_transition_access(record_id, query.context_id, principal.actor())
        .await?;
    Ok(Json(Items { items }))
}

/// Leaves a locking status outside the declared transitions; owners and
/// administrators hold `records.unlock`.
pub(super) async fn unlock_status(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UnlockRecordStatus>,
) -> Result<Json<Record>, ApiError> {
    let record = repository
        .clone()
        .with_authorization_actor(principal.actor())
        .unlock_record_status(record_id, input)
        .await?;
    super::data_health::invalidate_data_health(&state, &repository);
    Ok(Json(record))
}

pub(super) async fn approvals(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<RecordApproval>>, ApiError> {
    let before = query.before()?;
    repository
        .get_record(record_id)
        .await?
        .ok_or(ApiError::not_found("record"))?;
    let (items, has_more) = repository.record_approval_page(record_id, before).await?;
    Ok(Json(Page::continued(items, has_more, |approval| {
        (approval.approved_at, approval.id)
    })))
}

pub(super) async fn record_holds(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<FileRetentionHold>>, ApiError> {
    let before = query.before()?;
    repository
        .get_record(record_id)
        .await?
        .ok_or(ApiError::not_found("record"))?;
    Ok(Json(Page::from_rows(
        repository
            .record_retention_holds(record_id, before, RECORD_CONTROL_PAGE_SIZE + 1)
            .await?,
        RECORD_CONTROL_PAGE_SIZE as usize,
        |hold| (hold.created_at, hold.id),
    )))
}

pub(super) async fn file_holds(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiPath(file_id): ApiPath<Uuid>,
) -> Result<Json<Items<FileRetentionHold>>, ApiError> {
    super::files::authorize_read(
        &state,
        &repository,
        user_id,
        workspace_id,
        file_id,
        |file_id, record_id, blueprint_id| crate::file_access::FileAccessOperation::ReadMetadata {
            file_id,
            record_id,
            blueprint_id,
        },
    )
    .await?;
    Ok(Json(Items {
        items: repository.file_retention_holds(file_id).await?,
    }))
}

pub(super) async fn place_hold(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ApiPath(file_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<PlaceHold>,
) -> Result<Created<FileRetentionHold>, ApiError> {
    let hold = repository
        .place_file_retention_hold(file_id, input.days, &input.reason, user_id)
        .await?;
    Ok(Created(hold))
}

pub(super) async fn release_hold(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ApiPath((file_id, hold_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Json<FileRetentionHold>, ApiError> {
    Ok(Json(
        repository
            .release_file_retention_hold(file_id, hold_id, user_id)
            .await?,
    ))
}

//! Controlled-record reads and file retention holds: which status transitions
//! the caller may take, approval history, and retention holds.
use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::http::openapi::Created;
use crate::model::Record;
use crate::repository::{
    FileRetentionHold, RECORD_CONTROL_PAGE_SIZE, RecordApproval, StatusTransitionAccess,
    UnlockRecordStatus,
};
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct TransitionQuery {
    context_id: Option<Uuid>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Items<T> {
    items: Vec<T>,
}

/// Continues a newest-first list before the timestamp and ID of its last item.
#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PageQuery {
    before_time: Option<DateTime<Utc>>,
    before_id: Option<Uuid>,
}

impl PageQuery {
    fn before(self) -> Result<Option<(DateTime<Utc>, Uuid)>, ApiError> {
        match (self.before_time, self.before_id) {
            (Some(time), Some(id)) => Ok(Some((time, id))),
            (None, None) => Ok(None),
            _ => Err(ApiError::invalid_input(
                "both cursor fields are required".to_owned(),
            )),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Page<T> {
    items: Vec<T>,
    has_more: bool,
}

impl<T> Page<T> {
    /// Splits a [`RECORD_CONTROL_PAGE_SIZE`] page from one extra item.
    fn new(mut items: Vec<T>) -> Self {
        let has_more = items.len() > RECORD_CONTROL_PAGE_SIZE as usize;
        items.truncate(RECORD_CONTROL_PAGE_SIZE as usize);
        Self { items, has_more }
    }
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
    Ok(Json(Page { items, has_more }))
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
    Ok(Json(Page::new(
        repository
            .record_retention_holds(record_id, before, RECORD_CONTROL_PAGE_SIZE + 1)
            .await?,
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

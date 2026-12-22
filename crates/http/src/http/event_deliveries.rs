use super::{auth::ScopedRepository, error::ApiError, extractors::ApiPath};
use crate::http::lists::List;
use crate::repository::FailedEventDelivery;
use axum::Json;
use uuid::Uuid;

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<FailedEventDelivery>, ApiError> {
    Ok(List(repository.list_failed_event_deliveries().await?))
}
/// The status a replayed delivery returns to.
const PENDING_STATUS: &str = "pending";

/// A delivery that will be attempted again.
#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct ReplayedDelivery {
    consumer_id: uuid::Uuid,
    event_id: uuid::Uuid,
    status: &'static str,
}

pub(super) async fn replay(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((consumer_id, event_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Json<ReplayedDelivery>, ApiError> {
    if !repository
        .replay_event_delivery(consumer_id, event_id)
        .await?
    {
        return Err(ApiError::not_found("event delivery"));
    }
    Ok(Json(ReplayedDelivery {
        consumer_id,
        event_id,
        status: PENDING_STATUS,
    }))
}

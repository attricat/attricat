//! The caller's own notification inbox in the current workspace. Every route
//! acts on the authenticated user's notifications only.

use super::{
    auth::{AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
    lists::{Page, position},
};
use crate::repository::{NOTIFICATION_PAGE_SIZE, Notification};
use axum::Json;
use axum::response::NoContent;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "NotificationListQuery")]
pub(super) struct ListQuery {
    #[serde(default)]
    unread_only: bool,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct NotificationPage {
    items: Vec<Notification>,
    /// Pass it back as `cursor` for the next page; `null` on the last page.
    next_cursor: Option<String>,
    unread_count: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct UnreadCount {
    count: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateNotification {
    read: bool,
}

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct MarkAllRead {
    /// Only notifications created at or before this instant are marked, so
    /// ones that arrived after the client loaded its list stay unread.
    up_to: Option<DateTime<Utc>>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct MarkAllReadResult {
    updated: u64,
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<Json<NotificationPage>, ApiError> {
    let before = position::<(DateTime<Utc>, Uuid)>(query.cursor.as_deref())?;
    let items = repository
        .list_notifications(user, query.unread_only, before, NOTIFICATION_PAGE_SIZE)
        .await?;
    let page = Page::from_rows(items, NOTIFICATION_PAGE_SIZE as usize, |item| {
        (item.created_at, item.id)
    });
    let unread_count = repository.count_unread_notifications(user).await?;
    Ok(Json(NotificationPage {
        items: page.items,
        next_cursor: page.next_cursor,
        unread_count,
    }))
}

pub(super) async fn unread_count(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
) -> Result<Json<UnreadCount>, ApiError> {
    let count = repository.count_unread_notifications(user).await?;
    Ok(Json(UnreadCount { count }))
}

pub(super) async fn get(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ApiPath(notification): ApiPath<Uuid>,
) -> Result<Json<Notification>, ApiError> {
    Ok(Json(repository.get_notification(user, notification).await?))
}

pub(super) async fn update(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ApiPath(notification): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateNotification>,
) -> Result<NoContent, ApiError> {
    repository
        .set_notification_read(user, notification, input.read)
        .await?;
    Ok(NoContent)
}

pub(super) async fn mark_all_read(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    input: Option<ApiJson<MarkAllRead>>,
) -> Result<Json<MarkAllReadResult>, ApiError> {
    let up_to = input.and_then(|ApiJson(input)| input.up_to);
    let updated = repository.mark_all_notifications_read(user, up_to).await?;
    Ok(Json(MarkAllReadResult { updated }))
}

pub(super) async fn delete(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(user, _): AuthenticatedPrincipal,
    ApiPath(notification): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    repository.delete_notification(user, notification).await?;
    Ok(NoContent)
}

use super::{
    auth::ScopedRepository,
    error::ApiError,
    extractors::ApiQuery,
    lists::{OffsetQuery, offset_page},
};
use crate::{
    constants::DEFAULT_LIST_PAGE_SIZE,
    repository::{AuditEvent, AuditEventFilter},
};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_AUDIT_EVENT_PAGE_SIZE: i64 = 100;

/// One page of the audit log, with how many events match in all.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct AuditEventsResponse {
    items: Vec<AuditEvent>,
    /// Pass it back as `cursor` for the next page; `null` on the last page.
    next_cursor: Option<String>,
    total: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AuditEventsQuery {
    /// How many events to return.
    limit: Option<i64>,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
    occurred_after: Option<DateTime<Utc>>,
    occurred_before: Option<DateTime<Utc>>,
    actor_user_id: Option<Uuid>,
    action_category: Option<String>,
    target_type: Option<String>,
    executor_type: Option<String>,
    agent_run_id: Option<Uuid>,
    agent_tool_call_id: Option<Uuid>,
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<AuditEventsQuery>,
) -> Result<Json<AuditEventsResponse>, ApiError> {
    let bounds = OffsetQuery::new(query.limit, query.cursor)
        .bounds_within(i64::from(DEFAULT_LIST_PAGE_SIZE), MAX_AUDIT_EVENT_PAGE_SIZE)?;
    let (limit, offset) = bounds;
    if query
        .occurred_after
        .zip(query.occurred_before)
        .is_some_and(|(after, before)| after > before)
    {
        return Err(ApiError::invalid_input(
            "occurred_after must not be after occurred_before".to_owned(),
        ));
    }
    if let Some(executor_type) = &query.executor_type
        && !matches!(executor_type.as_str(), "human" | "agent")
    {
        return Err(ApiError::invalid_input(
            "executor_type must be human or agent".to_owned(),
        ));
    }
    for (name, value) in [
        ("action_category", query.action_category.as_deref()),
        ("target_type", query.target_type.as_deref()),
    ] {
        if value.is_some_and(|value| {
            value.is_empty()
                || !value
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        }) {
            return Err(ApiError::invalid_input(format!(
                "{name} must contain only lowercase letters, digits, underscores, or hyphens"
            )));
        }
    }
    let page = repository
        .list_audit_events(AuditEventFilter {
            limit,
            offset,
            occurred_after: query.occurred_after,
            occurred_before: query.occurred_before,
            actor_user_id: query.actor_user_id,
            action_category: query.action_category,
            target_type: query.target_type,
            executor_type: query.executor_type,
            agent_run_id: query.agent_run_id,
            agent_tool_call_id: query.agent_tool_call_id,
        })
        .await?;
    let has_more = offset + limit < page.total;
    let events = offset_page((page.events, has_more), bounds);
    Ok(Json(AuditEventsResponse {
        items: events.items,
        next_cursor: events.next_cursor,
        total: page.total,
    }))
}

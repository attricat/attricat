//! Tools for the actor's notifications.

use super::*;

pub(super) async fn list_notifications(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Before {
        created_at: DateTime<Utc>,
        id: Uuid,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        #[serde(default)]
        unread_only: bool,
        limit: Option<usize>,
        before: Option<Before>,
    }
    let input: Input = decode(arguments)?;
    let limit = input.limit.unwrap_or(DEFAULT_NOTIFICATION_PAGE);
    if !(1..=MAX_NOTIFICATION_PAGE).contains(&limit) {
        return Err(ToolError::InvalidArguments(format!(
            "limit must be 1-{MAX_NOTIFICATION_PAGE}"
        )));
    }
    let mut notifications = repository
        .list_notifications(
            actor,
            input.unread_only,
            input.before.map(|before| (before.created_at, before.id)),
            limit as i64,
        )
        .await?;
    let has_more = notifications.len() > limit;
    notifications.truncate(limit);
    let next_before = has_more
        .then(|| notifications.last().map(|notification| json!({"created_at": notification.created_at, "id": notification.id})))
        .flatten();
    Ok(json!({
        "items": notifications.into_iter().map(|notification| {
            let body = notification.body.as_deref().unwrap_or_default();
            json!({
                "id": notification.id, "kind": notification.kind, "title": notification.title,
                "body": notification.body.as_ref().map(|body| body.chars().take(MAX_NOTIFICATION_BODY_CHARS).collect::<String>()),
                "body_truncated": body.chars().count() > MAX_NOTIFICATION_BODY_CHARS,
                "actor_user_id": notification.actor_user_id,
                "actor_display_name": notification.actor_display_name,
                "subject": notification.subject, "read": notification.read,
                "created_at": notification.created_at,
            })
        }).collect::<Vec<_>>(),
        "unread_count": repository.count_unread_notifications(actor).await?,
        "next_before": next_before,
    }))
}

pub(super) async fn get_notification(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let notification = repository
        .get_notification(actor, parse_uuid(&arguments, "notification_id")?)
        .await?;
    Ok(json!({
        "id": notification.id, "kind": notification.kind, "title": notification.title,
        "body": notification.body, "actor_user_id": notification.actor_user_id,
        "actor_display_name": notification.actor_display_name,
        "subject": notification.subject, "data": notification.data,
        "read": notification.read, "created_at": notification.created_at,
    }))
}

pub(super) async fn mark_notifications_read(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let read = arguments
        .get("read")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let updated = repository
        .set_notifications_read(actor, &notification_ids(&arguments)?, read)
        .await?;
    Ok(json!({"updated": updated, "read": read}))
}

pub(super) async fn mark_all_notifications_read(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let _: EmptyInput = decode(arguments)?;
    Ok(json!({"updated": repository.mark_all_notifications_read(actor, None).await?}))
}

pub(super) async fn delete_notifications(
    repository: &AttricatRepository,
    actor: Uuid,
    arguments: Value,
) -> Result<Value, ToolError> {
    let deleted = repository
        .delete_notifications(actor, &notification_ids(&arguments)?)
        .await?;
    Ok(json!({"deleted": deleted}))
}

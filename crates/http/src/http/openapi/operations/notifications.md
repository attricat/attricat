# Notifications

Every route acts on your own [inbox](/guides/inbox/) in the current workspace and needs only an active membership. Another member's notification returns `404`.

Each notification has `id`, `kind` (for example `record.assigned`), a plain-text `title`, an optional `body`, the actor, an optional `subject` (`{"kind": "record" | "agent_conversation" | "rule", "id"}`), kind-specific `data`, `read`, `read_at`, and `created_at`. New kinds can appear; show `title` for kinds you do not recognize.

## GET /notifications

List your notifications

Newest first, 30 per page, with `unread_count`. `unread_only=true` skips read ones.

## GET /notifications/unread-count

Count your unread notifications

Returns `{"count"}`.

## GET /notifications/{notification_id}

Read a notification

## PATCH /notifications/{notification_id}

Mark a notification read or unread

Takes `{"read": true}` or `{"read": false}`.

## DELETE /notifications/{notification_id}

Delete a notification

Deletes it permanently.

## POST /notifications/read-all

Mark every notification read

Optional `{"up_to": "<RFC 3339>"}` keeps later ones unread. Returns `{"updated"}`.

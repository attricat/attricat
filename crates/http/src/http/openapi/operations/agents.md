# Agents

Conversations with the agent, its runs, and the approvals it asks for. While the deployment operator has agents off for the workspace, these routes return `403 agents_disabled`.

## POST /agent/conversations

Start a conversation

Creates a conversation, optionally about a record (`record_id`, `context_id`).

## GET /agent/conversations/search

Search conversations

Pages of conversations, newest first. `q` matches titles and user messages. Lists conversations not about a record unless `scope=all`; `record_id` (and optionally `context_id`) lists the conversations about one record.

## GET /agent/conversations/{conversation_id}

Read a conversation

## PATCH /agent/conversations/{conversation_id}

Rename a conversation

## DELETE /agent/conversations/{conversation_id}

Archive a conversation

## PUT /agent/conversations/{conversation_id}/auto-approval

Turn automatic approval on or off

`{"enabled": true}` approves the agent's changes in a conversation about a record automatically, on your behalf. Turning it on needs `records.write` on the record; anyone who can read the conversation can turn it off.

## GET /agent/conversations/{conversation_id}/messages

List a conversation's messages

## POST /agent/conversations/{conversation_id}/messages

Send a message

Posting a message starts a run.

## POST /agent/conversations/{conversation_id}/uploads

Upload an attachment

## GET /agent/conversations/{conversation_id}/runs

List a conversation's runs

## GET /agent/runs/{run_id}

Read a run

One run and its status.

## GET /agent/runs/{run_id}/events

Follow a run

Server-sent events. Reconnect with `Last-Event-ID`.

## GET /agent/approvals

List pending approvals

## POST /agent/tool-calls/{tool_call_id}/approve

Approve a tool call

`409 approval_already_decided` when it was already approved or rejected.

## POST /agent/tool-calls/{tool_call_id}/reject

Reject a tool call

`409 approval_already_decided` when it was already approved or rejected.

## POST /agent/smart-fill

Suggest values for a record

Suggests values for a record's fields from text and attachments, without saving them: `{"record_id", "context_id", "is_default_context", "content", "conversation_id"?, "draft_values"?, "attachment_ids"?}`. Returns `{"fields", "explanation"}`.

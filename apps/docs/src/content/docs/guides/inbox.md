---
title: Inbox and notifications
description: See what changed for you in a workspace, mark notifications as read, and delete the ones you no longer need.
---

Your inbox collects notifications about things that concern you in the current workspace. Each workspace has its own inbox, and nobody else can see yours.

## What you are notified about

| Notification | When |
| --- | --- |
| **Assigned to a record** | Someone assigns you, or a team you belong to, to a record through a user or team attribute. Saving a record without changing the assignment does not notify you again. |
| **New comment** | Someone comments on a record you are assigned to (directly or through a team) or have commented on before. The notification shows the start of the comment. |
| **Mentioned in a comment** | Someone mentions you in a comment, or edits their comment to add a mention of you. You get this instead of *New comment* for that comment. |
| **Agent needs approval** | An agent run you started is waiting for you to approve a change. |
| **Agent run failed** | An agent run you started failed or was interrupted. |
| **Agent token budget** | The workspace has used 80% of its monthly [agent token budget](/guides/agents/#usage), and again when it has used all of it. Sent to workspace owners. |
| **Usage limit** | The workspace's records or file storage reach 80% of their [limit](/operate/workspaces/#usage), and again at 100%. Sent to members with the `usage.read` permission, owners and admins by default. |
| **Added to a team** | Someone adds you to a team. |
| **Invitation accepted** | Someone you invited joins the workspace. |
| **Rule no longer fits** | Someone publishes a blueprint revision that an enabled [data quality rule](/builders/rules/#rules-and-blueprint-revisions) does not fit, so the rule skips its records. Sent to members with the `rules.manage` permission; it opens the rule. |

You are never notified about your own actions. Notifications about a record only reach you if you can open that record.

## Open your inbox

Choose **Inbox** in the sidebar. The badge on the icon shows how many notifications you have not read yet; it updates every 30 seconds.

The inbox lists notifications newest first. Unread notifications are bold and marked with a dot. Use the **Unread (*N*)** tab to see only those.

Select a notification about a record, an agent conversation, or a rule to open it. Comment and mention notifications open the record's **Comments** tab. Opening a notification marks it as read. Notifications such as *Added to a team* are messages only and do not open anything.

## Mark as read or unread

- **Mark as read** (open envelope) on a notification marks it read without opening it.
- **Mark as unread** (closed envelope) keeps it as a reminder.
- **Mark all as read** at the top marks every unread notification read. Notifications that arrive after you opened the inbox stay unread.

## Delete notifications

**Delete permanently** (bin) removes a notification. Deleting cannot be undone.

## Use the inbox from the CLI, API, or an agent

- The [CLI](/reference/cli/#notifications) has `acli notification` commands.
- The [API](/reference/api-operations/operations/tags/notifications/) has the `/notifications` routes.
- An [agent](/guides/agents/) can list your notifications and read one in full, and with your approval mark notifications as read or unread, or delete them.

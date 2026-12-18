---
title: Agents and approvals
description: Ask an AI agent to inspect and change your catalog, and approve the changes it proposes.
---

The Attricat agent is a conversational assistant that can read your catalog and propose changes to it. It can look up records, check blueprints, search, and review data health without asking. Any change it wants to make stops and waits for a person to approve it, unless you let it [change a record without asking](#auto-approve-changes-to-a-record).

Agents are optional. Until an administrator [configures an AI provider](/reference/configuration/#agents), the agent controls stay disabled, and their tooltips say why. If your hosting provider turns agents off for your workspace, the agent controls are hidden instead, and the **Agent** tab of **Manage → Workspace** says so.

## Start a conversation

Open **Agents** in the sidebar, choose **New conversation**, and describe what you want. The conversation is named after your first message, and Attricat may replace that name with a generated title shortly after. To change it, choose **Change conversation title**.

You can also start a conversation from:

- **Ask about this record** on a record page. These conversations are listed on the record's **Agents** tab; turn on **Show record conversations** to include them in the **Agents** list;
- **Send to agent conversation** after selecting records in the Explorer.

Attach files with **Add files**, up to 16 per message. Images up to 5 MiB are sent to the provider so the agent can see them. The agent also reads the text of PDF, Word (`.docx`) and Excel (`.xlsx`) files: a short document is included with your message, and the agent reads a longer one page by page or sheet by sheet. Other files are described by name and type, and the agent can open them with its file tools.

The agent reads text, not pictures of text. It cannot read a scanned PDF without a text layer or a password-protected file, and tells you so. From a spreadsheet it reads the values Excel last calculated, not the formulas. Very large documents are read up to a size limit.

Every request sends the whole conversation to the provider. If it grows past what the model accepts, the conversation says **This conversation is too long for the model. Start a new conversation to continue.** Further messages there would fail the same way, so start a new one.

## What the agent can do

The agent acts as you. It can only see and change what your role allows.

**Without approval** it can:

- list and read blueprints, contexts, records, and their history;
- look up workspace users and teams to fill in user or team attributes;
- search records and read saved searches;
- preview a record or blueprint migration;
- link to the page of the app it is talking about, such as a blueprint's migrations;
- read data health, rule findings and runs, workflow runs, and rule and workflow definitions;
- check a draft rule or workflow definition;
- view images and read text, PDF, Word and Excel files in the workspace;
- explain why extension work failed, from failed runs and rejected event deliveries (with `extensions.read` and `records.read`);
- read extension operation runs and connector jobs (with `extensions.manage`);
- list the [actions extensions offer](#extension-actions) for records, and follow the runs it started for you;
- explain a record's status transitions, approvals, and retention holds;
- read a record's comments;
- read your [inbox](/guides/inbox/).

**With your approval** it can:

- create blueprints and blueprint revisions, and publish blueprints;
- migrate every record of a blueprint to a newer revision, as **Migrate compatible records** does (with `blueprints.publish`);
- create, update, migrate, and delete records; set, remove, and restore values; change relationships; link files;
- apply several record changes together as one batch;
- set the same values on many records with one approval;
- update system tags and metadata;
- publish and unpublish records;
- create, update, and delete contexts;
- duplicate records;
- add comments to records, and mention people in them, which notifies them;
- acknowledge rule findings (with `rules.manage`);
- run an [extension's action](#extension-actions) on records;
- create and update saved searches;
- mark notifications in your inbox as read or unread, or delete them.

It cannot create or change rules, and cannot manage workflows, extensions, members, or roles.

## Approve or reject

When the agent wants to change something, the conversation shows **Approval needed** with the tool it wants to use. Expand **Show proposed input JSON** to see exactly what it will send.

- **Approve** runs that one change. When it runs, Attricat checks your permissions again, so approval never lets the agent do more than you could.
- **Reject** stops it. Tell the agent what to do differently.

A decision is final. Approving twice never runs a change twice.

Read proposals carefully. Replacing relationships sets the complete list for that attribute and context; an empty list removes every link.

### Auto-approve changes to a record

In a conversation about a record, you can switch on **Auto-approve changes within this conversation**. For the messages you send, the agent then changes that record's fields, relationships, tags, files and comments without asking. Deleting, publishing, or upgrading the record, and changes to other records, still need your approval.

Switching it on needs permission to edit the record. It covers the messages of one person at a time: if someone else has it on, switching it on moves it to your messages. Anyone who can read the conversation can switch it off.

### Changes to several records

When one request changes several records, such as releasing a new revision and superseding the previous one, the agent proposes a single **batch** (`apply_record_batch`). The approval summary lists every step in order. You approve the batch once, and it is saved completely or not at all: if one step fails, for example because a record changed in the meantime, nothing is saved and the agent is told which step failed.

### The same edit on many records

When you ask for the same value change on many records, such as *set the season to Spring on every Acme product*, the agent proposes one **bulk edit** (`bulk_set_record_values`). It picks the records either by listing them or with a search filter.

When the agent proposes it, Attricat turns the filter into a fixed list of records, and you approve that list. The approval card shows a summary such as *Set Brand, Season on 412 Product records* and a table of record names with each current and proposed value: the first 20 records, then **Show all *N* records**. A record that someone else saves after the proposal is not overwritten; it fails as changed in the meantime.

Unlike a batch, a bulk edit is not all-or-nothing:

- After you approve, records change one at a time, and the conversation shows the progress.
- Each record is checked against your permissions as it changes, and audited like your own edit.
- The edit **stops at the first record that fails**. Records before it keep their changes, and records after it are not changed. Attricat leaves a comment on the failed record, signed **Attricat** with a **System** badge, with the error and a link to the conversation.
- The result lists the records that changed, the one that failed and why, and the ones that were not changed, with links to each.

Bulk edits cannot change status attributes, relationships, or files. A proposal that selects more records than the workspace allows (500 by default) is not offered for approval; the agent narrows it or splits it instead.

Use a batch when the changes must succeed or fail together, and a bulk edit when you want the same change on many records and can fix a failed record afterwards.

### Extension actions

Installed extensions add [actions](/guides/explore/#extension-actions-and-runs) to record pages and the Explorer, such as checking or exporting records. An administrator can let the agent run an extension's actions by granting that extension the `agent.actions` permission in **Manage → Extensions**. Ask for an action by what it does, for example *check the formulas on this record*.

The agent only sees actions the app would offer you for those records, and running one always needs your approval, even with auto-approval on. The approval names the action, its extension and the records, and shows the extension's own confirmation question when it has one.

- An action that answers at once reports the extension's message in the conversation. It needs permission to edit records across the workspace, as it does in the app.
- An action that works in the background starts a run under **Profile → Extension runs**. The agent can read the run's status and report records that failed, and you download its results there.
- The agent cannot run an action that opens a dialog or asks for a file. It tells you where to find it instead.

What an action does is up to its extension. The agent runs it as you, so it changes only what you could change by choosing the action yourself.

## When a change is refused

Changes made through the agent go through the same validation as your own edits, and the server refuses them for the same reasons. When an approved change is refused, nothing is saved. The agent explains why rather than retrying, and proposes a corrected change if one makes sense, which needs your approval again.

- **Checks and rules.** A failing check (`record_check_failed`), status transition condition (`transition_conditions_unmet`), enforcing rule (`rule_violation`), or channel's required checks (`publication_checks_failed`) refuse the change. The agent explains which checks failed. To explain why a status option is blocked or a record cannot be published yet, it can read the record's status transitions and publication readiness.
- **Unique keys.** If another record already has the same part number or document number, Attricat refuses the change and tells the agent which record holds it. It should show you that record and ask whether to update it or use a different value, not retry.
- **Hierarchies.** A link that would make a record its own ancestor, such as a location inside itself, is refused with the path of the loop.
- **Allowed targets.** A relationship can only link to the blueprints it lists.
- **Publishing constraints.** Publishing a blueprint that adds a unique key or hierarchy fails if existing records break it; the agent lists them so you can fix them first.
- **Controlled records.** Blueprints can restrict who makes a status transition, lock finalized records, and tie approvals to reviewed content, and the agent follows the same rules as you. Attricat refuses changes to a locked record, or a transition you are not permitted to make, and says why. The agent can show which transitions you may make, who must act, and which correction transition unlocks the record. The agent cannot unlock a record itself. When no transition out is open to you, it points you to an owner or administrator, who can use **Unlock…** on the record page.
- A transition that must be made by a different person than an earlier one counts you as the person, because the change runs as you when you approve it.
- If a proposed edit touches approved content, approving it voids the approval and returns the record to an earlier status in the same change.

## Where changes show up

Changes made through the agent are audited like your own edits. On a record's **Changes** page and in **Manage → Activity / Audit log**, they show the agent run, the tool, the approval decision, and who approved.

## Data sent to the provider

Every request to the AI provider includes the conversation so far and the results of the agent's tools, which can contain catalog data. Choose a provider whose data retention terms suit your catalog. Attricat stores the conversation, but not the provider's raw responses or credentials.

## Permissions

Using agents needs `agents.run`, which the owner and admin roles have by default. Grant it to people who should be able to request changes this way.

### Bulk edit approvals

People with `agents.manage` (by default the owner and admin roles) choose how bulk edits are approved in **Manage → Workspace management → Agent**, with `acli workspace agent set`, or through `PUT /workspace/agent-settings`:

- **Approve once per proposal** (the default): one approval covers every record a bulk edit lists.
- **Approve each record**: the agent is not offered bulk edits, so it proposes each record's change separately and each needs its own approval.

**Records per bulk edit** limits how many records one proposal can change, from 1 to 5,000 (500 by default).

## Usage

**Manage → Workspace management → Agent** also shows what the agent used each month to people with `agents.manage`: requests, model calls, input and output tokens, and tool calls, in total, by member and by model. Months are calendar months in UTC, and tokens are the ones your AI provider reported. With Chat Completions, the provider reports them in streamed replies only if your deployment sets `LLM_STREAM_USAGE`; see the [configuration reference](/reference/configuration/). The same report is available through `GET /workspace/agent-usage`.

Your deployment's operator may give the workspace a monthly token budget. The page then shows how much of it is used. Owners get a notification when the month reaches 80% of the budget and again at 100%. From then until the next month, new agent requests and form suggestions are refused with a message saying the budget is used up, while requests that already started finish.

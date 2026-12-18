---
title: Permissions reference
description: Every workspace permission, what it allows, and which built-in roles have it.
---

Permissions are granted through roles. See [Workspace administration](/operate/workspaces/#roles) for roles and scopes.

Permissions for records are named `records.*`, as in the API.

A missing or expired sign-in returns `401`. A signed-in person without the permission gets `403`, and the response does not reveal whether the target exists.

| Permission | Allows | owner | admin | editor | viewer |
| --- | --- | :-: | :-: | :-: | :-: |
| `workspace.manage` | Workspace lifecycle, ownership transfer, single sign-on and members' links to it, the two-step login requirement, catalog reset, and workspace exports. | ✓ | | | |
| `members.manage` | Members, invitations, user creation, and teams (`/workspace/teams`, `acli team`). | ✓ | ✓ | | |
| `roles.grant` | Granting and revoking roles. Needed together with `members.manage`. | ✓ | ✓ | | |
| `roles.manage` | Custom roles; listing and replaying dead-letter event deliveries. | ✓ | ✓ | | |
| `tokens.manage` | Creating and revoking your personal API tokens. | ✓ | ✓ | | |
| `workspace_navigation.manage` | Explorer sidebar shortcuts. | ✓ | ✓ | | |
| `tag_colors.manage` | The colors of record system tags. | ✓ | ✓ | | |
| `usage.read` | Workspace [usage](/operate/workspaces/#usage) against its limits, and usage warnings. | ✓ | ✓ | | |
| `audit.read` | The audit log. | ✓ | ✓ | | |
| `blueprints.read` | Blueprints and reusable attributes. | ✓ | ✓ | ✓ | ✓ |
| `blueprints.write` | Creating blueprint drafts and revisions; reusable attributes. | ✓ | ✓ | ✓ | |
| `blueprints.publish` | Publishing blueprint revisions; archiving and restoring blueprints; raising the counters of generated attributes. | ✓ | ✓ | | |
| `records.read` | Records, search, saved searches, files, and history; the user and team directory for assignments (`GET /directory`, `acli directory list`), which lists member names and email addresses, and each member's profile with their teams (`GET /directory/users/{user_id}`). | ✓ | ✓ | ✓ | ✓ |
| `records.write` | Creating and editing records, uploading files, migrating records, attaching reusable attributes, running extension commands from the UI. | ✓ | ✓ | ✓ | |
| `records.delete` | Deleting records. | ✓ | ✓ | ✓ | |
| `records.publish` | Publishing and unpublishing records to channels. | ✓ | ✓ | | |
| `contexts.read` | Contexts and publication channels. | ✓ | ✓ | ✓ | ✓ |
| `contexts.write` | Creating, changing, and deleting contexts; enabling publication channels. | ✓ | ✓ | ✓ | |
| `data_health.read` | Data health, background processing, and the running build (`GET /system/health`); export status counts and the Explorer's **Export status** filter. | ✓ | ✓ | ✓ | ✓ |
| `agents.run` | Agent conversations and approvals. | ✓ | ✓ | | |
| `agents.manage` | How the agent proposes and applies changes, such as how its bulk edits are approved (`GET`/`PUT /workspace/agent-settings`, `acli workspace agent set`), and what the agent used each month (`GET /workspace/agent-usage`). | ✓ | ✓ | | |
| `rules.read` | Rules, runs, and findings. | ✓ | ✓ | | |
| `rules.manage` | Creating, changing, enabling, and running rules; acknowledging findings. | ✓ | ✓ | | |
| `workflows.read` | Workflows and run history. | ✓ | ✓ | | |
| `workflows.manage` | Creating, publishing, enabling, running, and replaying workflows. | ✓ | ✓ | | |
| `extensions.read` | Browsing extension registries and installed extensions, with their export status, connections (without secrets), and request budgets. | ✓ | ✓ | | |
| `extensions.manage` | Installing, configuring, granting, enabling, and removing extensions; registries, layout, secrets, operations, and connector jobs; connections, request budgets, export retries, and resyncs. | ✓ | ✓ | | |
| `solution_packs.manage` | Installing, inspecting, planning, applying, and undoing solution packs; presentation assets. | ✓ | ✓ | | |
| `files.hold` | Placing and releasing explicit retention holds on files. | ✓ | ✓ | | |
| `records.unlock` | Overriding status controls: unlocking a record whose status locks it, to any status, outside the blueprint's transitions, and making a transition that separation of duties would leave to someone else. | ✓ | ✓ | | |

## Status transitions

A blueprint status can require a permission or role for a transition, or a different person than made an earlier one, on top of `records.write` and for every writer; locked records refuse changes whatever the writer's permissions, until their status changes. Holders of `records.unlock` can change a locking status to any option and are exempt from separation of duties. See [Control a record's lifecycle](/builders/validation/#control-a-records-lifecycle).

## Attribute visibility

Permissions apply to whole records. Anyone who can read a record can read every attribute value it has, in every context, including value history and the changes it shows. Search, filters, display labels, agent tools, and extensions see the same values. You cannot hide single attributes, such as a valuation or provenance notes, from people who can read the rest of the record.

To keep sensitive details from some people, store them in a separate blueprint linked to the record, and grant `records.read` on that blueprint only to the people who need it. Keep in mind:

- Grants on a single blueprint do not include search, filters, or saved searches. Those need a workspace-wide grant, and a workspace-wide grant reads every blueprint.
- Relationship lists and previews on a readable record can show the linked record's display label and values. Keep the sensitive blueprint's fields out of the readable blueprint's views and out of its `dropdown_option` label.
- Extensions, workflows, and connector exports read all data.

## Personal API tokens

A token carries its own list of permissions. Each request is allowed only if both the token and its owner's current roles allow it. Granting or revoking roles through a token needs both `members.manage` and `roles.grant` on the token.

## Agents

The agent acts with the permissions of the person who started the conversation, checked again when each approved change runs. See [Agents and approvals](/guides/agents/).

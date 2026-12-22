# Workspace and access

Members, roles, teams, invitations, the workspace's settings, its identity provider, usage and exports.

In a [demo workspace](/reference/api/#demo-workspaces), changes to members, role grants, ownership, invitations, users, single sign-on and the two-step requirement return `403 disabled_in_demo`.

## GET /workspace/members

List members

Members and their role grants.

## PUT /workspace/members/{member_id}

Activate or deactivate a member

## POST /workspace/members/{member_id}/grants

Grant a member a role

## DELETE /workspace/members/{member_id}/grants/{grant_id}

Revoke a member's role grant

## POST /workspace/members/{member_id}/transfer-ownership

Transfer ownership

Transfers ownership to an active member. Owners only.

## DELETE /workspace/members/{member_id}/identity

Unlink a member from the identity provider

Needs `workspace.manage`.

## GET /workspace/roles

List roles

## POST /workspace/roles

Create a role

## PUT /workspace/roles/{role_id}

Update a role

Built-in roles cannot be changed.

## POST /workspace/roles/{role_id}/duplicate

Duplicate a role

## POST /workspace/roles/{role_id}/retire

Retire a role

Retires a custom role, optionally replacing its grants with another role.

## GET /workspace/permissions

List the permissions roles can hold

## GET /workspace/assignable-roles

List the roles you can assign

## GET /workspace/token-permissions

List the permissions your tokens can hold

## GET /workspace/grant-targets/{scope_type}

List what a grant can be scoped to

## GET /workspace/invitations

List invitations

## POST /workspace/invitations

Invite someone

## DELETE /workspace/invitations/{invitation_id}

Withdraw an invitation

## POST /workspace/invitations/accept

Accept an invitation

Takes the invitation's `secret`, as the signed-in account it was meant for.

## POST /workspace/users

Create a user

## GET /workspace/teams

List teams

Needs `members.manage`.

## POST /workspace/teams

Create a team

Needs `members.manage`. A name in use returns `409 code_taken` with `details.resource` `team`.

## PATCH /workspace/teams/{team_id}

Change a team

Takes `name` and/or `member_user_ids`, which replaces every member. Needs `members.manage`.

## DELETE /workspace/teams/{team_id}

Delete a team

Needs `members.manage`.

## GET /directory

List users and teams

Users and teams that user or team attributes can reference. Needs `records.read`.

## GET /directory/users/{user_id}

Read a member's profile

One workspace member's profile with their teams. Needs `records.read`.

## GET /workspace/two-step-requirement

Read the two-step login requirement

Returns `required` and `members_without_two_step`. Needs `workspace.manage`.

## PUT /workspace/two-step-requirement

Set the two-step login requirement

`{"required"}`: whether every member who signs in with a password needs two-step login. Needs `workspace.manage` and an active owner, and turning it on needs that owner to use two-step login (`409 two_step_not_enabled`). Returns `required` and `members_without_two_step`.

## GET /workspace/identity-provider

Read the identity provider

The workspace's OpenID Connect provider. Needs `workspace.manage`. `redirect_uri` in each response is the address to register with the provider; no response includes the client secret.

## PUT /workspace/identity-provider

Set the identity provider

Takes `issuer`, `client_id`, `display_name`, and `client_secret`. The secret is required for a new provider, issuer, or client ID. Needs `workspace.manage`.

A new provider is unverified and off. Changing the issuer or client ID makes it unverified and off again and restores password sign-in for everyone.

## PATCH /workspace/identity-provider

Enable or restrict the identity provider

`{"enabled": true}` works only after a test sign-in, and `{"password_sign_in": "owners"}` needs an enabled provider. Needs `workspace.manage`.

## DELETE /workspace/identity-provider

Remove the identity provider

Needs `workspace.manage`.

## GET /workspace/navigation

Read the sidebar shortcuts

## PUT /workspace/navigation

Replace the sidebar shortcuts

## GET /workspace/agent-settings

Read the agent settings

How agent bulk edits are approved. Needs `agents.manage`.

## PUT /workspace/agent-settings

Replace the agent settings

`{"bulk_edits": "per_proposal" | "per_record", "bulk_edit_max_records": 1–5000}`. Needs `agents.manage`.

## GET /workspace/agent-usage

Read the agent's usage

The agent's runs, model calls, tokens and tool calls in one UTC month, in total, by model and by member, with the monthly token budget. `?month=YYYY-MM`, the current month by default. Needs `agents.manage`.

## GET /workspace/usage

Read the workspace's usage

The workspace's [usage](/operate/workspaces/#usage) against its limits: `{"records", "files", "reconciled_at"}`, each meter with `used`, `limit`, `allowed`, `state`, `exceeded_at` and `grace_ends_at`. Needs `usage.read`.

## GET /workspace/tag-colors

Read system tag colors

Returns `{"defaults": {tag: color}, "overrides": {tag: color}}`; a tag's color is its override, else its default. Needs `records.read`.

## PATCH /workspace/tag-colors

Change system tag colors

Takes `{"set": {tag: color}, "reset": [tag]}` and returns the result. Colors: `gray`, `blue`, `teal`, `green`, `yellow`, `orange`, `red`, `purple`, `pink`. Needs `tag_colors.manage`.

## POST /workspace/catalog-reset

Reset the catalog

Returns the workspace's catalog to that of a new workspace; see [Start over](/builders/solution-packs/#start-over). Needs `workspace.manage`.

Takes `{"dry_run": bool, "confirm": login_identifier}`. Without `dry_run`, `confirm` must equal the workspace's login identifier, otherwise the request fails with `catalog_reset_not_confirmed`. Unless the server runs with `ATTRICAT_SETUP_MODE=true`, only the dry run is allowed (`403 setup_mode_required`).

Returns `{"dry_run": bool, "deleted": {table: rows}, "updated": {table: rows}}`; a dry run changes nothing.

## GET /workspace/exports

List workspace exports

The workspace's 20 most recent [exports](/operate/workspaces/#export-the-workspace). Needs `workspace.manage`.

## POST /workspace/exports

Start a workspace export

Returns `202` with the new export, or `200` with the one already running. Needs `workspace.manage`.

## GET /workspace/exports/{workspace_export_id}

Read a workspace export

One export with its `status` (`queued`, `running`, `ready`, `failed`, `expired`), progress (`records_done` of `records_total`, `files_done` of `files_total`, `bytes_written`) and `expires_at`. Needs `workspace.manage`.

## GET /workspace/exports/{workspace_export_id}/download

Download a workspace export

Downloads a `ready` export as a ZIP archive, with `Range` support. `409 workspace_export_not_ready` otherwise. Needs `workspace.manage`.

## GET /audit-events

List audit events

The workspace's audit log.

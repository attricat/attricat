# Operator

These routes run the deployment rather than one workspace, and exist only when the `operator_api_token` secret is set. They accept only `Authorization: Bearer <operator token>`: personal tokens and browser sessions are refused, and the operator token works nowhere else. Block `/api/operator` at your proxy so that only trusted networks reach it. The whole-deployment switch `ATTRICAT_DEMO_MODE` turns the operator API off.

Every workspace response has a `state`: `active`, `suspended`, or `deleting`, with `suspended_at`; see [Suspend and delete a workspace](/operate/workspaces/#suspend-and-delete-a-workspace) for what each does. It also includes `usage`, the same as `GET /workspace/usage` returns to the workspace's administrators: for `records` and `files` (in bytes), `used`, `limit`, `allowed`, `state` (`ok`, `warning`, `over_limit` or `blocked`), `exceeded_at` and `grace_ends_at`.

## GET /operator/workspaces

List workspaces

Oldest first.

## PUT /operator/workspaces/{workspace_id}

Create a workspace

Creates a workspace from `name`, `login_identifier`, `owner_email`, and optional `owner_display_name`, and invites its owner.

You generate the workspace UUID, so a retry is safe: `201` means it was created, `200` means an identical earlier request stands and any unfinished step was completed, and `409 workspace_conflict` means the ID exists with other values. `409 login_identifier_taken` means another workspace holds the identifier. Attricat does not check that you own an identifier's domain, and an identifier cannot change, so check ownership first.

A new workspace has no owner until someone accepts the seven-day invitation, and being named grants nothing before that. If the email fails, the invitation is withdrawn and the response is `502 invitation_delivery_failed`, so repeat the request.

## GET /operator/workspaces/{workspace_id}

Read a workspace

With `has_active_owner` and `owner_invitation_expires_at`.

## DELETE /operator/workspaces/{workspace_id}

Delete a suspended workspace

Starts deleting a suspended workspace and returns the deletion.

## GET /operator/workspaces/{workspace_id}/deletion

Read a deletion's progress

Also after it finished. The response has `workspace_id`, `phase` (`rows`, `objects`, then `completed`), `requested_by`, `requested_at`, `completed_at`, `rows_deleted`, `objects_deleted`, `objects_remaining`, `users_deleted`, `attempts`, `last_error_code`, and `last_error_at`.

## POST /operator/workspaces/{workspace_id}/suspend

Suspend a workspace

Nobody can use a suspended workspace until it is resumed; its members get `403 workspace_suspended`.

## POST /operator/workspaces/{workspace_id}/resume

Resume a suspended workspace

## POST /operator/workspaces/{workspace_id}/owner-invitation

Replace the owner invitation

Optionally with a new `owner_email` or `owner_display_name`, while the workspace has no active owner. Otherwise returns `409 workspace_owner_exists`.

## GET /operator/workspaces/{workspace_id}/controls

Read a workspace's controls

Returns `{"extension_allowlist", "agents_enabled", "demo"}`. A new workspace has `{"extension_allowlist": null, "agents_enabled": true, "demo": false}`, which works exactly like a self-hosted installation.

## PUT /operator/workspaces/{workspace_id}/controls

Replace a workspace's controls

Takes every field and replaces them all.

- `extension_allowlist` is `null` for no allowlist, or up to 500 extension IDs; an empty list allows none. The workspace cannot install, upload, upgrade or enable an extension the list leaves out (`403 extension_not_allowed`). An installed extension taken off the list stops running, but keeps its settings, grants and data, and runs again once it is back on the list.
- `agents_enabled: false` turns agents off: every `/agent` route returns `403 agents_disabled`, queued runs fail instead of starting, and the web app hides agents. Conversations are kept.
- `demo: true` makes the workspace a [public demo](/reference/api/#demo-workspaces). Other workspaces are unaffected. Demo cannot be turned off while a workspace has sample accounts (`409 demo_sample_accounts_exist`).

Changes appear in the workspace's audit log as `workspace.controls.update`.

## GET /operator/workspaces/{workspace_id}/sample-accounts

Read a demo workspace's sample accounts

The accounts and their password.

## PUT /operator/workspaces/{workspace_id}/sample-accounts

Give a demo workspace sample accounts

Gives a demo workspace the accounts `viewer@<identifier>`, `editor@<identifier>` and `admin@<identifier>`, with that built-in role, where `<identifier>` is the workspace's sign-in identifier. Send `{"password": "..."}`, or `{}` to have one generated; the response lists the accounts and the password.

The sign-in page at `/login/<identifier>` then offers them, with the editor selected. No other workspace's sign-in page shows them. A sample account cannot be a member of another workspace: the request returns `409 sample_account_taken` when an address belongs to someone in another workspace, and a sample account cannot accept another workspace's invitation.

## DELETE /operator/workspaces/{workspace_id}/sample-accounts

Withdraw a demo workspace's sample accounts

## POST /operator/workspaces/{workspace_id}/demo-reset

Reset a demo workspace

Returns a [demo workspace](/reference/api/#demo-workspaces) to its starting state, for example from a timer. The body is `{"solution_pack": {"pack_id", "include_sample_data"}}`, naming a pack of the catalog, or `{"solution_pack": null}` for an empty workspace.

It deletes the catalog as a [catalog reset](/builders/solution-packs/#start-over) does, with every agent conversation, revokes the sample accounts' API tokens and clears their names, preferences and avatars, then installs the pack again. Poll the returned `solution_pack_install` until it finishes. Roles, teams, installed extensions and workspace settings outside the catalog stay.

A reset while the previous install still runs returns `409 solution_pack_install_running`, and a workspace that is not a demo returns `409 workspace_not_demo`.

## DELETE /operator/workspaces/{workspace_id}/members/{user_id}/two-step

Remove a member's two-step login

For someone who lost their app and recovery codes. It belongs to the account, so it changes every workspace the account is in. `404` for someone who is not a member, `409 two_step_not_enabled` without one.

## GET /operator/workspaces/{workspace_id}/sign-in-domains

Read a workspace's sign-in domains

`{"domains": [...]}`, the email domains whose single sign-on starts in this workspace.

## PUT /operator/workspaces/{workspace_id}/sign-in-domains

Replace a workspace's sign-in domains

`{"domains": [...]}`, at most 50. Domains are lowercased and deduplicated; `422 invalid_sign_in_domain` for one that is not a domain name, `409 sign_in_domain_taken` when another workspace has it.

## PUT /operator/workspaces/{workspace_id}/usage-limits

Set a workspace's usage limits

Sets `record_limit` and `file_bytes_limit` (in bytes). A missing or `null` limit is unlimited.

After a limit is first exceeded, the workspace may use 10% more for 30 days; then creating records fails with `409 record_limit_reached`, or uploading with `409 file_storage_limit_reached`. Attricat never changes a limit on its own.

## PUT /operator/workspaces/{workspace_id}/billing-contact

Name a workspace's billing contact

`{"email"}`: names whoever pays for the workspace, or `null` for nobody. That person cannot delete their own account until billing is in someone else's name.

## GET /operator/workspaces/{workspace_id}/agent-usage

Read a workspace's agent usage

The workspace's agent usage in one month, as `GET /workspace/agent-usage` reports it, for invoicing.

## GET /operator/workspaces/{workspace_id}/agent-budget

Read a workspace's agent budget

## PUT /operator/workspaces/{workspace_id}/agent-budget

Set a workspace's agent budget

`{"monthly_token_budget": 2000000}`, or `null` for none. The field is required.

Without a budget, which is the default, agent use is unlimited. With one, new agent requests are refused with `409 agent_token_budget_reached` once the month's input and output tokens reach it, while runs already started finish. See [agent usage](/guides/agents/#usage).

## POST /operator/accounts/erase

Delete a person's account

`{"email"}`: deletes a person's account in every workspace at their request, as [Deleting your account](/operate/workspaces/#deleting-your-account) describes. Answers with `billing_contact_workspaces`, the workspaces the address was the billing contact of. `404` for an address no person's account holds; `409 account_sole_owner` while the account is a workspace's only owner.

## GET /operator/solution-packs/catalog

List the packs the deployment offers

The reviewed [solution packs](/builders/solution-packs/) in the directory `SOLUTION_PACK_CATALOG_DIR` names, listed in its `catalog.json`; see the [API reference](/reference/api/#solution-pack-installs) for the file.

Lists each pack's `id`, `version`, `names`, whether it has `sample_data`, `archive_sha256`, and its `prerequisites`: the packs (`id` and a semver `version` range) that must already be applied in the workspace. A workspace takes one install, so a pack with prerequisites cannot be installed this way; its install is refused with a `prerequisite_missing` conflict. Do not offer such packs at signup.

## POST /operator/workspaces/{workspace_id}/solution-pack-installs

Install a catalog pack into a workspace

`{"pack_id", "include_sample_data"}`. Plans the pack with the catalog's prefix and published blueprints, installs the extensions it needs, starts applying it and returns `201`; the remaining steps run in the background. The install's ID is the workspace's solution-pack application ID.

A workspace takes one install. Repeating the request with the same pack and sample-data choice returns the same install with `200` and continues it if it stopped. Otherwise the request is refused with `422 solution_pack_not_in_catalog`, `409 solution_pack_install_conflict` (the workspace already has a pack, or this one with the other sample-data choice), `409 solution_pack_install_blocked` (the plan has conflicts or unmet extension requirements, listed in `details.findings`), or `403 workspace_suspended`.

Installs act as the operator, because the workspace may have no owner yet: the audit log shows `solution_pack.operator_install` events with no actor user and `metadata.actor` set to `operator`. The pack's saved searches go to the workspace's longest-standing active owner or, before anyone has accepted the owner invitation, to the person it invites. They are shared with the whole workspace, and their owner can edit or delete them. If a new owner invitation names someone else before the first owner joins, the searches pass to the new invitee.

## GET /operator/workspaces/{workspace_id}/solution-pack-installs/{install_id}

Read an install's progress

Poll until `state` is no longer `running`: it reports `steps` (`total`, `completed`, `failed`, `pending`), the failed steps in `errors`, and the application's diagnostic.

## POST /operator/workspaces/{workspace_id}/solution-pack-installs/{install_id}/abandon

Abandon an install

Gives up on an install that has not completed; what it created stays, and a new install can start.

## GET /operator/workspaces/{workspace_id}/identity-provider

Read a workspace's identity provider

The same operation as `GET /workspace/identity-provider`, for the operator.

## PUT /operator/workspaces/{workspace_id}/identity-provider

Set a workspace's identity provider

The same operation as `PUT /workspace/identity-provider`, for the operator.

## PATCH /operator/workspaces/{workspace_id}/identity-provider

Enable or restrict a workspace's identity provider

The same operation as `PATCH /workspace/identity-provider`, for the operator.

## DELETE /operator/workspaces/{workspace_id}/identity-provider

Remove a workspace's identity provider

## GET /operator/workspaces/{workspace_id}/exports

List a workspace's exports

The export routes work for any workspace that is not being deleted, including a suspended one, while its members stay refused.

## POST /operator/workspaces/{workspace_id}/exports

Start a workspace's export

Starts a [workspace export](/operate/workspaces/#export-the-workspace), also while the workspace is suspended. To hand over a closed workspace's data: suspend it, start an export, poll it until its `status` is `ready`, download it, and only then delete the workspace.

The operator's exports have `requested_by: "operator"` and appear in the workspace's audit log as `workspace.export.start` and `workspace.export.download`.

## GET /operator/workspaces/{workspace_id}/exports/{workspace_export_id}

Read an export's progress

## GET /operator/workspaces/{workspace_id}/exports/{workspace_export_id}/download

Download an export

Downloads the archive once the export is `ready`.

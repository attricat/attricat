# API Reference

Most API routes exchange JSON over HTTP; successful empty responses use `204`,
and file, asset, and metrics routes return their documented content types.
Failures return a JSON `error` object with a machine-readable code and message,
alongside the HTTP status; some add an `error.details` object (see
[Errors](#errors)). Use the [CLI](cli.md) for shell automation.

The API serves its routes below `/api`; the paths in this reference are
relative to it, so `GET /blueprints` is `GET /api/blueprints`. The health
probes also answer at the root (`/health`, `/health/live`, `/health/ready`).
With `WEB_DIST_DIR` set, every other path serves the web app.

## Authorization

`GET /health`, `GET /health/live`, `GET /health/ready`, `POST /auth/discover`, `GET /auth/sample-logins`, `GET /client-config`, `POST /auth/login`,
`POST /auth/login/two-step`, `POST /auth/login/workspace`,
`POST /auth/password-reset`, `POST /auth/password-reset/inspect`,
`POST /auth/password-reset/confirm`, and
`POST /onboarding/complete` are public. Browser requests authenticate
with the opaque HttpOnly `attricat_session` cookie created by login; missing,
expired, rotated, or revoked sessions return `401`. Unsafe cookie-authenticated
requests must also supply `X-Attricat-Csrf` with the readable `attricat_csrf`
synchronizer token or receive `403`. An authenticated principal without the
required permission or scope receives `403` without revealing whether a target
exists.

Permissions come from role grants on active workspace memberships:

- Blueprint reads, writes, and publishing require `blueprints.read`,
  `blueprints.write`, and `blueprints.publish`, respectively.
- Workflow reads and management require `workflows.read` and `workflows.manage`.
- Record operations require `records.read`, `records.write`, `records.delete`,
  `records.publish`, or `records.unlock`.
- Context operations require `contexts.read` or `contexts.write`.
- Data-health inspection requires `data_health.read`.
- `/metrics` answers only to the `api_metrics_token` secret, since it covers
  every workspace.
- Event-delivery dead-letter inspection and replay, and role management, require
  `roles.manage`. A delivery's error can quote the record values it handled.
- Extension release discovery requires `extensions.read`; trusted registry
  source management requires `extensions.manage`.
- Starting an interactive extension run requires `records.read` on every
  selected record, evaluated with the caller's record-, blueprint- and
  workspace-scoped grants. The run's later catalog reads, annotation writes and
  downloads recheck the initiator's current access; value writes require
  `records.write` on the record.
- Solution-pack archive inspection, planning, application, and history require
  `solution_packs.manage`. The fixed owner and administrator roles receive this
  permission during bootstrap.

A record or blueprint-family grant on a record also covers the records that are
part of it through an [`owned_records`](blueprint-relationships.md#owned-records) attribute,
recursively, for every record route (read, write, delete); `owner_chain_cte`
in `repository/owned_records.rs` walks the owners for `RECORD_GRANTED_SQL` and
`is_granted_on`. Creating records still needs a workspace grant.

A context-subtree grant applies to its root and descendants, never its ancestors
or siblings. Browser requests use the workspace stored in the verified session.
A client workspace header cannot select a different workspace.

`POST /auth/renew` atomically rotates the browser session, `POST /auth/logout`
revokes it, and login, renew, and `GET /auth/session` return the active user identity,
preferred `time_zone` (an IANA name, or `null` to follow the client),
session-bound `workspace_id`, human-facing workspace `login_identifier`, and the
workspace's display `workspace_name`. The local
password, cookie, CSRF, expiry, and revocation contract is documented in
[Browser Authentication](authentication.md).

## Routes

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/health`, `/health/live` | Process liveness only; dependencies are deliberately not probed. |
| `GET` | `/health/ready` | Sanitized traffic-readiness check for PostgreSQL and required object storage. |
| `GET` | `/system/health` | Report the running API version and the source branch and commit it was built from (`data_health.read`). |
| `POST` | `/solution-packs/inspect` | Inspect an uploaded archive without applying it (`solution_packs.manage`); see [inspection](#solution-pack-plan-upload). |
| `GET` | `/presentation-assets` | List immutable private asset metadata (`solution_packs.manage`; `limit` 1–100, `offset` 0–10000). Use IDs for explicit `--map-asset` reuse; direct creation is unavailable. |
| `GET` | `/presentation-assets/{asset-id}` | Return same-workspace metadata only (`solution_packs.manage`); cross-workspace IDs return `404`. Use `acli presentation-asset get <uuid>`. |
| `GET` | `/presentation-assets/{asset-id}/content` | Download integrity-verified normalized bytes with immutable private caching, a digest ETag, and restrictive content headers (`solution_packs.manage`); see [presentation assets](#presentation-assets). No create/update/delete endpoint exists. |
| `POST` | `/solution-packs/plans` | Revalidate an uploaded archive and persist an immutable, workspace-scoped dry-run (`solution_packs.manage`). See [plan request and response](#solution-pack-plan-upload). |
| `GET` | `/solution-packs/plans/{plan-id}` | Read a safe summary of an immutable plan in the authenticated workspace (`solution_packs.manage`). Cross-workspace IDs return `404`. |
| `POST` | `/solution-packs/plans/{plan-id}/apply` | Start or resume one immutable application without a request body or choice flags (`solution_packs.manage`); see [apply semantics](#solution-pack-plan-upload). Refused in demo mode and demo workspaces. |
| `GET` | `/solution-packs/applications?limit=25&offset=0` | List compact, bounded, workspace-scoped application provenance without mapping snapshots, steps, or normalized resource payloads (`solution_packs.manage`; limit 1–100, offset 0–10000). |
| `GET` | `/solution-packs/applications/{application-id}` | Read safe application provenance and ordered step results (`solution_packs.manage`). Blueprint source, normalized resource payloads, archive bytes, and secrets are never returned. |
| `GET` | `/solution-packs/catalog` | List the packs the official registry offers, with the version this server would install (or `null`), their prerequisites and whether each is installed, `has_icon`, and the pack's installed version (`solution_packs.manage`). `503 solution_pack_registry_unavailable` when the registry cannot be read. |
| `GET` | `/solution-packs/catalog/{pack-id}/icon` | The SVG or PNG icon a listed pack names, read from the pack's repository like an extension's icon and cached for five minutes (`solution_packs.manage`). `404` when the pack is not listed or names no icon; `503 solution_pack_registry_unavailable` when the registry cannot be read. |
| `POST` | `/solution-packs/installs` | Plan a registry pack and the prerequisites it still needs for review, without changing the workspace (`solution_packs.manage`). Body `{"pack_id", "prefixes"?: {pack_id: prefix}, "include_sample_data"?: bool}`; returns `201` with the install in state `review` and the first pack's `plan_id`. Refused in demo mode and demo workspaces. |
| `GET` | `/solution-packs/installs` | List started installs, newest first (`solution_packs.manage`). |
| `GET` | `/solution-packs/installs/{install-id}` | Read one install: `state` (`review`, `queued`, `running`, `completed`, `failed`), diagnostic, and each pack's `state`, `plan_id`, `application_id` and step progress. |
| `POST` | `/solution-packs/installs/{install-id}/start` | Queue a reviewed or stopped install (`202`). A start of a review, or of an install paused with `solution_pack_install_review_needed`, accepts the plans shown so far. Refused in demo mode and demo workspaces. One install runs per workspace (`409 solution_pack_install_active`). |
| `GET` | `/solution-packs/applications/{application-id}/undo?include_prerequisites=false` | Preview an undo: the packs removed and kept, the resources removed (`changed` when edited since), record counts, extensions that stay, `blockers`, and a `fingerprint` (`solution_packs.manage`). |
| `POST` | `/solution-packs/applications/{application-id}/undo` | Undo with `{"fingerprint", "include_prerequisites"?}` from the preview, in one transaction. `409 solution_pack_undo_changed` when the preview no longer matches, `409 solution_pack_undo_blocked` with `details.blockers` while work outside the pack uses it, `409 solution_pack_already_undone`. Refused in demo mode and demo workspaces. See [Undo an installation](solution-packs.md#undo-an-installation). |
| `POST` | `/solution-packs/applications/{application-id}/abandon` | Permanently abandon an unfinished application, with or without sample data, and scrub its staged inputs; already committed records remain ordinary workspace data (`solution_packs.manage`). |
| `GET`, `POST` | `/solution-packs/applications/{application-id}/checks` | List bounded immutable setup-check history, or rerun the application's informational checks against current workspace state (`solution_packs.manage`). Check runs never mutate resources. |
| `GET` | `/solution-packs/applications/{application-id}/checks/{run-id}` | Read one same-workspace immutable check run and its ordered results (`solution_packs.manage`). |
| `GET`, `POST` | `/extension-registries` | List the built-in official source and workspace custom sources, or add a trusted GitHub source (`extensions.manage`). |
| `DELETE` | `/extension-registries/{id}` | Remove one workspace custom source (`extensions.manage`). |
| `GET` | `/extension-registries/discover` | Load extension metadata from configured trusted registry `registry.json` indexes (`extensions.read`). |
| `GET` | `/extension-registries/updates` | Report installed registry extensions with a newer compatible version listed in a trusted index, without calling GitHub's release API (`extensions.read`). |
| `GET` | `/extension-registries/extensions/{owner}/{repository}` | Resolve a repository listed in a current trusted index, returning its README and the non-draft, non-prerelease `.tar.zst` GitHub Release assets of the versions the index lists (`extensions.read`). |
| `GET` | `/extension-registries/extensions/{owner}/{repository}/icon` | The SVG or PNG `icon` a current trusted index names for that repository, read from its default branch, at most 64 KiB, and served sandboxed; `404` when the entry names none (`extensions.read`). |
| `GET`, `POST` | `/extensions` | List installed extensions or install a validated release the trusted index lists (`extensions.read` / `extensions.manage`). |
| `POST` | `/extensions/sideload` | Install a local `.tar.zst` archive supplied as an `application/zstd` request body. The 32 MiB archive limit and normal package validation apply; installations start disabled (`extensions.manage`). |
| `GET`, `DELETE` | `/extensions/{extension_id}` | Read an installation and its grants, or remove it (`extensions.read` / `extensions.manage`). Each grant has `destination` (the `host:port` approved with a private or configured host permission, otherwise `null`); `destinations` lists every host permission that needs an approved destination as `{host_permission_id, destination, private, host_from, approved}`, with the destination it reaches under the current configuration (`null` while the configuration names no usable origin). |
| `GET` | `/extensions/{extension_id}/lifecycle` | `?before_time=&before_id=`: the installation's lifecycle records, newest first, 50 a page, as `{items, has_more}`; continue before the last item's `created_at` and `id` (`extensions.read`). |
| `POST` | `/extensions/{extension_id}/upgrade`, `/enable`, `/disable`, `/quarantine` | Change the installed release or lifecycle state (`extensions.manage`). Every install, upgrade, configuration and lifecycle response is the complete installation that `GET /extensions` lists. |
| `PUT` | `/extensions/{extension_id}/configure` | Update validated installation configuration (`extensions.manage`). |
| `POST`; `DELETE` | `/extensions/{extension_id}/grants`; `/grants/{grant_kind}/{grant_id}` | Grant or revoke a declared extension permission (`extensions.manage`). The body is `{grant_kind, grant_id, destination?}`; a host permission that targets a private network or takes its host from configuration needs `destination`, exactly the `host:port` it reaches now (otherwise `422 extension_destination_mismatch`). Granting again with a new destination replaces the approval. |
| `GET` | `/extensions/{extension_id}/{contribution_id}/artifact` | Fetch a validated client artifact for an enabled release, with a release-scoped ETag and `Cache-Control: private, no-cache`. |
| `POST` | `/extensions/{extension_id}/{contribution_id}/storage/{release_id}` | Perform a bounded client-mediated extension storage operation. |
| `POST` | `/extensions/{extension_id}/{contribution_id}/frame-failures` | Count a frame that could not start or stopped working, `{"kind": "start_failed" \| "stopped_working"}`, in `attricat_extension_frame_failures_total`. Only enabled, installed contributions are counted, which keeps the labels bounded; others get `not_found`. Returns `204`. |
| `PUT` | `/workspace/extensions-mode` | Enable or disable extensions for the current workspace (`extensions.manage`). |
| `GET` | `/workspace/extension-allowlist` | Read the extension allowlist the [operator](#operator-api) set for the workspace, `{"extension_ids": [...]}`, or `{"extension_ids": null}` without one (`extensions.manage`). Read-only to members. |
| `GET`, `PUT` | `/workspace/extension-layout` | Read or replace the versioned, host-owned extension outlet layout (`extensions.manage`). Navigation layouts also contain a `promoted` stable-key list; built-ins cannot be referenced. |
| `GET` | `/extensions/runtime` | Return enabled, client-safe extension contributions, their stable keys, host-computed display order, navigation group, and route target for host-owned navigation links (`records.read`). Pass a published record `blueprint_id` and `blueprint_version` together to overlay that revision's record-owned extension outlets while retaining global workspace rules. |
| `GET`, `POST` | `/rules` | List rules, one item per rule with its current revision, `enabled` and the blueprint revisions it does not fit (`not_applicable`), or create a disabled rule for a blueprint and optional context (`rules.read` / `rules.manage`). See [Rules](rules.md#blueprint-revisions). |
| `GET`, `PUT` | `/rules/{rule_id}` | Read one rule like the list, or save a changed definition as its new current revision; body `{definition, accept_existing_violations?}` (`rules.read` / `rules.manage`). |
| `GET` | `/rules/{rule_id}/revisions`, `/rules/{rule_id}/revisions/{version}` | The rule's changelog, newest first, or one revision, with `created_by_user_id` (`rules.read`). |
| `POST` | `/rules/validate` | Run the save checks of `POST /rules` on a rule YAML definition, the blueprint's latest published revision and optional context, without storing it (`rules.manage`). |
| `POST` | `/rules/{rule_id}/run-now` | Enqueue an idempotent bounded manual or dry run of the current revision (`rules.manage`). A normal run needs the rule enabled; a dry run may send an unsaved `definition`. |
| `POST` | `/rules/{rule_id}/enable`, `/rules/{rule_id}/disable` | Switch the rule (`rules.manage`). `/enable` takes an optional body `{ "accept_existing_violations": true }`; an enforcing rule first needs a completed full dry run of its definition. See [Rules](rules.md#dry-run-gate). |
| `GET` | `/rule-runs`, `/rule-findings` | Read run diagnostics and active/resolved findings (`rules.read`). Both accept `record_id` to list one record's runs or findings, and `limit`/`offset` pages with an `x-next-offset` header. `/rule-findings` also accepts `unresolved=true` and narrows by `rule_id`, `blueprint_id`, `context_id`, `severity` (`info`, `warning`, `error`, `critical`) and `state` (`open`, `acknowledged`, `resolved`). A run's `truncated` is `true` when it stopped at its candidate cap with candidates left; `candidates_skipped` counts records on a blueprint revision the rule does not fit, and `definition_hash` names the definition it evaluated. |
| `GET` | `/rule-findings/count` | `{count}` of open and acknowledged findings, optionally of one `record_id` (`rules.read`). |
| `POST` | `/rule-findings/recheck` | Re-check one record against every enabled rule of its blueprint with idempotent record-scoped runs; body `{record_id, idempotency_key}`, returns `202 {run_ids}` (`rules.manage`). |
| `GET` | `/v1/records/{record_id}/export-status` | Every export extension's status of one record (`statuses`) and the enabled export destinations (`destinations`) (`records.read`). See [Export platform](extensions.md#per-record-export-status). |
| `GET` | `/export-status` | Export status counts per extension, connection and status, with the enabled destinations (`data_health.read`). |
| `GET` | `/extensions/{extension_id}/export-status` | One extension's status counts, a page of its mappings (`?connection=&status=&after=&limit=`, up to 100) and its recent rejected or exhausted handler deliveries (`extensions.read` and a workspace-wide `records.read` grant). |
| `GET` | `/extensions/{extension_id}/failures/runs` | `?before_time=&before_id=`: the extension's dead-lettered runs, runs waiting to retry, and completed runs whose `progress.outcome.failed` is above zero, newest first, 50 a page, as `{items, has_more}`; continue before the last item's `updated_at` and `id`. Each item is `{id, extension_id, operation_id, state, scheduled, attempts, error_code, error_message, failed_records, updated_at}`, where `state` is `failed`, `retrying` or `completed_with_failures`. A typed failure's own code and text message are shown, other diagnostics whole, with the extension's secret values replaced; a completed run shows its failed record count and the first failed record's message from `progress.results` (`extensions.read` and a workspace-wide `records.read` grant). |
| `GET` | `/extensions/{extension_id}/failures/deliveries` | `?before_time=&before_id=&before_handler=`: the event deliveries the extension's handlers rejected or gave up on, newest first, 50 a page, as `{items, has_more}`; continue before the last item's `updated_at`, `event_id` and `handler_id`. Each item names its `extension_id` (`extensions.read` and a workspace-wide `records.read` grant). |
| `GET` | `/extension-failures/runs` | Like `/extensions/{extension_id}/failures/runs`, for every installed extension (`extensions.read` and a workspace-wide `records.read` grant). |
| `GET` | `/extension-failures/deliveries` | `?before_time=&before_id=&before_extension=&before_handler=`: like `/extensions/{extension_id}/failures/deliveries`, for every installed extension; continue before the last item's `updated_at`, `event_id`, `extension_id` and `handler_id` (`extensions.read` and a workspace-wide `records.read` grant). |
| `POST` | `/extensions/{extension_id}/export-status/retry` | `{connection?, record_ids? \| status?, run?, idempotency_key?}`: set up to 1,000 mappings to `pending`, emit `export.retry_requested.v1` to that extension, and with `run: true` resync just those records on its export jobs for the connection. Returns `{record_ids, run_ids, job_errors}`; a job that cannot resync is listed in `job_errors` as `{job_id, code, message, details}` rather than failing the retry (`extensions.manage` and a workspace-wide `records.read` grant; `404` unless the extension is installed with `exports.mappings`). |
| `GET`, `POST` | `/extensions/{extension_id}/connections` | List an extension's credential connections without secrets, or create one (`extensions.read` / `extensions.manage`). Secrets are write-only. |
| `PATCH`, `DELETE` | `/extensions/{extension_id}/connections/{connection}` | Rename, change the token URL, device authorization URL, scope (an empty string clears it) or parameters, replace a client secret or refresh token, or delete a connection with its credentials; its mappings stay for a connection re-created under the same name (`extensions.manage`). |
| `POST` | `/extensions/{extension_id}/connections/{connection}/device-authorization`, `/device-authorization/poll`, `/authorization-code`, `/test` | Start or poll the device authorization grant, exchange an authorization code an operator copied (`{code, redirect_uri, code_verifier?}`), or obtain a token to test the connection (`extensions.manage`). |
| `GET`; `PUT`, `DELETE` | `/extensions/{extension_id}/host-permission-budgets`; `/host-permission-budgets/{host_permission_id}` | List declared and lowered request budgets, or lower one (`{requests, per_seconds}`, never above the declared rate) or reset it (`extensions.read` / `extensions.manage`). |
| `POST` | `/extensions/{extension_id}/exports/{export_id}/preview` | `{record_id, connection?}`: the destination payload and issues the export's preview command returns for one record, without pushing (`records.write` and a workspace-wide `records.read`; `connection` must be of the export's kind). |
| `POST` | `/blueprint-connector-jobs/{id}/resync` | `{idempotency_key, record_ids? \| status?}`: re-export every published record of an export job, or the given records, or those with an export status on the job's connection; more than 10,000 such records is a `422` (`extensions.manage`). |
| `GET` | `/public/extension-files/{token}` | Serve a file through an extension-issued public link while it is live and the extension still holds `attricat.files.public_links` and `attricat.files.read`. No session; the token is the credential. |
| `GET`, `POST` | `/extensions/{extension_id}/webhook-endpoints` | List an extension's webhook endpoints, with `last_request_at` and `last_reply_status` and never their URLs (`extensions.read`), or create one, `{webhook, endpoint}`, for a webhook the installed release declares (`extensions.manage`). Creation returns `201` with the endpoint, its `path` and, when `EXTENSION_WEBHOOK_BASE_URL` is set, its `url`; neither can be shown again. A taken endpoint name is `409 code_taken` with resource `webhook_endpoint`; an installation has at most 64 endpoints. See [Inbound webhooks](extensions.md#inbound-webhooks-attricathost-12). |
| `POST`; `DELETE` | `/extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate`; `/extensions/{extension_id}/webhook-endpoints/{endpoint}` | Issue a new URL for an endpoint, returned once like on creation, so the previous one stops working at once; or delete the endpoint (`204`). Payloads it already kept are still delivered (`extensions.manage`). |
| `GET`, `POST` | `/public/extension-webhooks/{token}` | Let the extension's component answer a webhook request. No session; the token is the credential and the component checks the sender. An unknown token is `404 not_found`; an installation that is not enabled, lacks the `webhooks.receive` grant or no longer declares the webhook is `503 service_unavailable`; a body over the webhook's `max_body_bytes` is `413 payload_too_large`; more than 600 requests a minute to one endpoint is `429 rate_limited`; a component failure is `500 internal_error`. Otherwise the component's reply is returned as it is, with `Cache-Control: no-store`, `X-Content-Type-Options: nosniff` and `text/plain` unless it set a content type. |
| `POST` | `/extensions/{extension_id}/{contribution_id}/command` | Validate a bounded, manifest-declared client-mediated extension command against the enabled exact release and grants (`records.write`). Optional `locale`, `format_locale` and `time_zone` describe how the caller reads the app; the component reads them through the 1.4 `viewer` import. |
| `POST` | `/extensions/{extension_id}/{contribution_id}/operations` | Start an interactive extension operation from a selection-aware contribution for the signed-in user. The body is `{release_id, operation_id, input, idempotency_key, selection: {blueprint_id, blueprint_version, context_id, record_ids}}`; every record must be saved, belong to the one revision, and be readable by the caller, otherwise the whole request is rejected. A retried identical request returns the same `run_id`; reusing the key with different input or selection returns `409 idempotency_key_reused`. |
| `GET` | `/extension-runs` | List the signed-in user's 50 most recent interactive extension runs, optionally filtered by `extension_id`. Runs with a selected record the user can no longer read are omitted. Inputs, configuration and checkpoints are never returned. Every run response, here and on the routes below, includes `initiated_by_me`, which is `true` when the signed-in user started the run. |
| `GET`; `POST` | `/extension-runs/{run_id}`; `/extension-runs/{run_id}/cancel` | Read or cancel (`204`) one interactive run. Reading is available to the initiator while they can still read every selected record, and to `extensions.manage` operators; the initiator can always cancel their own run. Other users receive `404`. With `?scope=own`, which extension frames always send, an operator gets no wider access: the request addresses only runs the caller started. |
| `GET` | `/extension-runs/{run_id}/artifacts/{artifact_id}/download` | Download a finalized output of a completed, unexpired interactive run, with the same access rule as the run, including `?scope=own`. Outputs are attachments named by the extension and expire 30 days after completion. |
| `GET`, `POST` | `/extensions/{extension_id}/annotation-namespace` | Inventory an extension's annotation namespace, or explicitly adopt pre-existing annotations under that name for an installed extension (`extensions.read` / `extensions.manage`). |
| `POST` | `/extensions/{extension_id}/annotation-namespace/records/{record_id}` | Operator repair or cleanup of one claimed namespace on a record using the extension annotation patch shape (`extensions.manage` and `records.write` on the record). |
| `POST` | `/auth/discover` | Resolve a normalized workspace identifier and return its display `name` and sign-in methods; rate-limited and intentionally minimal. The name is public to anyone who knows the identifier, as the sign-in page shows it. |
| `GET` | `/client-config` | Public settings the web app loads before it renders: `default_language` (`en`, `pl` or `null`, from `ATTRICAT_DEFAULT_LANGUAGE`) and `sign_in_workspace` (the bootstrap sign-in identifier when `ATTRICAT_SINGLE_WORKSPACE` or demo mode is on, otherwise `null`), `faro` (browser telemetry, or `null`) `web_url` (the origin from `ATTRICAT_WEB_URL`, or `null`) and `billing_url` (`ATTRICAT_BILLING_URL` with its `{workspace_id}` placeholder, or `null`). |
| `GET` | `/auth/sample-logins` | Return the sample accounts, their shared password and the workspace identifier when `ATTRICAT_SAMPLE_ACCOUNTS` or `ATTRICAT_DEMO_MODE` is on, otherwise `null`. With `?login_identifier=`, return them only for that workspace: the deployment's when the identifier is theirs, otherwise those of a [demo workspace](demo-workspaces.md#sample-accounts) with sample accounts (`demo: true`), otherwise `null`. Demo mode and demo workspaces also reject password reset and member, role-grant, ownership, invitation and user-creation changes with `403 disabled_in_demo`; see [Demo workspaces](demo-workspaces.md). |
| `POST` | `/auth/login` | Sign in with `email` and `password`. An optional `login_identifier` names the workspace; without it the account's only workspace is used, or the next step offers its workspaces. An optional `invitation_secret` accepts that workspace's invitation in the same step, for someone not yet a member. Returns the session, or `{ "sign_in_step": "two_step" \| "choose_workspace", "ticket", "expires_at" }` (with `workspaces` for a choice). Wrong or unknown credentials and unknown identifiers return the same `401 invalid_credentials`. See [Workspace sign-in routing](authentication.md#workspace-sign-in-routing) and [Sign-in throttling](authentication.md#sign-in-throttling). |
| `POST` | `/auth/login/two-step` | `{ "ticket", "code" }`: an authenticator or recovery code for a sign-in that asked for one. Returns the session or the workspace choice; `422 two_step_code_invalid`, or `410 sign_in_expired` once the ticket is spent, expired or out of tries. |
| `POST` | `/auth/login/workspace` | `{ "ticket", "workspace_id" }`: the workspace an authenticated sign-in enters. `404` for a workspace the account is not in, `410 sign_in_expired` for a spent ticket. |
| `GET` | `/auth/workspaces` | The signed-in account's active workspaces, with `current` and `switchable`. Browser sessions only. |
| `POST` | `/auth/workspaces/switch` | `{ "workspace_id" }`: move this password session to another of the account's workspaces, returning the new session with new cookies; the sign-in's age carries over. `404` for a workspace the account is not in, `409 workspace_switch_requires_sign_in` for single-sign-on sessions or workspaces that restrict passwords. See [Switching workspaces](authentication.md#switching-workspaces). |
| `GET` | `/auth/two-step` | The account's two-step login: `available`, `enabled`, `recovery_codes_remaining`, `required`. |
| `POST` | `/auth/two-step/totp` | Start setting up an authenticator: returns `secret` and `otpauth_uri`. Browser sessions with account authority. |
| `POST` | `/auth/two-step/totp/confirm` | `{ "code" }`: turn two-step login on; returns the ten `recovery_codes`, shown once. |
| `POST` | `/auth/two-step/recovery-codes` | `{ "code" }`: replace the recovery codes. |
| `POST` | `/auth/two-step/disable` | `{ "code", "password" }`: turn two-step login off; `409 two_step_required` while a workspace of the account requires it. Returns `204`. |
| `POST` | `/auth/two-step/verify` | `{ "code" }`: prove the second step for this session, in a workspace that requires it; returns the session payload. See [Two-step login](authentication.md#two-step-login). |
| `GET`, `PUT` | `/workspace/two-step-requirement` | Read or set `{ "required" }`, whether every member signing in with a password needs two-step login (`workspace.manage`; setting it needs an active owner, and turning it on needs that owner to use two-step login, `409 two_step_not_enabled` otherwise). Returns `required` and `members_without_two_step`. |
| `POST` | `/auth/password-reset` | Request a password-reset message for a local account. |
| `POST` | `/auth/password-reset/inspect` | Return `{ "email" }` of the account a usable password-reset secret would change, without consuming it; `422 password_reset_invalid` otherwise. |
| `POST` | `/auth/password-reset/confirm` | Consume a password-reset secret and set a new password. |
| `PATCH` | `/auth/preferences` | Change the authenticated user's display preferences and return the updated session payload: `time_zone` (IANA name), `language` (`en` or `pl`), `color_mode` (`light` or `dark`) and `format_locale` (BCP 47 locale for number formatting, such as `pl-PL`). A field left out keeps its value and `null` clears it; unknown values return `422`. See [User preferences](authentication.md#user-preferences). Use `acli auth preferences`. |
| `POST` | `/auth/password` | Change the signed-in account's password with `{ "current_password", "new_password" }`. Browser sessions only. Wrong current passwords count toward a limit of the account's own (`429 rate_limited`) and return `422 current_password_incorrect`; an equal new password returns `422 password_unchanged`, and the password policy codes apply. One transaction bumps the credential and security versions, revokes every browser session and unused lifecycle token of the account, and issues the replacement session it returns with new cookies. Personal API tokens keep working. A "password changed" email follows. `403 password_not_available` without a usable local password; `403 disabled_in_demo` in demo mode. The session payload's `password_change_available` reports whether the profile should offer it. |
| `POST` | `/auth/account/delete` | Erase the signed-in person's own account in every workspace, with `{ "current_password" }` when the account has a password it may use here. Browser sessions only, under the rule for [account-wide changes](authentication.md#account-wide-changes) (`403 account_change_refused`). Wrong passwords count toward the limit of password changes (`429 rate_limited`) and return `422 current_password_incorrect`. `409 account_billing_contact` while the account's address is a workspace's billing contact, and `409 account_sole_owner` while the account is the only active owner of a workspace; `403 disabled_in_demo` for a demo account or in a demo workspace. Returns `204` and clears the session cookies. See [Deleting an account](authentication.md#deleting-an-account). |
| `PUT` | `/auth/display-name` | Change the authenticated user's display name, `{ "display_name": "Ada Lovelace" }`, and return the updated session payload. Names are 2–64 letters, digits, and spaces with no leading or trailing space; others return `422`. Use `acli auth display-name`. |
| `DELETE` | `/auth/display-name` | Remove the authenticated user's display name, so people see their email, and return the updated session payload. |
| `PUT`, `DELETE` | `/auth/avatar` | Upload (multipart `file`, PNG or JPEG) or remove the caller's avatar in the active workspace. Upload returns `201` with `{ "file_id", "status" }`; the file worker produces the square `avatar` variant. See [Avatars](authentication.md#avatars). |
| `POST` | `/onboarding/complete` | Complete the public onboarding flow with its verified invitation or lifecycle secret. |
| `GET` | `/metrics` | Scrape Prometheus service metrics (`Authorization: Bearer`, the `api_metrics_token` secret). |
| `GET` | `/audit-events` | List workspace audit evidence (`audit.read`). |
| `GET` | `/event-deliveries/dead-letters` | List terminal event-handler deliveries for the active workspace (`roles.manage`). |
| `POST` | `/event-deliveries/{consumer_id}/{event_id}/replay` | Reactivate one terminal delivery as pending; it preserves the event and attempts (`roles.manage`). |
| `GET` | `/workspace/roles` | List fixed and workspace-local roles with permissions (`roles.manage`). |
| `GET`, `PUT` | `/workspace/navigation` | Read or replace configured workspace navigation (`workspace_navigation.manage`): an object with `explore_navigation` and `sections`. Each `explore_navigation` entry has a `blueprint_code`, optional `visible_to_role_codes`, and an optional `section` naming one of `sections`. `sections` lists section labels in sidebar order, including sections without shortcuts; each label is 1–64 characters, unique, without surrounding whitespace, and may contain lexicon references. An invalid, duplicate or undeclared label returns `422 invalid_input`. `PUT` may omit `sections` when no entry has a section. |
| `GET`, `PATCH` | `/workspace/tag-colors` | Read (`records.read`) or change (`tag_colors.manage`) record system tag colors, stored in `workspaces.settings.tag_colors` as overrides of the Core defaults; `PATCH` takes `{"set": {tag: color}, "reset": [tag]}` under a row lock, so concurrent changes to different tags both apply. |
| `POST` | `/workspace/catalog-reset` | Return the workspace's catalog to that of a new workspace (`workspace.manage`); see [Start over](solution-packs.md#start-over). Takes `{"dry_run": bool, "confirm": login_identifier}`: `confirm` must equal the workspace's login identifier (`catalog_reset_not_confirmed` otherwise) unless `dry_run`, which rolls the deletes back. Without `ATTRICAT_SETUP_MODE` only the dry run is allowed (`403 setup_mode_required`). Returns `{"dry_run", "deleted": {table: rows}, "updated": {table: rows}}`; one transaction, recorded as the first event of the new audit log. |
| `GET`, `POST` | `/workspace/exports` | List the workspace's 20 most recent [exports](#workspace-exports), newest first, or start one (`workspace.manage`). |
| `GET` | `/workspace/exports/{workspace_export_id}` | One export and its progress (`workspace.manage`). |
| `GET` | `/workspace/exports/{workspace_export_id}/download` | Stream a finished export's ZIP archive, with `Range` support (`workspace.manage`). |
| `GET`, `PUT` | `/workspace/agent-settings` | Read or replace how agent bulk value edits are approved (`agents.manage`): `bulk_edits` is `per_proposal` (default; one approval per `bulk_set_record_values` proposal) or `per_record` (the tool is not offered), and `bulk_edit_max_records` (1–5000, default 500) bounds one proposal. Out-of-range values return `422 invalid_input`. |
| `GET` | `/workspace/agent-usage` | The agent's [usage](#agent-usage-and-budget) in one month (`agents.manage`). `?month=YYYY-MM` picks a UTC calendar month, the current one by default; another form returns `422 invalid_input`. |
| `GET` | `/workspace/navigation/sidebar` | Read the caller-visible shortcuts in sidebar order, each with `blueprint_code`, `blueprint_name` and its `section` when it has one: shortcuts without a section first, then each section in its configured order. Sections without visible shortcuts are left out. While the workspace has no shortcuts configured, this lists every published record blueprint the caller can read, by name, leaving out archived blueprints and those with `views.explorer.listed: false`. |
| `POST` | `/workspace/roles` | Create a workspace-local role. |
| `PUT` | `/workspace/roles/{role_id}` | Update a workspace-local role. Fixed roles are immutable. |
| `POST` | `/workspace/roles/{role_id}/duplicate` | Duplicate a fixed or local role as a custom role. |
| `POST` | `/workspace/roles/{role_id}/retire` | Retire a custom role, optionally replacing its grants. `owner` is accepted as the replacement only for an active owner and only when every reassigned grant is workspace-scoped. |
| `GET` | `/workspace/permissions` | List permissions available for custom roles (`roles.manage`). |
| `GET` | `/workspace/assignable-roles` | List roles available to member and invitation management (`members.manage`). |
| `GET` | `/workspace/token-permissions` | List the caller's permissions available to personal-token management (`tokens.manage`). |
| `GET` | `/workspace/grant-targets/{scope_type}` | List workspace-owned grant targets for a scope (`members.manage`); ownership is checked again when granting. |
| `GET` | `/workspace/members` | List members and additive grants (`members.manage`). |
| `PUT` | `/workspace/members/{member_id}` | Set member state to `active` or `inactive`. |
| `POST` | `/workspace/members/{member_id}/grants` | Add a role grant at one requested scope. |
| `DELETE` | `/workspace/members/{member_id}/grants/{grant_id}` | Revoke a role grant. |
| `POST` | `/workspace/members/{member_id}/transfer-ownership` | Transfer ownership to an active member (owner only). |
| `GET` | `/directory` | Users and teams that [assignment attributes](blueprints.md#user-or-team-assignments) can reference (`records.read`). |
| `GET` | `/directory/users/{user_id}` | One workspace member's profile with their teams (`records.read`). |
| `GET`, `POST` | `/workspace/teams` | List or create [teams](#teams) (`members.manage`). |
| `PATCH`, `DELETE` | `/workspace/teams/{team_id}` | Rename a team or replace its members; delete it (`members.manage`). |
| `GET`, `POST` | `/workspace/invitations` | List or create expiring email invitations. |
| `POST` | `/workspace/users` | Create a workspace user and membership (`members.manage`). |
| `DELETE` | `/workspace/invitations/{invitation_id}` | Revoke a pending invitation. |
| `POST` | `/workspace/invitations/accept` | Accept `{ "secret": "cat_inv_..." }` as the verified intended account. |
| `GET`, `POST` | `/personal-access-tokens` | List or issue a personal token; creation returns its secret exactly once. |
| `DELETE` | `/personal-access-tokens/{token_id}` | Revoke a personal token. |
| `POST` | `/workflows/validate` | Strictly validate and compile a workflow YAML definition without persisting it, running every save check including trigger blueprint scope (`workflows.manage`). |
| `GET`, `POST` | `/workflows` | List workflow families/revisions or create the first draft (`workflows.read` / `workflows.manage`). |
| `GET`, `POST` | `/workflows/{id}/versions` | List immutable revisions or create the next draft. |
| `GET` | `/workflows/{id}`, `/workflows/{id}/versions/{version}` | Read the latest or exact workflow revision. |
| `POST` | `/workflows/{id}/versions/{version}/publish`, `/enable`; `/workflows/{id}/disable` | Publish, enable an exact published revision, or disable it. |
| `GET` | `/blueprints` | List published record blueprints. |
| `GET` | `/blueprints/catalogue` | List blueprint families and revisions, archived ones included, each with `archived_at`. |
| `POST` | `/blueprints` | Create the first draft revision from YAML. |
| `GET`, `POST` | `/blueprints/{id}/versions` | List revisions or create the next draft. |
| `POST` | `/blueprints/validate`, `/blueprints/{id}/versions/validate` | Run the create (or next-draft) path in a transaction that is rolled back, returning the would-be blueprint and attributes or the same error a save would return (`blueprints.write`). Nothing is stored, audited, or emitted. |
| `POST` | `/reusable-attributes/validate`, `/reusable-attributes/{id}/versions/validate` | The same for a reusable attribute definition or its next revision (`blueprints.write`). |
| `GET` | `/blueprints/{id}` | Read the highest published revision. |
| `GET` | `/blueprints/{id}/versions/{version}` | Read an exact revision, including drafts. |
| `POST` | `/blueprints/{id}/versions/{version}/publish` | Publish a draft revision. Refused with `blueprint_archived` (`details.blueprint`) when the revision relates to or owns an archived blueprint. |
| `POST` | `/blueprints/{id}/archive`, `/blueprints/{id}/restore` | Archive or restore a record blueprint family (`blueprints.publish`), returning the listing with `archived_at`. Archived blueprints are left out of `GET /blueprints` unless `include_archived=true`, and every record insert refuses them with `blueprint_archived`; existing records stay writable. Archiving refuses with `blueprint_in_use` (`details.blueprints`) while another non-archived blueprint's latest published revision relates to it or owns it. |
| `GET` | `/blueprints/{id}/sequences` | List the counters of the family's [generated attributes](blueprints.md#generated-values): `[{attribute_code, period, next_value, updated_at}]`. `next_value` is the number the next record receives; counters no record has used yet are listed at their `start` with `updated_at: null`. |
| `POST` | `/blueprints/{id}/sequences/{attribute_code}/advance` | Raise a counter with `{ "next_value", "period"? }` (`blueprints.publish`). `period` defaults to the current one (`""`, `2026`, `2026-10` or `2026-10-27` by the attribute's `reset`). Returns `{attribute_code, period, previous, next_value}` and records it in the audit event. A lower value fails with `409 generated_sequence_not_raised`; an equal one changes nothing. |
| `GET` | `/blueprints/by-code/{code}` | Read the highest published revision by code. |
| `GET` | `/blueprints/by-code/{code}/versions/{version}` | Read an exact revision by code. |
| `GET` | `/blueprints/by-code/{code}/incoming-relationships` | List the published record blueprints whose relationships target `code`, as `{ items: [{ blueprint, fields }] }` sorted by code: the reverse hops a search of `code` can start with (one needs exactly one field, or the one named `owned_by`). `owned_by` is the field an [`owned_records`](blueprint-relationships.md#owned-records) attribute of `code` names as its `back_link`, else `null`. |
| `GET`, `POST` | `/contexts` | List or create contexts. |
| `GET` | `/contexts/{code}` | Read a context. |
| `PUT`, `DELETE` | `/contexts/id/{id}` | Update or delete a context. Deletion is rejected while the context has values, child contexts, or a pending or running interactive extension run. |
| `GET` | `/records` | Browse relationship targets. |
| `GET`, `DELETE` | `/records/{id}` | Read or soft-delete a record. Deleting soft-deletes its [owned records](blueprint-relationships.md#owned-records) first, deepest first, in the same transaction; one that cannot be deleted aborts the whole delete. |
| `GET` | `/records/{id}/preview` | Read direct contextual preview values. |
| `POST` | `/v1/records/{id}/incoming-relationships` | Browse active incoming relationship edges. |
| `GET` | `/records/{id}/hierarchy` | Read the configured relationship hierarchy for a record. |
| `GET` | `/records/{id}/changes` | Read record audit changes. |
| `GET` | `/records/{id}/values/history` | Read retained attribute-value history. |
| `GET` | `/v1/records/{id}/movements` | Read the movements that changed a record's balances, in order ([movement history](movements.md#movement-history)). |
| `POST` | `/records/{id}/values/history/{history_id}/restore` | Restore one retained value-history entry. |
| `GET` | `/records/{id}/resolved-preview` | Resolve values through a requested context's ancestors. |
| `POST` | `/records/{id}/values` | Append value history. |
| `GET` | `/records/{id}/values/current` | Read current direct values and edges. |
| `POST` | `/records/{id}/relationships/replace` | Replace relationship target sets. |
| `POST` | `/records/{id}/relationships/remove` | Remove relationship targets. |
| `POST` | `/v1/records/search` | Search a selected blueprint across published revisions by default, or one explicit revision; supports text queries, validated filters, facets, and sorting. |
| `GET` | `/v1/records/reusable-attributes?blueprint=<code>` | Reusable attributes the Explorer filter picker offers (`records.read`): per qualified code, the revision the search filter resolver picks on the blueprint's current-version records (newest searchable), kept when it is also `facetable`. Returns reusable attribute revisions; filters name them `namespace:code`. |
| `POST` | `/v1/records/labels` | Display labels for `{"record_ids": [...]}` (1–100 IDs): `{"items": [{"id", "blueprint_code", "display"}]}`, with `display` per context code. Only live records the caller may read are returned; other IDs are omitted. |
| `POST` | `/v1/records` | Create a record atomically with form values, optional staged `files`, and optional system annotations; see [Files on create](#files-on-create). |
| `POST` | `/v1/records/batch` | Apply create, update, and delete operations to several records in one transaction; see [Record batches](#record-batches). |
| `POST` | `/v1/records/export?separator=<separator>` | Every record a `/v1/records/search` body finds, as CSV in the format imports read (`records.read`); see [CSV import and export](#csv-import-and-export). |
| `GET` | `/v1/record-import-options?blueprint=<code>` | What a CSV import mapping into the blueprint may use: attributes, contexts, unique keys. |
| `GET`, `POST` | `/v1/record-imports` | List your recent imports (`?blueprint=<code>`), or upload a CSV file (`?blueprint=<code>&file_name=<name>`, raw body); see [CSV import and export](#csv-import-and-export). |
| `GET` | `/v1/record-imports/{id}` | Read one of your imports with its progress and issues. |
| `POST` | `/v1/record-imports/{id}/preview` | Check every row with a mapping, writing nothing. |
| `POST` | `/v1/record-imports/{id}/start` | Import the checked rows. |
| `POST` | `/v1/record-imports/{id}/cancel` | Stop an import and drop its file. |
| `GET`, `PUT` | `/v1/records/{id}` | Read or update a record form atomically, including optional system annotations. `GET ?include=owned_records` adds the owned records; see [Owned records in a record read](#owned-records-in-a-record-read). |
| `POST` | `/v1/records/{id}/duplicate` | Create a copy on the source's blueprint revision, with the records it owns; see [Record duplication](#record-duplication). |
| `GET` | `/v1/records/{id}/duplicate/preview` | Count the owned records a duplicate would copy along with the record; `422 duplicate_disabled` when the record cannot be duplicated. |
| `POST` | `/v1/records/{id}/blueprint-migration/preview` | Assess migration to the highest published revision. An issue about a stored value carries that value's `context_id`. |
| `POST` | `/v1/records/{id}/blueprint-migration` | Migrate a record to that revision. `discard_attributes` archives an attribute in every context; `remove_values` (`attribute_code`, `context_id`) archives it in one; `files` claims staged uploads as in [Files on create](#files-on-create), so a newly required file can be supplied. |
| `GET`, `POST` | `/v1/records/{id}/publications` | List channel publication status or publish to `{ "context_id": "…" }`. |
| `POST` | `/v1/records/{id}/publications/unpublish` | Unpublish from `{ "context_id": "…" }`. |
| `POST` | `/v1/records/{id}/publications/publish-all` | Publish atomically to every enabled channel. |
| `GET` | `/v1/records/{id}/status-transitions` | Declared status edges from the saved status in `?context_id=`, whether the caller may take each, and `unmet` transition conditions and enforcing rules (`denial_code` `transition_conditions_unmet`). See [status control](status-control.md#controlled-records). |
| `GET` | `/v1/records/{id}/approvals` | Approval decisions with content digests and void reasons, newest first, 20 per page. Returns `{"items","has_more"}`; continue with `before_time` (`approved_at`) and `before_id` of the last item. |
| `GET` | `/v1/records/{id}/retention-holds` | Retention holds on the record's files, newest first, 20 per page. Returns `{"items","has_more"}`; continue with `before_time` (`created_at`) and `before_id` of the last item. |
| `GET`, `POST` | `/files/{id}/retention-holds` | List holds, or place an explicit hold (`files.hold`). |
| `POST` | `/v1/records/{id}/status-unlock` | Leave a locking status for any option of it, outside the declared transitions (`records.unlock`, held by owners and administrators). Body: `attribute_code`, optional `context_id`, `to`, `expected_updated_at`. See [status control](status-control.md#locks). |
| `POST` | `/files/{id}/retention-holds/{hold_id}/release` | Release an explicit hold early (`files.hold`). |
| `GET` | `/v1/records/{id}/publications/readiness` | Evaluate each enabled channel's required checks without publishing: `[{ "context_id", "context_code", "ready", "violations" }]`. |
| `GET`, `PUT` | `/publication-channels`, `/publication-channels/{context_id}` | List channel contexts or update one with `{ "enabled": true, "required_rule_codes": ["has-sku"], "require_valid_record": true }`. The two check fields are optional; omitting one keeps its current value. |
| `POST` | `/records/{record_id}/file-attributes/{attribute_code}/uploads` | Stream one or more multipart file parts to a file attribute. |
| `POST` | `/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads` | Stage files for a file attribute before the record exists (`records.write`); see [Files on create](#files-on-create). |
| `GET` | `/files/{file_id}` | Read safe file metadata and generated variant metadata. |
| `GET` | `/files/{file_id}/download` | Download the original through the API, with one safe byte range. |
| `GET` | `/files/{file_id}/variants/{kind}/download` | Download a ready generated variant through the API. |
| `GET` | `/data-health/summary` | Read aggregate data-health metrics. |
| `GET` | `/data-health/background-processing` | Read workspace-scoped API task queue counts and lag (`data_health.read`). |
| `GET` | `/data-health/blueprints` | Read blueprint health metrics. |
| `GET` | `/data-health/freshness` | Read value freshness metrics. |
| `GET` | `/data-health/completeness` | Read completeness metrics. |
| `GET` | `/data-health/contexts` | Read context metrics. |
| `GET` | `/data-health/relationships` | Read relationship metrics. |
| `GET` | `/data-health/storage` | Read storage metrics. |
| `POST` | `/data-health/refresh` | Clear cached data-health responses. |

### Relationship read safety

Relationship previews and hierarchy paths omit unreadable related records;
file-hold reads require access to a referencing record. Incoming-relationship
queries require `records.read`, not write permission, and filter unreadable
sources. Continue using `next_cursor` even when a filtered page has no items.

Preview hydration has global limits of 4,096 fetched relationship rows and
4,096 path expansions, in addition to per-field depth and item limits.
Requests exceeding either budget return `422 invalid_input`; reduce the
requested relationship depth or item limit.

### Publication channel checks

A channel can require checks before a record is published to it:

- `required_rule_codes` (at most 32 unique codes): enabled rules of the
  record's blueprint with those codes that fit its revision, evaluated live in
  the channel context. Rules scoped to another context do not apply; any
  predicate is allowed. Every code must name a rule of the workspace (enabled
  or not); an unknown, invalid or repeated code returns
  `422 invalid_input`, so a typo cannot silently disable the gate.
- `require_valid_record`: re-runs the record JSON schema (at most 10 errors,
  `source = "record_schema"`, `code = "record_schema"`) and `x-attricat-checks`
  in the channel context, which catches inherited or date-dependent failures
  such as expiry.

Publishing to one channel, to all channels, or blueprint bulk publication
returns `422 publication_checks_failed` with `details.context` (the channel's
context code) and `details.violations` (see [Errors](#errors)). A bulk request is rejected as a whole
and each violation's `evidence.record_id` names the failing record. Use the
readiness route to check beforehand.

### Record duplication

`POST /v1/records/{id}/duplicate` returns `201` with a new record on the
source's blueprint revision. Only records whose revision declares
[`duplicate`](blueprints.md#duplicates) can be duplicated; others fail with
`422 duplicate_disabled` and `details.blueprint_code`. Adding or removing it
in a later revision reaches existing records when they migrate. It copies the source's local blueprint values
(scalars, relationship edges, and file references, in order) in every context,
and its system tags and metadata except `attricat.sample` and claimed extension
namespaces. Reusable attributes and publications are not copied. The copy, its
file references, and its audit event commit in one transaction; each file list
is written once, so the copy starts with no value history.

[Generated](blueprints.md#generated-values) values are not copied; the copy
is numbered like any new record. Balances and the values a
[movement](movements.md) sets are not copied either: a
copied balance record starts at zero, and a copied movement record applies its
own movement.

Values of [`readonly`](blueprints.md) attributes are left out too, as the
web app lets no one set them on a new record, unless the `record_schema`
requires them.

`duplicate.values` replace the source's values: the copy gets each in the
default context, and the attribute's values in other contexts are not copied.
A status reset to `draft` this way is an initial status, so it is checked like
any new record's.

Values of the family's enforced `unique_keys` attributes are left out,
because the copy could never share them with its source: the default-context
value for a workspace-scoped key, and every context's values for a
context-scoped key.

The optional request body `{ "values": [...] }` gives the copy new values for
those attributes, shaped as `NewAttributeValue` in a create, in the default
context only (`422 default_context_only` otherwise). A value for any other
attribute fails with `422 duplicate_value_not_accepted` and
`details.attribute_code`; an attribute the revision lacks with
`422 attribute_not_applicable`. The values join the copy before the ordinary
create, so type, `value_schema`, `record_schema`, unique keys (`409
unique_key_conflict`), statuses and rules apply to them as to any new record.
When the `record_schema` requires a key attribute and `values` does not
supply it, the request fails with `422 duplicate_needs_unique_values`,
naming the missing attributes, and nothing is created.

#### Owned records

Records that are part of the source through one of its revision's
[`owned_records`](blueprint-relationships.md#owned-records) attributes, such as an order's
lines, are always copied in the same transaction, level by level, down to
`MAX_OWNED_RECORD_DEPTH` (4) levels. Deeper records are not copied. An owned
record is copied as part of its owner even when its own blueprint declares no
`duplicate`; when it does, its `values` apply to the copy. Only live records
are copied: those of the attribute's `blueprint` whose `back_link` links to
the owner in the default context (`owned_record_levels`). Each copy follows
the rules above and links to its owner's copy instead of the source's owner. A
unique key that includes the back link cannot conflict under a new owner, so
its values are kept on the copies; other keys are left out as above. The copies of one level keep their
source order. A record reached twice is copied once. Each copy gets its own audit entry and
`record.created.v1` event, sharing the request's `correlation_id`; its facts
include the back link, which names the parent's copy. Relationships between owned
records still point at the source records.

The response is the copy with `owned_records`, the copied records per
blueprint in the order first copied (empty when nothing is owned):

```json
{ "id": "…", "blueprint_id": "…", "owned_records": [
  { "blueprint_code": "order_line", "blueprint_name": "Order line", "count": 12 }
] }
```

`GET /v1/records/{id}/duplicate/preview` (`records.read` on the record)
returns `{ "owned_records": [...], "required_values": [...] }` without
writing anything: the owned records in the same shape, and the codes of the
required key attributes the duplicate's `values` must supply, in code order. It counts only records the caller can read and does not check
whether the duplicate would succeed.

The whole duplicate fails, and nothing is kept, when:

- a record schema requires a unique key attribute an owned record's copy
  would lack: `422 duplicate_needs_unique_values`, whose
  `details.blueprint_code` names that blueprint. `values` apply to the
  duplicated record only, so give such a key the owning relationship;
- the caller cannot read the source: `403 forbidden`; or an owned record:
  `403 duplicate_owned_records_forbidden` with `details.blueprint_codes`.
  Creating records needs a workspace-wide `records.write` grant, so the read
  check is what keeps a caller from copying values they cannot see into a
  record they can;
- an owned record's copy would post a [movement](movements.md):
  `409 duplicate_owned_movements_applied` with `details.blueprint_codes`.
  Copies never post. A copy posts when its movement applies on create, or
  when its status, copied or from `duplicate.values`, triggers one. Give the
  line blueprint `duplicate.values`, such as `{status: draft}`, to copy
  posted lines as drafts;
- an owned record's movement was posted by its owner's status (a line
  trigger, `apply_on` with `relationship`), and the owner's copy would keep
  that status: the copy would look posted without the movement. Same error.
  Give the owner's blueprint `duplicate.values` that reset the status, and the
  lines post when the copy is posted;
- an owned record was added, unlinked or deleted while the duplicate ran:
  `409 stale_record`. The sources are read before the transaction and checked
  again under the relationship lock, with the sources locked, before it
  commits; try again;
- a copied line would join an owner whose lines are already settled by a
  posted movement, such as a document the copy still links to:
  `409 movement_lines_locked`, as for any new line;
- there are more than `MAX_OWNED_RECORD_COPIES` (500) owned records:
  `422 duplicate_owned_records_exceeded` with `details.max_records` and
  `details.max_depth`.

Statuses, rules and record checks apply to each copy as to any create, and a
failure of one copy fails the whole duplicate. Finding owned records takes one
query per level; each copy is then written by the ordinary create path.

### Owned records in a record read

`GET /v1/records/{id}?include=owned_records` adds `owned_records` to the
record form: an object keyed by `owned_records` attribute code, each a list in
creation order of `{ record, owned_records? }`, nested the same way down to
`MAX_OWNED_RECORD_DEPTH` levels (`owned_record_tree`). Only records the caller
may read are listed, and an unreadable record's subtree is left out with it.
More than `MAX_INCLUDED_OWNED_RECORDS` (2000) over all levels fails with
`422 owned_records_exceeded` and `details.max_records`; any other `include`
value is `422 invalid_input`. Without `include` the form has no
`owned_records`. `acli record get <id> --include owned_records` calls this
route; without `--include` it reads `GET /records/{id}` as before.

Writes that touch ownership:

- writing an `owned_records` attribute: `422 owned_records_readonly` with
  `details.attribute`;
- changing an owned record's back link to another owner:
  `409 owned_record_moved` with `details.attribute`;
- creating, changing or deleting an owned record while an owner's status
  `lock` covers the owning attribute: `409 record_locked`, through every
  owner up the chain.

### Record change streams

`GET /records/{id}/events` is an SSE stream that tells an open record page the
record moved on, whoever moved it: another editor, a rule, or an extension's
event handler writing after the page's own save. It needs scoped
`records.read`. The first event is `record.changed` with
`{"record_id", "updated_at"}`, the record's current version; another follows
each time `updated_at` changes, and `record.deleted` ends the stream. Events
carry only the version, never values: the client reads the record through its
ordinary endpoints. Annotation changes do not move `updated_at` and are not
reported.

The stream polls `records.updated_at`, every second after a change and backing
off to every five seconds while the record is quiet. The browser session or
token and the record grant are checked again before anything is sent and at
least every ten seconds while the record is quiet; losing either ends the
stream with an `error` event. Record streams have their
own admission (`HTTP_MAX_RECORD_STREAMS`,
`HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL`), apart from agent run streams, and
share `HTTP_EVENT_STREAM_LIFETIME_SECONDS` and shutdown with them. Events have
no SSE `id`: a reconnect starts again from the current version.

The web record page opens one while it is visible, refetches the record when
the version is newer than the one it shows, and falls back to refetching on
window focus when the stream is refused.

### Record change and value-history pagination

`GET /records/{id}/changes` and `GET /records/{id}/values/history` retain
legacy JSON-array responses when called without pagination parameters. Supply
`limit` (1–50, default 25) or `offset` (0–10000, default 0) to receive
`{ "items": [...], "next_offset": number | null }`. Use `next_offset` for the
next page; the web record-changes screen requests 25 at a time. Value-history
pages sort by immutable creation time (newest first), rather than the legacy
archive-time ordering. New writes between offset-based requests can shift
pages; refresh from offset zero after an edit. Pagination stops at offset
10000; older records remain available through the legacy response until a
cursor-based history contract is introduced. Both routes require scoped
`records.read`. Built-in agent tools use bounded pages without calling these
HTTP endpoints.

### Solution-pack plan upload

`POST /solution-packs/inspect` takes an `application/zstd` `.tar.zst` body (at
most 32 MiB compressed). Its response is at most 512 KiB and contains safe
manifest metadata, whole-archive SHA-256, blueprint keys, bounded setting
summaries, normalized presentation-asset digests, extension requirement
summaries, and a `seeds` summary of prerequisite packs, contexts with their
publication channels, rules and workflows (with their declared enabled state),
and saved searches. `sample_data.file_count` counts bundled sample files.
Inspection never returns resource bytes, archive paths, or private object keys.

`POST /solution-packs/plans` requires `prefix` and
`blueprint_publication=draft|publish` query parameters. Optional
`include_sample_data=true` explicitly selects synthetic sample records;
omitting it skips them. Attricat does not search history or suggest a mapping.

Without explicit maps, upload the archive as `application/zstd`. For explicit reuse, send `multipart/form-data`
with exactly one streamed `archive` part (`application/zstd`) and repeated
`blueprint_map` JSON text parts such as
`{"key":"blueprints/product","code":"shared_product"}`, `asset_map`
parts such as `{"key":"assets/brand-logo","id":"<uuid>"}`, and/or
`context_map` parts such as `{"key":"contexts/poland","code":"PL"}` selecting an
existing context for a pack context. The 32 MiB
compressed archive and structural limits still apply. The archive is not
retained; asset-create actions privately stage normalized bytes before the
plan is ready, and bundled sample files of a sample-selected plan are uploaded
to ordinary file storage under upload intents before the plan is saved.

Plans can also contain `prerequisite`, `context`, `publication_channel`,
`rule`, `workflow`, and `saved_search` actions. Prerequisites are resolved
against completed applications of the required pack in the workspace; they are
never installed automatically. See
[solution-pack operation](solution-packs.md#prerequisite-packs).

The response is at most 1 MiB. It contains safe source/digest metadata, mapping
and action summaries, extension requirement outcomes, reasons, preconditions,
readiness, and a fixed 24-hour expiry. A requirement with status `install` also
carries `install`: the official release's `version`, `repository`, `tag_name`,
and the `grants` apply will give it. Planning returns `503` when the official
extension registry is unreachable and `422` when a release in range is not the
required extension or does not accept the pack's configuration template. It never includes blueprint definitions,
normalized resource payloads, configuration templates or installed values,
archive paths, staged bytes, or object keys. See [solution-pack operation](solution-packs.md#apply-and-verify)
for apply-time behavior.

`POST /solution-packs/plans/{plan-id}/apply` starts only a ready, unexpired plan,
or resumes its existing application after plan expiry. It first installs,
configures, grants, and enables the plan's pinned official extension releases,
and returns `409 solution_pack_plan_stale` if a release changed since review. Before each step the
server rechecks target absence or exact mapped-blueprint revision, hash, and
published state. Blocked, stale, or expired-before-start plans return `409`;
inconsistent persisted plan evidence returns `422 invalid_input`. Concurrent or
repeated apply requests converge on one application without duplicating
resources.

### Presentation assets

Only applied packs create presentation assets. The list and detail routes
return metadata but never object keys; the content route returns
integrity-verified bytes with server-owned content type/length, inline
disposition, a sha256 digest ETag,
`Cache-Control: private, max-age=31536000, immutable`, `nosniff`, and
restrictive CSP. Assets are insert-only, so the URL never changes content. A
request whose `If-None-Match` matches the digest returns `304 Not Modified`
after authorization, without reading object storage. The list and detail
routes stay `private, no-store`. Use
`acli presentation-asset download <uuid> --output <path>` for an authorized
download.

Blueprint creation and revision routes create drafts. Only published revisions
can create records or serve as migration targets. See [Blueprint Publication](database.md#blueprint-publication).

`POST /v1/records/search` optionally accepts multiple relationship tree facets;
`POST /v1/records/facets/relationship-tree/children` loads a facet page. See
[Relationship Tree Facets](search-facets.md) for their request and response
contract. Optional first-page totals are capped at 500 and set
`total_count_capped = true` when more results exist; keyset result pagination is
not capped.

`relationship_filters` items are `{ field, selected_target_ids, match? }`.
`match` is `any` (the default: a record linking to at least one selected
record) or `all` (one linking to every selected record, at most 100 of them,
or `422 invalid_input`); anything else is `400 invalid_relationship_match`. Filter paths, like query selectors, may start
with a reverse hop through a blueprint that links to the searched one; see
[Reverse hops](relationship-aware-search.md#reverse-hops). A field that is
an `owned_records` attribute code, such as `lines`, matches records with an
owned record that links to a selected record through any of the owned
blueprint's relationships except those back to the owner; see
[Owned records](relationship-aware-search.md#owned-records).

### Scalar filters

Structured `filters.field` values may name a local scalar or a scalar leaf
through up to three relationship hops, for example
`family.product_type.name`. Operators are validated against the resolved leaf
type. Value comparisons on a many-valued path match when any reachable scalar
satisfies the criterion. Each hop uses the linked record's pinned blueprint revision.

`is_set` takes a strict boolean operand and tests active default-context scalar
values, not truthiness. `true` means at least one reachable value exists; `false`
means none exists. Empty text, zero and boolean false are present values. A missing
relationship path or a missing leaf therefore matches `is_set: false`. Supported
leaf types are string, number, integer, boolean, date, datetime and time, including
assignment/status strings and searchable attached reusable scalars. File leaves
support only `is_set`: a file value is present while it references at least one
file, so a value whose files were all removed matches `is_set: false`. Relationship
and JSON presence and nondefault-context presence are not supported. Archived
values and deleted records do not count. All-version searches consider the leaf's
scalar type in each record's pinned revision, even after a change between supported
scalar types.

For example, `{"field":"responsible","operator":"is_set","value":false}` finds
records without a recorded assignee; it does not check continuing membership or
assignment validity. The native Explorer, saved views/share links and agent
`search_records` tool preserve the boolean operand.

For a [user or team assignment](blueprints.md#user-or-team-assignments)
attribute, `{"operator":"eq","value":"@me"}` matches records assigned to the
caller or to any team the caller belongs to (`@me` is resolved per request, so
saved searches keep it literally). Other values match the stored
`user:<uuid>` / `team:<uuid>` reference exactly.

### Search context

`context_code` (default `default`) names the context in which a search resolves
values. Scalar and relationship filters, relationship-path hops, column sorts,
`table_values`, and `related` table previews use the nearest context on that
context's ancestor path with an active value; an attribute with
`context_fallback: none` reads only the requested context. An unknown code
returns `422`. Free-text `query` terms match values in every context, and a
relationship tree facet uses its own `context_id`. Sorted cursors bind to the
context. The agent `search_records` tool accepts the same field.

### Search table sorting

A search request may include `sort` when its `field` is a scalar column
configured in the selected blueprint's `views.table.columns` and `direction` is
`"asc"` or `"desc"`:

```json
{
  "blueprint": { "code": "product", "version": 3 },
  "sort": { "field": "category.name", "direction": "asc" },
  "page": { "size": 50 }
}
```

The built-in `publication_status` sort orders records in one enabled
publication channel. Supply its context code as
`{"sort":{"field":"publication_status","direction":"asc","context_code":"web"}}`.
Ascending puts **not published** first (including records without a channel
publication row); descending puts **published** first. Sorting compares approval
metadata for the specified channel, not an export snapshot. An omitted, unknown,
or disabled context returns `422`. The opaque cursor binds to the context, so
switching channels requires starting at the first page. The agent
`search_records` tool accepts the same sort object.

The built-in `system_tag:<tag>` sort puts records that carry the tag apart from
the rest: `{"sort":{"field":"system_tag:attricat.needs_attention","direction":"desc"}}`
lists records that need attention first. Record ID orders each group. The tag
check reads the record row, so the sort costs about as much as sorting by
`blueprint_version`. The agent `search_records` tool accepts the same sort.

The `data_quality` filter keeps records with `open` findings, only
`acknowledged` ones, or `clean` records without unresolved findings, and
requires `rules.read` (`403 data_quality_filter_forbidden` otherwise). `open` reads the needs-attention tag. Search items carry no
findings summary; a record's findings are read with `GET /rule-findings`.

The built-in `blueprint_version` field is also sortable without blueprint
configuration: `{"sort":{"field":"blueprint_version","direction":"asc"}}`
orders older revisions first when the blueprint version is omitted (all
versions). Descending orders newer revisions first. Record ID breaks ties
within a version for stable keyset pagination. An explicit `blueprint.version`
restricts results to that revision before sorting.

The field may be local or a configured path with up to three relationship hops.
Every relationship hop must declare `cardinality: one`. A relationship-path
sort normally names an explicit published source version. When `version` is
omitted, it is accepted only if the complete matching result set contains one
source blueprint version; otherwise the API returns
`422 relationship_path_sort_requires_single_result_version`.

Search responses report `result_version_scope` as `empty`, `single` (with its
version), or `multiple`. This summary uses the complete query/filter/facet/tag
candidate set, not the current page. Sorted responses use an opaque keyset
`next_cursor`; return it unchanged as `page.cursor` with the same sort. The
cursor includes the effective source version, so a changed all-version result
scope rejects the stale cursor. A malformed cursor, or one from another sort, is
rejected with `400 invalid_search_cursor`: search again from the first page. A
query the search syntax rejects returns `400 invalid_input` with the reason in
`message`. An invalid direction, unconfigured field (other than
`blueprint_version`), or non-scalar column also returns `422`.

When an explicit current version is selected, first-page responses also return
`hidden_outdated_count` and `hidden_outdated_count_capped`. This count ignores
the active search predicates and describes older records across the blueprint
family.

### Search table path projections

For every configured table column, each returned item has
`table_values[field_path]`, an array of scalar values. Relationship edges are
traversed in page-level batches and scalar leaves are read from the target
records' preview projections. Each hop uses the linked record's pinned
blueprint revision and skips linked records the reader may not read. A missing
or incompatible segment yields an empty array; many-valued paths may yield
multiple values.

A relationship-path column with `link: true` also fills
`table_links[field_path]`: one `{id, value}` per value and the record that
holds it, so the table can link each value. Items omit `table_links` when no
column links. A direct relationship column's `table_values` entry already
carries its targets' IDs.

A column with `suffix` paths fills `suffix_values[path]` with each path's value
that the reader may see, read in the same walk as the columns; a column shows
its first listed path's value after each number. Items omit `suffix_values`
when no path has a value. `GET /records/{id}/resolved-preview` returns the
same map for the `suffix` paths of the record's layout, read in the requested
context. See [Unit suffixes](views.md#unit-suffixes).

Direct `related[relationship]` previews remain available for compatibility with
custom one-hop cell renderers. Blueprint responses expose
`table_path_attributes` with each configured path's scalar `value_type` and
whether every hop is single-valued; the Explorer uses that metadata for filter
controls and sortable headers. For a path through a relationship to several
blueprints, `declared_on` lists the blueprints that declare its leaf when not
all of them do; records linked to the others have no value there. A path
also carries its leaf's `name`, and `blueprint_name` when a single blueprint
declares the leaf, which the Explorer shows as the default heading
"Blueprint: field". A blueprint that a published `owned_records` attribute
owns also has `owner: {blueprint, attribute, back_link}`; see
[Owned records](blueprint-relationships.md#owned-records).

## Lexicon

The workspace lexicon translates `{{key}}` / `{{key|context}}` references in
catalog labels (see [translated labels](blueprints.md#translated-labels)).

| Method | Route | Description |
| --- | --- | --- |
| `GET` | `/lexicon/entries?language=` | List entries, optionally for one language (`records.read`; the web app loads it into its `lexicon` i18next namespace). |
| `PUT` | `/lexicon/entries` | Upsert `{"key","context"?,"language","plural_category"?,"text"}` (`blueprints.write`). Takes over a solution-pack entry. |
| `DELETE` | `/lexicon/entries?key=&context=&language=&plural_category=` | Delete one entry; `404` when absent (`blueprints.write`). |
| `GET` | `/lexicon/export?language=` | One language as an import file (`blueprints.read`). |
| `POST` | `/lexicon/import?mode=merge\|replace` | Import a file (`contracts/lexicon-v1.schema.json`, up to 10,000 entries); returns `created`, `updated`, `unchanged`, `deleted` (`blueprints.write`). |
| `GET` | `/lexicon/report?languages=pl,de` | Coverage report (`blueprints.read`). |

Keys and contexts are trimmed and whitespace-collapsed, and must not contain
braces, `|`, or control characters. Languages are BCP 47 tags whose primary
language has known CLDR plural rules; tags are canonicalized (`pt-br` →
`pt-BR`). `plural_category` defaults to `other` and must be used by the
language. Entries return `key`, `context` (`null` for none), `language`,
`plural_category`, `text`, `source` (`workspace` or `solution_pack`),
`solution_pack_id`, and `updated_at`.

The report returns `reference_count`, per-language `translated_count`,
`untranslated` references (never for `en`), and `missing_plural_categories`
(blueprint names and any entry with plural forms), plus `orphaned` keys no
non-deleted blueprint revision or reusable attribute name references.

## Teams

Teams are named groups of workspace members that assignment attributes can
reference as `team:<id>`. `POST /workspace/teams` takes
`{"code","name","member_user_ids"?}`; `PATCH /workspace/teams/{id}` takes
`{"name"?,"member_user_ids"?}` and replaces the whole member list when given.
Codes are unique among non-deleted teams, use `A-Z a-z 0-9 _ -` (at most 128
characters) and cannot change; names are 1–200 characters. Members must be
workspace members. A workspace has at most 1,000 teams of up to 1,000 members.
Responses return `id`, `code`, `name`, `member_user_ids`, `created_at` and
`updated_at`. Deleting a team removes its memberships but keeps the row:
existing assignments still resolve its name through `GET /directory`
(`deleted: true`), and new assignments to it are rejected.

`GET /directory` returns `{"users":[{"id","display_name","email","active"}],
"teams":[{"id","code","name","deleted"}]}`. It includes inactive members and
deleted teams so existing assignments render; only active members and
non-deleted teams can be newly assigned.

`GET /directory/users/{user_id}` returns the profile the web app links every
user name to: `{"id","display_name","email","avatar_file_id","active",
"member_since","teams":[{"id","code","name"}]}`. Former members are included so
their past changes, approvals and comments keep a destination; `teams` lists
non-deleted teams and `avatar_file_id` is `null` unless the membership is
active. Users who were never members of the workspace return `404`.

## Notifications

Each workspace member has an inbox; see [Notifications](notifications.md) for
what creates notifications and who receives them. Every route acts on the
authenticated user's notifications in the current workspace and needs only an
active membership, not a catalog permission. Another member's notification
returns `404`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/notifications` | Newest first, 30 per page. `unread_only=true` skips read notifications; continue with `before_time` and `before_id` from the last item (both or neither). Returns `{"items","has_more","unread_count"}`. |
| `GET` | `/notifications/unread-count` | `{"count"}`. |
| `GET` | `/notifications/{id}` | One notification. |
| `PATCH` | `/notifications/{id}` | `{"read": true}` marks it read, `false` unread. Returns `204`. |
| `POST` | `/notifications/read-all` | Marks every unread notification read. An optional `{"up_to": "<RFC 3339>"}` limits it to notifications created by then, so ones that arrive after a client loaded its list stay unread. Returns `{"updated"}`. |
| `DELETE` | `/notifications/{id}` | Deletes the notification permanently. Returns `204`. |

A notification:

```json
{"id":"…","kind":"record.assigned","title":"Ada assigned you to a Task record","body":null,
 "actor_user_id":"…","actor_display_name":"Ada","actor_email":"ada@example.test",
 "subject":{"kind":"record","id":"…"},"data":{"blueprint_code":"task","blueprint_name":"Task","attribute_code":"assignee"},
 "read":false,"read_at":null,"created_at":"2026-10-08T10:00:00Z"}
```

`subject` is `null` for plain messages, or names an `record` or
`agent_conversation`. `title` is plain text that stands on its own; `kind` and
`data` let clients render their own wording. Unknown future kinds can appear,
so clients should fall back to `title`.

## Saved views and share links

All routes require an authenticated workspace principal with `records.read`.
`GET /saved-views` lists up to 100 of the current user's private and
workspace-visible named views. The optional `q` parameter accepts up to 120
characters and matches names or descriptions, ignoring case.

`GET /saved-views/{id}` reads a named view; `POST /saved-views` creates one.
`PUT /saved-views/{id}` and `DELETE /saved-views/{id}` update or delete a view
owned by the caller. Nonexistent or inaccessible views return 404.

`POST /view-state-links` creates or reuses an unnamed link snapshot. `GET /view-state-links/{id}` reads a snapshot for an authorized workspace member. A link is not anonymous access and does not authorize the subsequent record search.

Creation and update payloads:

```json
{"kind":"explorer_search","name":"My assets","description":"Recently checked","visibility":"workspace","state":{"blueprint":"asset","attributeFilters":[{"field":"status","operator":"eq","value":"active"}]}}
```

Use `visibility: "private"` or `"workspace"` for named views. For a snapshot, omit `name`, `description` and `visibility` when posting to `/view-state-links`; send `kind` and `state`. Responses include `id`, `owner_user_id`, `kind`, `name`, `description`, `visibility`, `state`, `created_at`, `updated_at`. State uses the Explorer URL field names; see [saved views](saved-views.md) for semantics and limits.

## Values from related records

An attribute's [`default_from`](blueprints.md) is applied in the shared record
write path: on create, update, relationship replace and append, inside the
write's transaction after the request's own values and before validation.
Blueprint migrations and history restores do not apply it.

- **When:** for each context in which the path's first relationship gains a
  target it did not link to before, if the attribute holds no direct value in
  that context and the request neither writes nor removes it there. An
  attribute with `context_editable: default` only defaults from a relationship
  in the default context.
- **Source:** later hops and the leaf resolve in that context, each with its
  own `context_fallback`, reading only records the writer may read.
- **Nothing to copy:** no target, a target of a blueprint without the
  attribute, an empty source, an unreadable record, a value the attribute's
  `value_schema` refuses, or an attribute the record's status locks leave the
  attribute empty without an error.
- **Audit:** the defaulted value is part of the write's audit and event. Its
  change in `GET /records/{id}/changes` and its fact in the domain event carry
  `"origin": "default_from"`; values the writer supplied have no `origin`. A
  relationship replace that defaults a value emits `record.updated.v1` instead
  of `relationship.changed.v1`.

`POST /v1/records/default-values` previews the rule for the record form:
`{"blueprint_id", "blueprint_version", "context_id"?, "relationship",
"target_record_id"}` answers `{"values": [{"attribute_code", "value"}]}`, the
values a save linking that target would copy, read with the caller's
permissions. The record form and a new row of an editable incoming
relationship or `owned_records` table (such as an invoice's line items) use it. The row asks for
the defaults of its link to the page's record as soon as it opens. Choosing a
target in the form fills each empty field that
defaults from it, or one still holding the previous default, and says which
record the value came from; a field the user typed in is never changed. The
server rule still applies on save.

The response also carries `suffix_values`: the values of the layout's
[`suffix`](views.md#unit-suffixes) paths that start with `relationship`, keyed
by their full path and read from the target in `context_id`, omitted when none
has a value or the caller may not read the target. The form shows a changed
relationship's units with them before it saves.

## Record batches

`POST /v1/records/batch` applies writes, status transitions, and deletions to
several records atomically: either every operation commits, with its audit
event and domain event, or nothing does.

```json
{
  "operations": [
    {
      "op": "create",
      "record_id": "5b0b8c55-0c55-4cc5-9a0f-4a4c3d1a2b10",
      "blueprint": { "code": "document_revision" },
      "values": [
        { "kind": "scalar", "attribute_code": "label", "context_id": null, "value": "B" },
        { "kind": "scalar", "attribute_code": "status", "context_id": null, "value": "released" },
        { "kind": "relationship", "attribute_code": "previous", "context_id": null,
          "target_record_id": "1f7e2d9a-6a3e-4a8a-9d0c-2f8d4f7f9e11" }
      ]
    },
    {
      "op": "update",
      "record_id": "1f7e2d9a-6a3e-4a8a-9d0c-2f8d4f7f9e11",
      "expected_updated_at": "2026-10-01T09:30:00Z",
      "values": [
        { "kind": "scalar", "attribute_code": "status", "context_id": null, "value": "superseded" }
      ]
    }
  ]
}
```

- `create` takes the `POST /v1/records` fields, including staged `files`,
  plus an optional caller-chosen `record_id`, so later operations can link to
  the new record. Files are claimed only if the batch commits.
  An existing ID returns `409 record_id_taken`.
- `update` takes the `PUT /v1/records/{id}` fields (`values`,
  `relationships`, `remove_values`, `system_tags`, `system_metadata`, and
  `expected_updated_at`). Status transitions are ordinary values and keep their
  rules, including the `expected_updated_at` requirement.
- `delete` takes `record_id` and an optional `expected_updated_at`; a stale
  value returns `409 stale_record`.
- Operations run in order, each seeing the earlier ones, and each validates as
  its single-record endpoint does when it runs: types, schemas, statuses,
  relationship targets and cardinality, unique keys, and hierarchies. Order
  operations so each is valid at its turn, for example release a unique value
  before reusing it.
- A batch has 1–50 operations and at most 1,000 values, relationship targets,
  files, and removals. Each record appears in at most one operation; combine its
  changes. Violations return `422 invalid_input`.
- Every operation is authorized before anything runs: `records.write` on the
  record for updates, `records.delete` for deletes, and workspace
  `records.write` for creates. A personal API token needs each of those
  permissions. Any denial returns `403` for the whole batch.

The response is `200` with one result per operation, in order:

```json
{"operations": [{"op": "create", "record": {}}, {"op": "update", "record": {}}, {"op": "delete", "record_id": "…"}]}
```

When an operation fails, the transaction rolls back and the response keeps
that operation's status and error code. The message starts with
`operation <index>:` and `error.details` adds `operation_index` and
`record_id` to the operation's own details. Each operation's audit event
targets its record and records `metadata.batch` with `operation_index` and
`operation_count`; all share the request and correlation IDs.

## CSV import and export

`POST /v1/records/export` takes a `POST /v1/records/search` body and returns
every record the search finds, in its order, as `text/csv` with a UTF-8 byte
order mark and CRLF line ends. `separator` is `,` (default), `;` or a tab (`%09`).
More than 50,000 records returns `422 csv_export_too_large`. Columns are
attribute codes, plus `code@context` for contexts with values of their own;
relationships name targets by their first single-attribute unique key when
every target blueprint has one, else by label, one per line, sorted by that
name so an export imports back unchanged. Files, owned
records, generated values and balances are left out.

An import needs workspace `records.write`, and only its uploader sees it.

1. `POST /v1/record-imports?blueprint=<code>&file_name=<name>` with the file
   as the body (at most 10 MiB, 50,000 rows, 200 columns) parses it and
   returns `201` with `status: "uploaded"`, the file's `columns` with sample
   values, and a `suggested_mapping` from the headers. A file that is not
   UTF-8, empty, malformed, or over a limit returns `422` with a `csv_*` code.
2. `POST /v1/record-imports/{id}/preview` with
   `{"mapping": {"columns": [{"column", "attribute_code", "context_code"?,
   "relationship_match"?: "label" | "key"}], "update_key"?}}` returns `202`
   and queues a `record_import.v1` task (`status: "previewing"`). It runs
   every row through the [record batch](#record-batches) path in transactions
   it rolls back, then sets `status: "previewed"` and `preview: {create_count,
   update_count, invalid_count}`. With `update_key`, a row whose key value
   matches a record updates it; other rows create records. Empty cells write
   nothing.
3. `POST /v1/record-imports/{id}/start` returns `202` and imports the
   previewed rows with the previewed mapping, a batch at a time, as the
   uploader: their permissions are checked again for every batch, and audit
   events carry `action: "attricat.record_import.apply"`. Rows with issues are
   skipped. The import ends `completed` with `created_count`, `updated_count`
   and `failed_count`, or `failed` with `failure: {code, message}`.

While a task runs, `processed_rows` grows. `issues` lists up to 1,000
`{row, column, code, message, details}`; `row` is the spreadsheet row number
with the header as row 1, and `column` the file column index. A call in a
state that does not allow it returns `409 record_import_state_conflict`.

## Workspace exports

`POST /workspace/exports` starts a full export of the workspace: every
blueprint revision, record, value, relationship, comment, value history entry,
saved view, context and publication, and the original of every stored file, in
one ZIP archive. See [Workspace exports](workspace-exports.md) for what the
archive holds and how it is written. It returns `202` with the new export, or
`200` with the one already `queued` or `running`; only one runs at a time.

Each export is `{ "id", "status", "requested_by", "requested_by_user_id",
"records_total", "records_done", "files_total", "files_done", "bytes_written",
"byte_size", "failure_code", "created_at", "started_at", "completed_at",
"expires_at" }`. `status` is `queued`, `running`, `ready`, `failed` or
`expired`; `requested_by` is `member` or `operator`. The totals are counted
when the export starts.

`GET .../download` streams a `ready` archive as `application/zip` with
`Content-Disposition: attachment`, until `expires_at`
(`WORKSPACE_EXPORT_RETENTION_DAYS`, default 7 days). Any other status, and a
`ready` export past `expires_at`, returns `409 workspace_export_not_ready`
with `details.status`. A single `Range` request returns `206`, so a large
archive can be resumed. Starting and downloading are audited as
`workspace.export.start` and `workspace.export.download`.

## Single sign-on

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/auth/oidc/start` | Public. Start signing in from `login_identifier` and an optional `invitation_secret`, or from `email`, whose domain the operator routed to a workspace (`404 sign_in_domain_unknown` otherwise). Returns `authorization_url` and sets a cookie. |
| `GET` | `/auth/oidc/callback/{workspace_id}` | Public. The provider's redirect target. Redirects to `/oidc/complete`, with `?error=<code>` on failure or `?linked=true` after linking. |
| `POST` | `/auth/oidc/invitation` | Public. From an invitation's `secret`, returns its `login_identifier`, the provider's `display_name` or `null`, and `password_allowed`, whether `/auth/login` can accept it. |
| `GET`, `POST` | `/auth/oidc/link` | The caller's link status; start linking the signed-in account. `POST` needs a browser session. |
| `DELETE` | `/workspace/members/{member_id}/identity` | Remove a member's links in this workspace (`workspace.manage`). |

See [OpenID Connect sign-in](authentication.md#openid-connect-sign-in).

## Command-line login

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/auth/cli-login/requests` | Public. Start an `acli login` from `client_name`, `code_challenge` (base64url SHA-256 of the client's verifier) and an optional loopback `callback_port`. Returns `user_code`, `verification_url`, `expires_at` and the polling `interval` in seconds. |
| `POST` | `/auth/cli-login/token` | Public. Redeem an approved request with `code_verifier` and, for a listening client, `approval_code`. Returns `token_id`, `secret`, `expires_at`, `user_id` and `workspace_id`. Fails with `cli_login_pending` (400) before a decision, `cli_login_denied` (403) once, and `cli_login_expired` (410) otherwise. |
| `GET` | `/auth/cli-login/requests/{user_code}` | A live request's `client_name`, `listening`, `decision` and `expires_at`. Needs a browser session. |
| `POST` | `/auth/cli-login/requests/{user_code}/approve` | Approve; needs a browser session and `tokens.manage`. Returns `redirect_url`, the loopback address to send a listening client to, or `null`. |
| `POST` | `/auth/cli-login/requests/{user_code}/deny` | Deny; needs a browser session. Returns `redirect_url` like approval. |

See [Command-line login](authentication.md#command-line-login).

## Identity provider

`GET`, `PUT`, `PATCH` and `DELETE /workspace/identity-provider` manage the
workspace's OpenID Connect provider and require `workspace.manage`; a workspace
has at most one. The operator API has the same operations for any workspace.

`PUT` takes `issuer`, `client_id`, `display_name` and `client_secret`. The secret
is required for a new provider, issuer or client ID, otherwise leaving it out keeps
the stored one, and no response ever includes it. The issuer is an HTTPS URL compared exactly, so
keep any trailing slash the provider uses. Each response adds `redirect_uri`, this
workspace's address to register with the provider, which is `null` when
provider sign-in is not configured (`OIDC_CALLBACK_URL`, or `ATTRICAT_WEB_URL` with
the `identity_provider_credential_key` secret).

A new provider is unverified and off. A test sign-in sets `verified_at`, and only
then does `PATCH { "enabled": true }` succeed, or the call fails with
`409 identity_provider_not_verified`. `PATCH { "password_sign_in": "owners" }`
needs an enabled provider, or fails with `409 identity_provider_not_enabled`.
Changing the issuer or client ID discards verification, turns the provider off
and restores password sign-in for everyone, because the new settings are
unproven. Changing the name or the secret does not. Turning it off also restores
password sign-in. These changes are audited as `workspace.identity_provider.update`
and `workspace.identity_provider.delete`.

## Workspace usage

`GET /workspace/usage` (`usage.read`) returns the workspace's records and
stored file bytes against its limits: `{ "records", "files", "reconciled_at" }`,
each meter `{ "used", "limit", "allowed", "state", "exceeded_at",
"grace_ends_at" }`. When a limit and its grace allowance are used up, creating
a counted record fails with `409 record_limit_reached` and uploading with
`409 file_storage_limit_reached`; edits, exports and deletes never do. See
[Workspace usage and limits](usage-limits.md).

## Operator API

Below `/api/operator`, for whoever runs the deployment rather than a member of
a workspace: a control plane or an administrator's `acli`. These routes exist
only when the `operator_api_token` secret is set, otherwise they return `404`,
and demo deployments refuse them. They accept only
`Authorization: Bearer <operator token>`: personal tokens and browser sessions
get `401`, and the operator token authenticates nothing else. Block the prefix
at the proxy so that only trusted networks reach it.

| Method | Path | Description |
| --- | --- | --- |
| `PUT` | `/operator/workspaces/{id}` | Create a workspace and invite its owner. |
| `GET` | `/operator/workspaces` | Workspaces, oldest first, with `limit`, `offset` and `x-next-offset`. |
| `GET` | `/operator/workspaces/{id}` | One workspace. |
| `POST` | `/operator/workspaces/{id}/owner-invitation` | Replace the owner invitation. |
| `POST` | `/operator/workspaces/{id}/suspend` | [Suspend](#suspending-and-deleting-a-workspace) a workspace. |
| `POST` | `/operator/workspaces/{id}/resume` | Resume a suspended workspace. |
| `DELETE` | `/operator/workspaces/{id}` | Start deleting a suspended workspace; `202` with its deletion. |
| `GET` | `/operator/workspaces/{id}/deletion` | A deletion's progress, also after it finished. |
| `GET`, `PUT`, `PATCH`, `DELETE` | `/operator/workspaces/{id}/identity-provider` | Manage a workspace's [identity provider](#identity-provider). |
| `GET` | `/operator/workspaces/{id}/agent-usage` | A workspace's [agent usage](#agent-usage-and-budget) in one month, `?month=YYYY-MM` as for members. |
| `GET`, `PUT` | `/operator/workspaces/{id}/agent-budget` | Read or set a workspace's monthly agent token budget. |
| `PUT` | `/operator/workspaces/{id}/billing-contact` | `{ "email" }`: name whoever pays for the workspace, or `null` for nobody. The address need not be a member's. Its account cannot be deleted by its owner meanwhile; see [Deleting an account](authentication.md#deleting-an-account). Returns the workspace. |
| `GET`, `PUT` | `/operator/workspaces/{id}/controls` | Read or replace a workspace's [controls](#workspace-controls): its extension allowlist, agent switch and demo switch. |
| `GET`, `PUT`, `DELETE` | `/operator/workspaces/{id}/sample-accounts` | Read, give or withdraw a demo workspace's [sample accounts](demo-workspaces.md#sample-accounts) and their shared password. |
| `POST` | `/operator/accounts/erase` | `{ "email" }`: [erase a person's account](authentication.md#deleting-an-account) in every workspace, for a request the person cannot make themselves. `200` with `billing_contact_workspaces`, the `id` and `name` of each workspace whose billing contact was the erased address, for the operator to settle; `404 not_found` for an address no person's account holds, an already erased account or a sample account; `409 account_sole_owner` while the account is a workspace's only active owner. |
| `POST` | `/operator/workspaces/{id}/demo-reset` | [Reset a demo workspace](demo-workspaces.md#resetting-a-demo) to its starting state and reinstall its solution pack. |
| `GET`, `PUT` | `/operator/workspaces/{id}/sign-in-domains` | Read or replace `{ "domains": [...] }`, the email domains whose single sign-on starts in this workspace (at most 50). Domains are lowercased and deduplicated; `422 invalid_sign_in_domain` for one that is not a domain name, `409 sign_in_domain_taken` when another workspace has it. Audited as `workspace.sign_in_domains.update`. See [Email-domain routing](authentication.md#email-domain-routing). |
| `GET` | `/operator/solution-packs/catalog` | The [solution packs](#solution-pack-installs) this installation can install. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs` | Plan a catalog pack and start applying it, or return the install an identical earlier request started. |
| `GET` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}` | An install's progress, result and errors. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}/abandon` | Give up on an install that cannot finish, so that another can start. |
| `GET`, `POST` | `/operator/workspaces/{id}/exports` | List a workspace's exports or [start one](#exporting-a-workspace), also while it is suspended. |
| `GET` | `/operator/workspaces/{id}/exports/{export_id}` | One export and its progress. |
| `GET` | `/operator/workspaces/{id}/exports/{export_id}/download` | Stream a finished export's archive, also while the workspace is suspended. |
| `DELETE` | `/operator/workspaces/{id}/members/{user_id}/two-step` | Remove a member's two-step login, for someone who lost their app and recovery codes. It belongs to the account, so it changes every workspace the account is in. `404` for someone who is not a member, `409 two_step_not_enabled` without one. Audited as `auth.two_step.reset`. |
| `PUT` | `/operator/workspaces/{id}/usage-limits` | Set `record_limit` and `file_bytes_limit` (bytes); a missing or `null` limit is unlimited. Returns the workspace. |

`PUT` takes `name`, `login_identifier`, `owner_email` and an optional
`owner_display_name`. The caller generates the UUID, which makes a retry safe:
`201` created it, `200` means an identical earlier request stands (any step it
did not finish is finished, and no second email goes out while an invitation is
pending), and `409 workspace_conflict` means the ID exists with other values.
`409 login_identifier_taken` means another workspace holds the identifier.
Attricat does not verify that a caller owns an identifier's domain, and an
identifier cannot change, so a control plane must check ownership first.

Each response is `{ "id", "name", "login_identifier", "state", "suspended_at",
"owner_email", "billing_contact_email", "has_active_owner",
"owner_invitation_expires_at", "created_at", "updated_at", "usage" }`. `state`
is `active`, `suspended` or `deleting`, and `usage` is the workspace's
[usage](#workspace-usage) for invoicing. `owner_email` is the address the
workspace was created for, `null` once that person's account is erased, and
`billing_contact_email` is whoever pays for it, `null` until the operator
names someone.
A new workspace has no owner until someone accepts the invitation, which lasts
seven days. Being named grants nothing before that. Attricat emails the owner:
an onboarding link for a new address, an acceptance link for an existing
account. When that email fails the invitation is withdrawn and the response is
`502 invitation_delivery_failed`, so repeat the request.

`POST .../owner-invitation` takes an optional `owner_email` and
`owner_display_name`, retires the previous link and sends a new one. Use it when
an invitation expired or went to the wrong address. Once the address changes,
repeat `PUT` requests must name the new one. It returns
`409 workspace_owner_exists` when the workspace has an active owner.

### Workspace controls

`GET .../controls` returns `{ "extension_allowlist", "agents_enabled", "demo" }`.
A workspace starts with
`{"extension_allowlist": null, "agents_enabled": true, "demo": false}`, which
behaves exactly like a self-hosted installation. `PUT` takes every field and
replaces them all, so a request cannot reset one by leaving it out; repeating
a request changes nothing.

- `extension_allowlist` is `null` for no allowlist, or an array of at most 500
  extension IDs (no release pins), returned sorted and without repeats. An
  empty array allows no extension. The workspace cannot install (from a
  registry or by side-loading), upgrade or enable an extension the list leaves
  out: those requests return `403 extension_not_allowed` with the
  `extension_id`. An installed extension taken off the list stops running at
  once, as the [workspace extensions mode](extensions.md#extension-allowlist)
  stops one: no server operations, schedules, webhooks, event handlers, host
  calls, storage or client contributions. Its installation state, grants,
  configuration, secrets and storage are kept, and putting it back on the
  list restores it as it was. The allowlist narrows the deployment's
  `EXTENSIONS_MODE` and `EXTENSION_DENYLIST`; it cannot allow what they block.
- `agents_enabled: false` turns agents off for the workspace. Every
  [`/agent` route](#agents) returns `403 agents_disabled`, queued runs fail
  with that code instead of starting, and sessions report
  `agents_enabled: false` and `capabilities.agents_run: false`, so the web app
  hides its agent entry points. Conversations and runs are kept.
- `demo: true` makes the workspace a public demo: the requests
  `ATTRICAT_DEMO_MODE` refuses return `403 disabled_in_demo` in it, and its
  agent can only read. Other workspaces are unaffected. Turning it off while
  the workspace has sample accounts returns `409 demo_sample_accounts_exist`.
  See [Demo workspaces](demo-workspaces.md).

Workspace administrators see the allowlist read-only at
`GET /workspace/extension-allowlist` and the agent switch in their session.

The operator's actions appear in the workspace's audit log as
`workspace.create`, `workspace.owner_invitation.create` and
`workspace.controls.update`, `workspace.usage_limits.update`,
`workspace.sample_accounts.set`, `workspace.sample_accounts.withdraw` and
`workspace.demo_reset`, with no actor
user and `metadata.actor` set to `operator`. The bootstrap workspace is listed like
any other.

### Suspending and deleting a workspace

`POST .../suspend` stops everyone from using the workspace and keeps
everything in it. Browser sessions, personal API tokens, command-line logins,
workspace discovery, password and single sign-on sign-in answer
`403 workspace_suspended`, which the web app shows instead of the workspace;
signing out still works. The public routes that act for a workspace (extension
webhooks, extension file links and OAuth callbacks) refuse it too. Background
work pauses: queued tasks (agent runs, event deliveries, rule and workflow runs,
blueprint migrations, extension operations), schedules, connector jobs, event
intake and file processing are not started for the workspace, and work already
running when it was suspended finishes. Housekeeping that only removes expired
data, such as retention sweeps and abandoned upload cleanup, keeps running, and
so do [workspace exports](#exporting-a-workspace), which only the operator can
start or download while the workspace is suspended.
Other workspaces are not affected.

`POST .../resume` makes the workspace usable again; paused work continues where
it stopped. Both requests are idempotent and return the workspace. They are
recorded in its audit log as `workspace.suspend` and `workspace.resume`.

Deletion takes two steps: suspend, then `DELETE`. `DELETE` on an active
workspace returns `409 workspace_not_suspended`, and the bootstrap workspace
that `ATTRICAT_WORKSPACE_ID` names cannot be deleted
(`409 bootstrap_workspace_protected`). A background task then removes every row
that belongs to the workspace, in every table with a `workspace_id` and the
rows that depend on them, and afterwards every stored object those rows named:
files and their variants, extension packages and operation artifacts,
presentation assets and solution-pack uploads. The task survives restarts,
retries when object storage is unavailable and can be repeated safely; a second
`DELETE` returns the same deletion. While it runs, the workspace's state is
`deleting`, members are refused as if it were suspended, and suspend, resume
and owner invitations return `409 workspace_deletion_in_progress`.

User accounts are shared between workspaces. An account that belonged to the
deleted workspace is deleted with it only when nothing else needs it: it is a
member of no other workspace and has no pending invitation to one. Its
password, sessions, tokens and single sign-on links go with it. Every other
account stays, with only its membership in the deleted workspace removed.

`GET .../deletion` and `DELETE` return `{ "workspace_id", "phase",
"requested_by", "requested_at", "completed_at", "rows_deleted",
"objects_deleted", "objects_remaining", "users_deleted", "attempts",
"last_error_code", "last_error_at" }`. `phase` moves from `rows` to `objects` to
`completed`. `last_error_code` is `object_storage_unavailable` or
`row_deletion_failed` while the task waits to retry. This record is all that is
kept of the workspace: its ID, who asked (`operator`) and when, and no customer
data. Once it completes, `GET /operator/workspaces/{id}` returns `404`, and
`PUT` with the same ID returns `409 workspace_deleted`, so an ID is never
reused.

### Solution pack installs

A control plane can set a workspace up for a use case by installing a
[solution pack](solution-packs.md) when it creates the workspace, for example
the one a customer picked at signup. The packs it can install are those the
deployment offers in its catalog: a directory, named by
`SOLUTION_PACK_CATALOG_DIR` (see [configuration](configuration.md)), holding
reviewed pack archives and a `catalog.json` that lists them:

```json
{
  "format_version": 1,
  "solution_packs": [
    {
      "archive": "example-1.2.0.tar.zst",
      "prefix": "example",
      "names": { "en": "Example", "pl": "Przykład" }
    }
  ]
}
```

`archive` is a file name in the same directory, `prefix` is the
[plan prefix](solution-packs.md#create-and-review-a-plan) of the codes the
pack creates, and `names` gives the pack's name in every language of the web
app. The archives are validated at startup; an unreadable or invalid catalog,
or two archives of one pack ID, stop it. To change the catalog, change the
directory and restart. Without the setting the catalog is empty.

`GET /operator/solution-packs/catalog` returns, by pack ID,
`[{ "id", "version", "names": { "en", "pl" }, "sample_data", "archive_sha256", "prerequisites" }]`;
`sample_data` says whether the pack ships optional sample records.
`prerequisites` lists, as `{ "id", "version" }` with `version` a semver range,
the packs that must already be applied in the workspace. Because a workspace
takes one install, a pack with prerequisites cannot be installed through this
API: its plan is refused with `409 solution_pack_install_blocked` and a
`prerequisite_missing` conflict. Do not offer such a pack at signup.

`POST .../solution-pack-installs` takes
`{ "pack_id": "...", "include_sample_data": false }`; both fields are
required. It runs the same plan and apply steps as a workspace administrator
would, with fixed choices: the catalog's prefix, published blueprints, and no
existing resources mapped. It creates the plan, installs the extensions the
pack requires from the official registry (subject to the workspace's
[extension allowlist](#workspace-controls)), starts the application, and
returns `201` with the install while the remaining steps run in the
background. Poll `GET .../solution-pack-installs/{install_id}` until `state`
is no longer `running`.

A workspace takes one install. A repeated request for the same pack and
sample-data choice returns that install with `200`, whatever its state, and
continues it when it stopped (`failed`, or `running` after a restart
interrupted it): each step commits on its own, so nothing is applied twice.
The request is refused with:

- `422 solution_pack_not_in_catalog`, with `details.pack_id`, for a pack the
  catalog does not offer;
- `409 solution_pack_install_conflict`, with the `install_id`, `pack_id` and
  `include_sample_data` of the workspace's install, when the workspace already
  has another pack, or this pack with the other sample-data choice. Any
  application counts, also one a member applied, unless it was abandoned;
- `409 solution_pack_install_blocked` when the plan cannot apply. Its
  `details` hold the `plan_id` and `findings`: the plan's `conflicts` (each
  `{ "position", "resource_kind", "logical_key", "action", "reason_code" }`)
  and its blocked `extension_requirements` (each `{ "logical_key",
  "extension_id", "reason_code" }`). Nothing is changed; the plan expires
  unused;
- `403 workspace_suspended` for a suspended workspace and
  `409 workspace_deletion_in_progress` for one being deleted. Steps already
  running when a workspace is suspended finish;
- the errors a member's apply returns, such as
  `503 service_unavailable` while the official extension registry cannot be
  read.

Saved searches the pack seeds need a person to own them, as they would belong
to the administrator who applied the pack. An operator install gives them to
the workspace's longest-standing active owner, or, before anyone has accepted
the owner invitation, to the person it invites, who owns them on accepting.
They are shared with the whole workspace either way, and their owner can edit
or delete them. When `POST .../owner-invitation` names someone else before the
first owner joins, the searches pass to the new invitee, and the
`workspace.owner_invitation.create` audit event records
`metadata.saved_searches_handed_over`. An install into a workspace with neither
an owner nor an owner invitation fails at its first saved search.

An install is the workspace's solution-pack application, and its ID is the
application's ID, which `GET /solution-packs/applications/{id}` also shows to
the workspace's administrators. The install routes return:

```json
{
  "id": "…", "plan_id": "…", "pack_id": "example.pack", "pack_version": "1.2.0",
  "include_sample_data": true, "state": "running",
  "steps": { "total": 12, "completed": 7, "failed": 0, "pending": 5 },
  "errors": [],
  "diagnostic_code": null, "diagnostic_message": null,
  "started_at": "…", "updated_at": "…", "completed_at": null
}
```

`state` is `running`, `completed`, `failed`, `abandoned` or `invalid`.
`errors` lists the failed steps with their `logical_key`, `resource_kind`,
`diagnostic_code` and `diagnostic_message`. An install of another workspace
answers `404`, like an unknown one.

`POST .../abandon` gives up on an install that is not `completed`, for
example one that keeps failing. What it already created stays in the
workspace as ordinary data, and the workspace can then take a new install.
A completed install cannot be abandoned
(`409 solution_pack_application_invalid`).

The workspace may have no owner yet, so installs act as the operator: their
audit events have no actor user, the action `solution_pack.operator_install`,
and `metadata.actor` set to `operator` with the `pack_id` and `pack_version`.
Sample records carry the `attricat.sample` system tag like any pack's samples,
so they install past a [record limit](#workspace-usage) and do not count toward
it until someone keeps one as real data; see
[sample data](solution-pack-sample-data.md).

### Exporting a workspace

The operator routes below `/operator/workspaces/{id}/exports` start, follow
and download [workspace exports](#workspace-exports) exactly as owners do,
for any workspace, and they keep working while the workspace is suspended, so
a control plane can hand a customer their data after cancellation: suspend
the workspace, start an export, poll it until `ready`, then download it and
pass it on, and only then delete the workspace. Members, owners included, stay
refused while it is suspended. A workspace whose deletion was requested
cannot be exported (`409 workspace_deletion_in_progress`), and an export of it
that was still running fails. The operator's exports are audited with
`metadata.actor: "operator"` and have `requested_by: "operator"`.

### Agent usage and budget

Attricat meters what each workspace's agent uses, for billing it per month:
runs, model calls (and how many failed), input and output tokens per model,
and the tool calls the model asked for, each attributed to the member who made
the request and to its conversation. A run counts once, when it is accepted;
each request to the model during it is a model call, and so are naming a
conversation and proposing form values. Months are UTC calendar months.
Tokens are those the provider reports: Chat Completions streams report them
only with `LLM_STREAM_USAGE=true` (see [configuration](configuration.md)), the
Responses API and replies that are not streamed always do. A failed call
counts without tokens.

Both usage routes return:

```json
{
  "month": "2026-12",
  "budget_tokens": 2000000,
  "used_tokens": 1520400,
  "totals": { "runs": 41, "model_calls": 133, "failed_model_calls": 2, "input_tokens": 1480000, "output_tokens": 40400, "tool_calls": 96 },
  "models": [{ "model": "gpt-4o-mini", "runs": 41, "model_calls": 133, "...": "..." }],
  "users": [{ "user_id": "…", "display_name": "Ada", "email": "ada@example.com", "runs": 30, "...": "..." }]
}
```

`used_tokens` is input and output tokens together, which is what the budget
counts. `models` is sorted by name and `users` by tokens, most first; a member
who left keeps their row. Usage stays when conversations, runs or members are
deleted, and when the catalog is reset.

The operator sets the budget with `PUT .../agent-budget` and
`{ "monthly_token_budget": 2000000 }`, or `null` for none, which is the default
and means unlimited. The field is required, and a value must be from 1 to
9007199254740991. The change is audited as `workspace.agent_token_budget.update`.
Once a month's tokens reach the budget, new agent requests and form-value
proposals are refused with `409 agent_token_budget_reached`; runs already
accepted, including those waiting for an approval, finish, so a month can end
slightly over its budget. When a month's tokens first reach 80% and then 100%
of a budget, its owners get an `agent.token_budget` notification with
`threshold_percent`, `budget_tokens`, `used_tokens` and `month` in its `data`.

## Errors

Every failure returns `{ "error": { "code", "message", "details"? } }` with the
HTTP status. Switch on `code`; `message` is for people and may change.
[`contracts/api-error-codes.json`](../contracts/api-error-codes.json) lists
every code. Codes and statuses for write failures follow one rule:

- `409` means the current state of other data blocks the write: another record
  holds the key, the record is locked, a revision changed, or existing data
  violates a constraint you are enabling. Change or inspect that other data.
- `422` means the submitted content itself fails validation or declared
  checks. Change the request.

`403` refuses the actor (permissions, transition roles, separation of duties)
and `428` asks for an optimistic-concurrency precondition.

`error.details` is present only for the codes below. Check failures use
`details.violations[]`; every other code uses a flat object. Agent tool
results report the same `code`, `message` and `details`.

| Status | Code | `error.details` |
| --- | --- | --- |
| `422` | `record_check_failed`, `transition_conditions_unmet`, `rule_violation` | `violations` (see below) |
| `422` | `publication_checks_failed` | `violations` and `context` (the channel's context code) |
| `422` | `attribute_value_schema_mismatch` | `attribute`, `instance_path` (JSON Pointer of the failing value) |
| `422` | `record_schema_mismatch` | `context`, `instance_path` |
| `422` | `extension_destination_mismatch` | `host_permission_id` and `destination`: the `host:port` the grant must approve, or `null` when the configuration names no usable origin |
| `409` | `extension_destination_unapproved` | `host_permission_id` and `destination`: enabling needs this required rule's current destination approved first |
| `422` | `extension_command_rejected` | `extension_id`, `rejection_code` and `reason`: a 1.3 extension command refused the request; `reason` is the extension's own message for the person |
| `422` | `duplicate_needs_unique_values` | `attributes`: the required unique-key attribute codes a copy would leave out |
| `422` | `duplicate_value_not_accepted` | `attribute_code`: a duplicate value for an attribute whose value the copy keeps |
| `422` | `invalid_blueprint_definition`, `invalid_rule_definition`, `invalid_workflow_definition` | `reason`: what is wrong with the definition, without the code's own prefix |
| `400` | `ambiguous_reverse_relationship` | `path`, `blueprint`, `target`, and `relationships`: a query selector or filter path reaches back through `blueprint`, which links to the searched blueprint `target` through each of `relationships` |
| `400` | `invalid_relationship_match` | `field`, `value`, and `allowed`: a relationship filter's `match` is not one of `allowed` |
| `422` | `relationship_path_type_conflict` | `path`, `segment`, and `conflicts`: groups of `{ value_type, blueprints }`, or for a relationship the path continues through `{ targets, blueprints }`; the target blueprints a path passes through declare `segment` differently |
| `422` | `relationship_target_type_mismatch` | none; the target's blueprint is not in the attribute's `target_blueprint_codes` |
| `428` | `status_precondition_required` | none; resend with `expected_updated_at` |
| `403` | `status_transition_forbidden` | `attribute`, `context`, `from`, `to`, `reason` |
| `403` | `status_separation_of_duties` | `attribute`, `context`, `edge` (the earlier transition made by this user); never returned to holders of `records.unlock` |
| `409` | `record_locked` | `attribute`, `context`, `status` (the locking status) |
| `422` | `solution_pack_not_in_catalog` | `pack_id`: the pack the operator asked for; see [Solution pack installs](#solution-pack-installs) |
| `409` | `solution_pack_install_conflict` | `install_id`, `pack_id` and `include_sample_data` of the workspace's existing install |
| `409` | `solution_pack_install_running` | `install_id`: the workspace's install still running; see [Resetting a demo](demo-workspaces.md#resetting-a-demo) |
| `409` | `sample_account_taken` | `email`: a sample account address that belongs to a member or invitee of another workspace |
| `409` | `account_billing_contact` | `workspaces`: the `id` and `name` of each workspace whose billing contact is the account's address, and `workspace_names`: those names in one string |
| `409` | `account_sole_owner` | `workspaces`: the `id`, `name` and `has_billing_contact` (somebody else is named as paying for it) of each workspace the account is the only active owner of, and `workspace_names`: those names in one string |
| `409` | `solution_pack_install_blocked` | `plan_id` and `findings`: the plan's `conflicts` and blocked `extension_requirements` |
| `409` | `agent_token_budget_reached` | `budget_tokens` and `used_tokens`: the workspace's monthly agent token budget and this month's tokens; see [Agent usage and budget](#agent-usage-and-budget) |
| `409` | `workspace_export_not_ready` | `status`: the export's status, `expired` also for a `ready` export past `expires_at`; see [Workspace exports](#workspace-exports) |
| `409` | `status_not_locked` | `attribute`, `context`, `status`; an unlock named a status that does not lock the record |
| `409` | `unique_key_conflict` | `key`, `context`, normalized `values`, `conflicting_record_id` |
| `409` | `unique_key_duplicates` | `duplicates` (up to 20 `{ key, context, values, record_ids }`) and `total`; returned by blueprint publication and context reparenting |
| `409` | `relationship_cycle` | `attribute`, and `path`: record IDs from the written record back to it |
| `409` | `relationship_hierarchy_violations` | `attribute`, `cycles`, `multiple_parents`; returned by blueprint publication |
| `409` | `relationship_cardinality_conflict` | `attribute`, `context_id`, `source_record_id`, `target_record_id`, `conflicting_source_record_id` |
| `409` | `record_id_taken` | `record_id` |
| `409` | `record_import_state_conflict` | `status`: the import's current status |
| `422` | `csv_malformed` | `line` where the file stops being valid CSV |
| `422` | `csv_row_too_long` | `row` and `columns`: a row with more non-empty values than the header has columns |
| `422` | `csv_too_many_rows`, `csv_too_many_columns`, `csv_export_too_large` | `max` |
| `422` | `generated_attribute_readonly` | `attribute`: a generated attribute, which no client can write |
| `409` | `generated_sequence_not_raised` | `current` next value and the lower `requested` one; counters can only be raised |
| `409` | `generated_reset_changed` | `attribute`, and the `previous` and `requested` `reset`; a blueprint revision cannot change the `reset` of an attribute an earlier revision generated |
| `422` | `balance_attribute_readonly` | `attribute`: a [balance](movements.md), which only movements change |
| `422` | `movement_attribute_readonly` | `attribute`: the result, or the target link of a movement whose target is not `editable` |
| `409` | `balance_below_minimum` | `attribute`, target `record_id`, and `available`, `requested`, `minimum` as decimal strings; `reserved` when the balance has reservations, with `available` the free amount |
| `409` | `balance_record_not_empty` | `attribute` and its `balance` (decimal string) |
| `409` | `movement_target_missing` | target `blueprint` and `key` |
| `422` | `movement_quantity_invalid` | `attribute`: the quantity, missing or not greater than zero |
| `409` | `movement_factor_invalid` | `attribute`: the linked record's factor, missing or not greater than zero |
| `409` | `movement_immutable` | `attribute` a movement read or set; reverse the record instead |
| `409` | `movement_target_key_immutable` | `attribute` of the unique key movements find the record by |
| `409` | `referenced_value_locked` | `attribute` declaring `lock_when_referenced` of a record another record links to |
| `409` | `movement_record_undeletable` | none |
| `409` | `movement_already_reversed` | `record_id` and the existing reversal `reversed_by` |
| `409` | `movement_reversal_of_reversal` | `record_id` of the reversal that was to be reversed |
| `409` | `movement_not_applied` | `record_id` of a record with no applied movement to reverse |
| `409` | `movement_lines_locked` | `order_id` whose lines' movements applied |
| `422` | `movement_lines_exceeded` | `limit` of lines one transition applies |
| `422` | `movement_reversal_mismatch` | `attribute` of the reversal that differs from the original |
| `422` | `movement_target_mismatch` | `attribute` of the record, `key_attribute` of the picked target and its `record_id`, when a key value differs from the target's |
| `409` | `annotation_revision_conflict` | `expected`, `actual` revisions |
| `409` | `rule_dry_run_required` | none when no completed full dry run of the definition exists; run `run-now` with `"dry_run": true` first, and the unsaved `definition` when saving a change. When the latest one was truncated: `truncated: true` and `existing_violations` (found among the candidates it checked), with a distinct message; pass `accept_existing_violations` |
| `409` | `rule_has_existing_violations` | `existing_violations` (a count); fix the records or pass `accept_existing_violations` |
| `409` | `code_taken` | `resource`: `blueprint`, `context`, `workflow`, `rule`, `team`, `reusable_attribute`, `reusable_attribute_group` or `connection`, whose code or name is already in use |
| `409` | `blueprint_revision_unchanged` | `version`: the latest revision, which the definition is identical to; an earlier revision's definition can be saved again |
| `409` | `rule_revision_unchanged` | `version`: the rule's current revision, which the definition is identical to; an earlier revision's definition can be saved again |
| `409` | `stale_rule` | `version`: the rule's current revision, which isn't the sent `expected_version` |
| `422` | `invalid_comment` | `max` characters |
| `422` | `password_too_short`, `password_too_long` | `min` characters or `max` bytes |
| `422` | `invalid_display_name` | `min` and `max` characters |
| `422` | `text_length_invalid` | `field`, `min` and `max` characters |
| `422` | `https_required` | `field`: the URL that must use HTTPS |
| none | `export_job_resync_failed` | never an error response: an [export retry](#routes)'s `job_errors` item for a job that could not start a resync, with `job_id` and `job_code`. A cause with a more specific code (such as `not_found`) keeps that code and its details, plus `job_id` and `job_code` |
| `403` | `data_quality_filter_forbidden` | `permission`: `rules.read`, which a record search's `data_quality` filter requires |
| `403` | `extension_not_allowed` | `extension_id`: the workspace's [extension allowlist](#workspace-controls) leaves it out |

A failed [record batch](#record-batches) operation keeps that operation's
status, code and details, and adds `operation_index` and `record_id`.

The `violations` shape (at most 50 items with `source`, `code`, `message`,
`contexts`, `attributes`, and `severity`, `transition` and `evidence` where
they apply) is defined in
[JSON Schema Validation](json-schema-validation.md#error-details). For a
blocked status change, read the status-transitions route.

Other codes carry no details. Common ones are `invalid_input`, `bad_request`,
`not_found`, `forbidden`, `unauthenticated`, `conflict` (a unique value is already
in use), `stale_record`, `idempotency_key_reused`,
`payload_too_large`, `rate_limited`, `storage_unavailable`, `agents_disabled`
(the operator turned agents off for the workspace) and `internal_error`.

## Record system annotations

Records include `system_tags` (an array of unique, non-empty strings) and
`system_metadata` (a JSON object, up to 64 KiB). These fields are
outside the versioned blueprint and EAV value model. Operators and automation
can store workflow markers and diagnostic data there without changing the
record's schema. They are returned with record reads and form responses, but never added
to projections or views.

`POST /v1/records` accepts both fields; omitted values default to `[]` and
`{}`. `PUT /v1/records/{id}` accepts either field independently; omitted fields
are retained, while `[]` or `{}` clears the corresponding value.

Tags have three forms. Ordinary tags are free text without the `attricat.`
prefix. Extension tags are `<extension-id>:<tag>`, written through annotations.
Core tags start with `attricat.` and contain no `:`
(`attricat_validation::system_tags`). No caller may add or remove a Core tag:
a write that names one the record lacks fails with `invalid_system_tags`, and a
whole-list write keeps the record's Core tags, except that it may drop the sample
marker. Record copies drop Core tags. Search may filter and sort by them. Core
sets:

- `attricat.sample` on sample records a solution pack installs.
- `attricat.needs_attention` on records with at least one open rule finding.
  Rule runs and finding acknowledgements update it in the transaction that
  changes the findings, without touching `updated_at` or emitting events, and
  workspace initialization at startup reconciles it with the findings. Search accepts
`system_tags` (at most 20); returned records must contain every supplied tag, making it
suitable for finding a marked batch before applying a bulk workflow. Search
result items include each record's `system_tags`.

`POST /v1/records/facets/system-tags` lists the tags a blueprint's live records
carry with their record counts, most used first:
`{"blueprint": {"code", "version"?}, "prefix"?, "limit"?}` returns
`{"items": [{"tag", "count"}], "truncated"}`. `prefix` matches the start of a
tag case-insensitively, `limit` is 1 to 100 (default 50), and `truncated` says
more tags match. `attricat.sample` is never listed; records show it as the
sample badge. The query unnests every record's tag array, which the GIN index does
not serve, so clients call it when a tag picker opens, not with every search.
The Explorer's picker filters a complete (`truncated: false`) answer in the
browser as the person types, and sends a `prefix` only when the first answer
was truncated; a fresh, complete answer for a shorter prefix also covers the
longer ones, so typing costs at most one server request per narrowing.
The web app shows tags read-only on the record page (under the title and in
its **Tags and metadata** tab) and in an optional Explorer column, whose tag
chips add their tag to the filter when clicked, and the
Explorer's **Tag** filter stores the chosen tags as `systemTags` in the URL and
in saved searches.

### Extension annotation namespaces

An extension owns the tags named `<extension-id>:<tag>` and the object at
`system_metadata[<extension-id>]` once its namespace is claimed. A namespace is
claimed by the extension's first annotation write, or by an operator adopting
existing data through `POST /extensions/{extension_id}/annotation-namespace`.
Claims survive disable, upgrade, and removal; annotations are preserved unless
an operator removes them through the repair route.

Every other write path treats claimed namespaces as read-only: record create,
`PUT /v1/records/{id}`, duplicate, workflow tag and metadata actions, and the
legacy extension `create`/`upsert` fields. A request that changes a claimed
namespace returns `409 protected_annotation_namespace`; edits that send the
namespace back unchanged, and edits of unrelated tags or keys, still succeed.
Duplicated records do not copy claimed namespaces. Extension annotation writes
do not change the record's `updated_at`.

The patch shape used by extensions and the repair route is:

```json
{"add_tags": ["generated"], "remove_tags": [], "set_metadata": {"last": {"run": "…"}}, "remove_metadata": [], "expected_revision": 3}
```

Names are local (1–64 ASCII letters, digits, `.`, `_`, `-`); an added tag must
also fit the 128-byte system-tag limit once qualified as `<extension-id>:<tag>`.
A patch has 1–32
operations, and the same tag or key cannot appear in two operations. Setting a
key replaces its whole value, so JSON `null` is a valid value. The optional
`expected_revision` rejects stale writes with `409 annotation_revision_conflict`;
the namespace revision starts at 0 and increases with every changing patch.
Each change is audited and emits `record.annotations_changed.v1`. The repair
route may also remove legacy tags and keys that do not follow the local-name
rules, and replaces a namespace value that is not an object; the replaced value
is kept in the audit event.

## File uploads and downloads

Upload with `multipart/form-data`. Use `file` or `files` for every binary part
and an optional single `context_id` text part. The API streams parts to a
temporary file rather than buffering the whole request. It validates the
content signature, declared MIME type, extension, request limits, and the
pinned file-attribute policy before persisting metadata and queuing processing.
The declared type must match the detected one. Text has no signature and is
stored as `text/plain`, so it may also declare a delimited text type: `text/csv`,
`application/csv`, `application/vnd.ms-excel` (Windows, for `.csv` files) or
`text/tab-separated-values`. A successful response is `201` with the attribute, context, and safe file
metadata; originals and storage keys are never returned.

### Files on create

A file attribute only accepts uploads for an existing record, so a record
whose `record_schema` requires one is created with staged files.
`POST /blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads`
takes the same multipart body as a record upload and applies the attribute
policy of the family's latest published revision. It needs the permission to
create records (`records.write`) and returns `201` with `attribute_code`,
the resolved `context_id`, the `files`, and `expires_at`. Staged files belong
to the uploading user, blueprint family, attribute, and context, and are
reclaimed after one hour unless a record claims them.

`POST /v1/records` claims them with an optional `files` list:

```json
{
  "blueprint": { "code": "product" },
  "values": [],
  "files": [
    { "attribute_code": "photos", "context_id": null, "file_ids": ["…", "…"] }
  ]
}
```

Each entry writes one ordered value of an attribute and context (the default
context when `context_id` is omitted or null). The files are linked before the
record is validated, so they satisfy `required` in the record schema, and the
creation's audit event and `record.created` facts include them. Every file
must have been staged by the caller for the same blueprint family, attribute,
and context, within its window, not claimed before, and accepted by the
attribute of the revision being created; otherwise the request fails with
`422 invalid_file_references`. A single-file attribute takes one file
(`422 file_cardinality_exceeded`). A staged file can be claimed once, and
cannot be linked to an existing record in any other way.

### Processing and downloads

A newly accepted file has `status: "queued"`. Image files are processed into
WebP variants: `thumbnail`, a center-cropped square of at most 320 pixels, and
`display`, scaled to fit 1600 pixels; neither is upscaled (avatar files get a
single square `avatar` variant instead); non-image files become `ready` without
variants. `GET /files/{file_id}` returns `200` with safe metadata and its
current status while a file is queued, processing, ready, or failed. The
original and variant download endpoints return `409 file_processing` until the
file is `ready`, including after terminal processing failure. With
[malware scanning](configuration.md#malware-scanning) enabled, a new file
starts as `scanning` instead: until its scan finds it clean, downloads and
every attempt to attach or claim it fail with `409 file_scan_pending`, and once
the scan finds it infected (`status: "infected"`) with `422 file_infected`.
Both carry `details.file_id`, the file held back. A failed job
records a safe processing error and is retried with bounded exponential backoff;
an operator can requeue a terminal failed job as described in
[Configuration](configuration.md). Ready downloads are authorized, proxied
through the API, and support one `Range: bytes=start-end` request. They carry
the file's sha256 digest as the ETag and `Cache-Control: private, no-cache`:
the browser may keep a copy but must revalidate each use, so revoked access or
a purged file takes effect at once. A matching `If-None-Match` returns
`304 Not Modified` after authorization, without reading object storage.

## Request performance

Every API response includes a standard `Server-Timing` header. Chrome DevTools
shows these values in **Network → Timing** for each request.

- `app;dur=<milliseconds>` is the total time spent handling the API request.
- Data-health responses also include `cache;desc=HIT`, `MISS`, or `BYPASS`.
  `BYPASS` means `DATA_HEALTH_CACHE_TTL_SECONDS` is zero and caching is
  disabled.

The header intentionally contains aggregate timings only; it never exposes SQL,
request bodies, identifiers, or other request data. The Vite development proxy
makes API calls same-origin. Deployments that call the API from another origin
must configure `Timing-Allow-Origin` separately if browser Resource Timing API
access is required.

## Metrics and traces

`GET /metrics` serves Prometheus text exposition. All labels are bounded: HTTP
metrics use method, matched route template, and status; no file ID, object key,
filename, or request URL is ever a label. Workspace is a label only on
`attricat_event_delivery_queue_depth` (`workspace_id`, see
[Eventing](eventing.md#operator-runbook)). File operation metrics are:

- `attricat_file_uploads_total` (`outcome`),
  `attricat_file_downloads_total` (`outcome`), and
  `attricat_object_store_operations_total` (`operation`, `outcome`);
- `attricat_file_worker_jobs_claimed_total`,
  `attricat_file_worker_jobs_completed_total`, and
  `attricat_file_worker_jobs_failed_total` (`terminal`), plus the queued-job
gauge `attricat_file_worker_jobs_queued`;
- `attricat_file_reconciliation_total` (`outcome`),
  `attricat_file_reconciliation_files_marked_total`, and
  `attricat_file_purge_jobs_queued_total`;
- periodic retention sweep, labelled by bounded table `family`:
  `attricat_retention_cleanup_total` (`outcome` of `success`, `failed`, or
  `budget_exhausted`), `attricat_retention_rows_purged_total`, and
  `attricat_retention_cleanup_duration_seconds`. See
  [Data retention](configuration.md#data-retention);
- abandoned-upload cleanup: `attricat_upload_cleanup_total` (`outcome` of
  `success` or `failed`). Failed deletions retain their durable intent for retry.

Data-health cache decisions are exposed as `attricat_data_health_cache_total`
with a bounded `status` label. The [query cache](caching.md) reports:

- `attricat_query_cache_requests_total` (`namespace`, `outcome`): one per
  lookup. `namespace` is the first key segment (such as `context_tree`,
  `enabled_rules` or `blueprint_revision`); `outcome` is `hit`, `remote_hit`
  (served from Redis), `miss` (loaded from the database), `stale` (a stale TTL
  value served while another caller reloads) or `stale_reload`;
- `attricat_query_cache_invalidations_total`: process-local tag evictions;
- `attricat_query_cache_redis_connected`: `1` while this process's Redis
  connection is up, `0` while it is disconnected and reconnecting;
- `attricat_query_cache_redis_circuit_opened_total`: times the circuit breaker
  opened after repeated timeouts or connection failures (once per opening,
  not per skipped command). A disconnect shows in the gauge, not here.

`attricat_json_schema_validator_cache_total` (`outcome` of `hit` or `miss`)
counts compiled JSON Schema validator lookups; a miss compiles the schema.

Database round trips are counted per named scope (an HTTP route, a task kind
or a worker loop, such as `worker:event_dispatcher:<handler>`) by
`crates/repository/src/round_trips.rs`. Every completed SQLx statement,
including `BEGIN` and `COMMIT`, counts once:

- `attricat_db_round_trips_total` (`scope`): statements issued directly in a
  scope; statements outside any scope use `scope="unscoped"`;
- `attricat_db_round_trips_per_operation` (`scope`): a histogram of statements
  per completed operation, nested scopes included.

`RUST_LOG=attricat_repository::round_trips=debug` logs each operation's count.
See [Database round trips](../perf/round-trips.md) for the measured baseline.

Scrape this endpoint from the private monitoring network rather than exposing
it publicly.

The API emits structured `tracing` events for startup, database migrations, each
HTTP request, file uploads, downloads, and worker jobs. Request spans include
the method, matched route template, response status, duration, and a validated
`x-request-id` UUID (also returned in the response and used for mutation audits).
File spans include only internal IDs and bounded operation values, never object
keys or filenames. 5xx responses are emitted at error level; repository, storage,
and mail failures also log their server-side cause without exposing it to clients.
Set `RUST_LOG` (for
example, `RUST_LOG=api=debug`) to control output verbosity.

## Agents

Agent routes require `agents.run`, and return `403 agents_disabled` while the
[operator](#workspace-controls) has agents off for the workspace.
`POST /agent/conversations` creates a
conversation. `GET /agent/conversations/search` pages them newest first
(`q`, `cursor`): conversations not about a record unless `scope=all`, or with
`record_id` (optionally `context_id`, and `records.read` on the record) the
conversations about one record. `GET`/`PATCH`/`DELETE /agent/conversations/{id}` reads,
renames, or archives a thread; it exposes ordered messages at
`/agent/conversations/{id}/messages` and run history at
`/agent/conversations/{id}/runs`; `GET /agent/runs/{run_id}` reads one run
and its status. The single-conversation `GET` also returns
`read_only`, which is `true` when `ATTRICAT_DEMO_MODE` limits the agent to read
tools. Posting a message creates a durable queued run and returns `202`. The API worker executes the run independently of the
HTTP request.

`GET /agent/runs/{run_id}/events` is an SSE stream of durable status, message,
tool, approval, error, terminal, and schedule events. Each SSE `id` is the
persisted event UUID. Reconnect with `Last-Event-ID` to replay only later
ordered events. Credentials, `agents.run`, and the conversation's record-read
access are rechecked before each event batch, including idle polls. Losing
access ends an already-open stream with an error event. That stream-failure
event has no SSE `id`, unlike a failed run's stored `error` event. A stream
that has nothing left to send for a finished run (its events were purged, or
`Last-Event-ID` named its terminal event) closes without a `terminal` event;
read the run to tell this apart from an early close.

`GET /agent/approvals` lists pending tool calls from live runs
(optionally by `conversation_id`). Approve/reject routes durably record each
decision; one resume is queued after all calls in the current response have
been decided. Decisions received during provider delivery are retained and
queued when delivery finishes. Terminal runs cannot accept new decisions.
A repeated or contradictory decision returns the normal
`approval_already_decided` conflict and never executes the write again. Each
pending call's `change_summary` names the records, contexts and blueprints it
targets by display label or code, alongside their IDs, when the initiating user
may read them.

Conversation titles are limited to 512 bytes and messages to 1–32,768 bytes.
Upload standalone conversation files with multipart `POST`
`/agent/conversations/{id}/uploads`, then include up to 16 returned,
workspace-scoped, unique `attachment_ids` when posting the message. Every
provider request includes each attachment's display filename, MIME type, and
file ID; it excludes object-store keys, download URLs, checksums, and byte
sizes. Only `image/*` attachments whose stored size and retrieved bytes are at
most 5 MiB (5,242,880 bytes) also send their original bytes as a base64 `data:`
image URL. Non-images, oversized images, and unreadable images send no file
content. The same stored conversation history is sent on later runs and
provider tool-call rounds, so this applies each time the message is included.
A message in a conversation about a record may also include `draft_values`,
the unsaved values of that record's form by field code (at most 256 fields and
32,768 bytes). Its run is then offered `propose_record_form_values`, which runs
without approval and saves nothing: it checks the proposed values against the
record's editable scalar fields in the conversation's context and appends them
as a draft proposal message that the user applies to the form and saves. The
record page's agent panel sends them while the user can edit the record;
`POST /agent/smart-fill` still makes one-shot proposals, such as for the CLI.
`PUT /agent/conversations/{id}/auto-approval` with `{"enabled": true}`
switches a record conversation's auto-approval on for the caller, who needs
`records.write` on the record; any reader may switch it off with `false`. While
it is on, runs that person starts apply their changes to the conversation's
record without asking: `set_record_values`, `remove_record_values`,
`restore_record_value`, `replace_record_relationships`,
`remove_record_relationships`, `update_record_annotations`, `link_file` and
`add_record_comment` naming that record. Every other mutation, and every run
someone else starts, still asks. Auto-approved changes are executed like
approved ones, after re-checking the person's permissions, and audited as
approved by them with `auto_approved: true` in the event metadata; switching it
on or off is audited too. The conversation reports `auto_approve_user_id` and
`auto_approve_enabled_at`.
See [Agent provider attachment forwarding](configuration.md#attachment-forwarding)
for tool-requested file behavior and provider-retention implications. Record
file uploads remain available through their file-attribute endpoint. A message
or run request returns `503 service_unavailable` when the API has no configured
provider/worker. Runs retain provider/model snapshots and safe error codes, but
never provider credentials or raw provider response bodies. Read tools run
automatically; every mutation is emitted as an approval proposal before it
reaches a repository write. `list_blueprints` returns blueprint summaries
without definitions; `get_blueprint` reads one blueprint's definition and
attributes by code, and `blueprint_authoring_guide` serves the authoring
documentation one topic per call so every result stays within the tool result
bound. `get_incoming_relationships` lists the relationship fields that link to
a record with a count per field, then pages through the linking records;
`get_record_hierarchy` reads a self-referencing hierarchy; `get_record_labels`
names up to 100 records, omitting those the initiating user cannot read;
`find_records` finds records by name across every published record blueprint,
ranking exact display-label matches first and omitting records the initiating
user cannot read; `count_records` counts the records matching the same query
and filters as `search_records`, capped at 500 with `total_count_capped`, or
exactly per target of one relationship field (labelled, largest first,
unreadable targets omitted); and
`list_reusable_attributes` lists reusable attribute definitions and groups. `search_records` reports `total_count`, capped at 500,
on its first page. Each run's system prompt also carries a catalog map: every
published record blueprint the user can read with the blueprints its
relationship fields link to, bounded to 8 KiB.
Built-in tools include exact blueprint-revision
inspection and read-only record migration assessment, plus approved replacement
or removal of relationship targets. Replacement sets the complete target list
for each specified attribute/context (an empty list clears it); removal unlinks
only named targets. `read_file` reads a text file, or the extracted text of a
PDF, Word or Excel file, in windows chosen by `offset`, `limit` and `section`
(a page, page range or sheet); a document whose stored extraction failed
returns the tool error `document_text_unavailable` (see
[Document text](configuration.md#document-text)). `apply_record_batch` proposes several record operations
as one approval and applies them through [record batches](#record-batches);
each operation is authorized for the initiating user when the approved call
runs. `bulk_set_record_values` proposes the same scalar value edit for many
records, chosen by `items` or by a `search_records`-style `filter` plus
`values`. At proposal time the selection resolves to an explicit record list,
each pinned to its `updated_at` with its current values; that list is stored as
the call's arguments, summarized and approved once. Selections over the
workspace's `bulk_edit_max_records` (`bulk_edit_too_large`), status attributes
(`bulk_edit_status_attribute`) and empty selections (`bulk_edit_empty`) return
to the agent as tool errors instead of an approval. The approved edit is not
atomic: records change one at a time through `set_record_values`, each
authorized with record-scoped `records.write` and audited against the tool
call, with `bulk_progress` run events. It stops at the first failure, which the
workspace's system user records as a comment on the failed record (comments
report `author_kind` `person` or `system`), and returns `applied`, `failed`
(`record_id`, `code`, `message`, and `details` when the error has them) and
`not_run`. With the workspace's
`bulk_edits` setting at `per_record` the tool is not offered.
`get_record_publication_readiness` reports, per channel, whether a
record passes the channel's required checks. The agent must inspect current values first. These tools
use the initiating user's `blueprints.read` or record-scoped permissions:
`records.write` for migration assessment and relationship changes, and
`records.read` for existing record inspection. Bounded `get_record_changes`
and `get_value_history` tools support inspection before approval-gated
`remove_record_values` and `restore_record_value`. Read-only operational tools
also provide a data-health summary, paged rule findings (excluding raw evidence),
and paged workflow-run statuses (excluding event payloads and error bodies).
Exact rule/workflow definition reads, paged rule-run summaries, and targeted
workflow-run summaries provide follow-up context without compiled plans,
internal cursors, trigger payloads, or error bodies. They require
`data_health.read`, `rules.read`, and `workflows.read` respectively.
`data_health_details` reads one data-health breakdown, optionally for one
blueprint. `validate_rule_definition` and `validate_workflow_definition` compile
a draft without saving it (`rules.read`, `workflows.read`). The only rule or
workflow management action exposed to the agent is the approved
`acknowledge_rule_finding` (`rules.manage`); it cannot create, enable, run or
replay rules or workflows. `preview_blueprint_migration_impact` reports what a
safe batch migration to a published revision would change, without starting
one; the approved `start_blueprint_migration` (`blueprints.publish`) starts it,
as `POST /blueprints/{blueprint_id}/versions/{version}/safe-migration-batches`
does, archiving removed values only when the proposal says so. `get_app_link`
returns the path of an app page, such as a blueprint's Migrations tab, for the
agent to link; the transcript makes links only of known app paths. The agent can propose an approved `duplicate_record` (`records.write`)
and, like any record reader, an approved `add_record_comment` written as the
initiating user; `list_record_comments` returns bounded pages with each body cut
to 1,000 characters. `list_notifications` reads the initiating user's
[inbox](#notifications) with bodies cut to 500 characters and
`get_notification` one notification in full; the approved
`mark_notifications_read`, `mark_all_notifications_read` and
`delete_notifications` change only that inbox and need an active membership
rather than a permission. The agent may inspect a
context by ID, then propose an approved parent/data replacement or deletion;
it can also propose approved record system-tag/metadata updates. Omitted
annotation fields remain unchanged, and context deletion is rejected when the
context is in use. All writes use the same audited mutation services as the API. Read-only
extension-operation and blueprint connector-job tools require
`extensions.manage`; run lists are paged and omit inputs, checkpoints, progress
objects, and internal storage references. No administrative operation start,
replay, cancel, or schedule mutation is exposed to agents.

The agent can run the actions of extensions granted `agent.actions`, as the
initiating user (see
[Actions the agent runs](extensions.md#actions-the-agent-runs)).
`list_extension_actions` lists the actions the record page and Explorer menus
would offer for 1-50 readable records of one blueprint revision, with
`runnable` and, when it is false, `not_runnable_because`. The approved
`run_extension_action` runs a command action (workspace-wide `records.write`,
like `POST /extensions/{extension_id}/{contribution_id}/command`) or starts an
operation action's interactive run (`records.read`, like
`POST /extensions/{extension_id}/{contribution_id}/operations`). At proposal
time the call resolves to the action's title, extension, records, blueprint
revision and installed release, which are stored as its arguments and
approved; a proposal that cannot run returns to the agent as
`extension_action_unavailable` or `extension_action_not_runnable` instead of
an approval. An approved action whose extension release or records' revision
has since changed fails with `extension_action_changed`. A command's refusal
returns `extension_command_rejected` with the same `details` as the API error,
and any other command failure `extension_command_failed`.
`get_extension_action_run` reads an interactive run the initiating user
started, while they can still read every record it selected.

## Workflow run operations

`GET /workflow-runs` lists workspace-scoped run diagnostics and requires `workflows.read`. `GET /workflow-runs/{run_id}/targets` (also `workflows.read`) lists the per-record outcomes of a run's `referencing_records_update` actions: `action_index`, `record_id`, `status` (`completed`, `failed`, or `skipped`), `attempts`, the latest bounded `last_error`, and timestamps; an unknown run returns `404`. `POST /workflow-runs/{run_id}/replay` requeues only a terminal dead-letter run and requires `workflows.manage`. Neither endpoint exposes internal domain-event payloads.

## Background processing status

`GET /data-health/background-processing` requires `data_health.read` and returns
uncached, payload-free aggregates for the authenticated workspace's API task queue:

```json
[{"kind":"rule_run.v1","queued":2,"running":1,"failed":0,"expired_leases":0,"oldest_due_seconds":12.5}]
```

Only kinds with queued, leased, or dead-letter tasks appear; an empty queue returns
`[]`. `queued` includes future scheduled retries. `running` counts leased tasks;
`expired_leases` is the subset whose lease has expired, which can indicate interrupted
work awaiting recovery. `failed` counts terminal dead-letter tasks. Completed and
cancelled tasks are excluded. `oldest_due_seconds` measures time since the oldest
currently due queued task's `available_at`, or is `null` if none is due. No task
payloads, identifiers, or raw errors are returned. These counts do not establish
worker availability. The separate file-processing queue is not included.

The Manage **Background processing** page displays these metrics and refreshes
every 30 seconds, with a manual refresh option.

---
title: API reference
description: How to authenticate against the Attricat HTTP API, its conventions, and its routes grouped by area.
---

Attricat's web app is built on the same HTTP API you can call from scripts and integrations. The [CLI](/reference/cli/) wraps nearly all of it.

## Base URL

API routes are served below `/api`, for example `GET https://attricat.example.com/api/blueprints`; the paths on this page are relative to it. Every other path belongs to the web app. The health probes (`/health`, `/health/live`, `/health/ready`) and `/metrics` also answer at the root for load balancers, container checks, and metric scrapers.

## Authentication

**Personal API token**: send `Authorization: Bearer cat_pat_…`. The token decides the workspace. Tokens are the recommended way to integrate.

**Browser session**: `POST /auth/login` sets an HttpOnly `attricat_session` cookie and a readable `attricat_csrf` cookie. When the sign-in needs another step, such as a two-step code or a choice of workspace, it answers `{"sign_in_step", "ticket", "expires_at"}` instead, and `POST /auth/login/two-step` or `POST /auth/login/workspace` with that ticket sets the cookies. Every unsafe request (anything but `GET`, `HEAD`, `OPTIONS`) made with the cookie must also send `X-Attricat-Csrf` with the CSRF cookie's value.

Clients never send a workspace ID; it always comes from the token or session.

Public routes that need no credentials: `/health`, `/health/live`, `/health/ready`, `POST /auth/discover`, `GET /auth/sample-logins`, `GET /client-config`, `POST /auth/login`, `POST /auth/login/two-step`, `POST /auth/login/workspace`, `POST /auth/password-reset`, `POST /auth/password-reset/inspect`, `POST /auth/password-reset/confirm`, `POST /onboarding/complete`, `POST /auth/oidc/start`, `POST /auth/oidc/invitation`, `GET /auth/oidc/callback/{workspace_id}`, `GET /public/extension-oauth/callback`, where the single-use OAuth state is the credential, `GET /public/extension-files/{token}`, where the token in the link is the credential, and `GET`/`POST /public/extension-webhooks/{token}`, where the token in the URL is the credential and the extension checks the sender.

## Conventions

- Requests and responses are JSON unless a route says otherwise. Successful empty responses are `204`.
- Every list is an object with `items`. A list that comes in pages also has `next_cursor`: send it back as the `cursor` query parameter for the next page, until it is `null`. Where you choose the page size, the parameter is `limit`. Treat a cursor as opaque, and use it only with the list and filters it came from.
- A request that creates a resource answers `201` with it, and one that starts background work answers `202` with the run to follow.
- Errors return the HTTP status and a body like `{"error": {"code": "record_schema_mismatch", "message": "…"}}`. Match on `code`, not on the message. Some errors add an `error.details` object with data you can act on, such as the record that already holds a unique key or the checks that failed; see below.
- `401` means no valid credential; `403` means the credential lacks the permission or scope.
- `422` means the request was understood but is invalid, such as a blueprint that does not compile or a value that fails its schema.
- `409` means a conflict with current state, such as a relationship cardinality limit.
- Each response carries an `x-request-id`. You can send your own UUID in that header; it appears in the audit log.
- Every response has a `Server-Timing` header with the total server time.

## Common error codes

| Code | Status | Meaning |
| --- | --- | --- |
| `unauthenticated` | 401 | The request has no valid credential. |
| `forbidden` | 403 | The credential lacks the permission or scope. |
| `extension_not_allowed` | 403 | The workspace's [extension allowlist](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/) leaves the extension out. `details.extension_id` names it. |
| `agents_disabled` | 403 | The deployment operator turned agents off for the workspace. |
| `csrf_failed` | 403 | A cookie-authenticated unsafe request has a missing or wrong `X-Attricat-Csrf` header. |
| `workspace_suspended` | 403 | The operator suspended the workspace. Nobody can use it until it is resumed; signing out still works. |
| `workspace_export_not_ready` | 409 | The workspace export is not finished, failed, or its download period ended. `details.status` is its status. |
| `not_found` | 404 | The resource does not exist or is not visible to you. |
| `payload_too_large` | 413 | The request body is over its limit. |
| `rate_limited` | 429 | Too many sign-in attempts, or too many requests to one webhook endpoint. Try again later. |
| `request_timeout` | 503 | The request exceeded `HTTP_REQUEST_TIMEOUT_SECONDS`. A write may still have happened, so check before retrying it. |
| `invalid_input` | 422 | The request body has an invalid value, such as a repeated or unknown code. The message says which. A search `query` that cannot be parsed returns this code with `400`. |
| `invalid_code` | 422 | A code contains characters other than ASCII letters, digits, hyphens, and underscores. |
| `code_taken` | 409 | The code or name is already in use. `details.resource` is `blueprint`, `context`, `workflow`, `rule`, `team`, `reusable_attribute`, `reusable_attribute_group`, `connection`, or `webhook_endpoint`. |
| `default_context_protected` | 422 | The default context cannot be changed or deleted. |
| `default_context_only` | 422 | The attribute can only be written in the default context. |
| `context_cycle` | 422 | A context cannot become its own descendant. |
| `context_move_too_large` | 422 | The workspace has more records than a context move can check at once. `details.max` is the limit. |
| `context_in_use` | 422 | A context with descendants, values, or extension runs cannot be deleted. |
| `invalid_blueprint_definition` | 422 | The blueprint YAML does not compile. The message says why. |
| `attribute_value_schema_mismatch` | 422 | A value fails its attribute's `value_schema`. |
| `record_schema_mismatch` | 422 | The record fails its `record_schema` in some context. |
| `relationship_cardinality_conflict` | 409 | A relationship write exceeds `cardinality` or `target_cardinality`, or gives a record in a `tree` a second parent. |
| `relationship_target_type_mismatch` | 422 | The linked record's blueprint is not allowed by `target_blueprint` or `target_blueprints`. |
| `relationship_cycle` | 409 | The link would close a cycle in an `acyclic` or `tree` relationship. `details.path` lists the record IDs around the cycle. |
| `unique_key_conflict` | 409 | Another record already has these values for a unique key. `details` has `key`, `context`, `values`, and `conflicting_record_id`. |
| `unique_key_duplicates` | 409 | Publishing a new unique key, or moving a context to another parent, failed because existing records would share values. `details.duplicates` lists them. |
| `relationship_hierarchy_violations` | 409 | Publishing `acyclic` or `tree` failed because existing links contain cycles or extra parents. `details` lists them. |
| `generated_attribute_readonly` | 422 | The request tries to write a [generated attribute](/reference/blueprint/#generated-values), which only the server assigns. `details.attribute` names it. |
| `generated_reset_changed` | 409 | A blueprint revision changes the `reset` of an attribute that an earlier revision generated, which would repeat numbers. `details` has `attribute`, `previous`, and `requested`. |
| `generated_sequence_not_raised` | 409 | A counter advance asked for a `next_value` lower than the current one. Counters can only be raised. `details` has `current` and `requested`. |
| `balance_attribute_readonly` | 422 | The request tries to write a [balance](/reference/blueprint/#balance-attributes), which only movements change. `details.attribute` names it. |
| `balance_below_minimum` | 409 | The movement would take the balance below its `min`. `details` has `attribute`, `record_id`, `available`, `requested`, and `minimum`, as decimal strings, plus `reserved` when the balance has reservations; `available` is then the free amount. |
| `balance_record_not_empty` | 409 | The record still holds a balance and cannot be deleted. `details` has `attribute` and `balance`. |
| `movement_attribute_readonly` | 422 | The request tries to write the target or result that the server sets on a [movement](/reference/blueprint/#how-a-movement-applies) record. `details.attribute` names it. |
| `movement_target_mismatch` | 422 | A key value of the record differs from the target the user [picked](/reference/blueprint/#picking-the-target). `details` has the record's `attribute`, the target's `key_attribute`, and the target's `record_id`. |
| `movement_quantity_invalid` | 422 | A movement's quantity is missing or not greater than zero, and the movement is not [signed](/reference/blueprint/#signed-quantities). `details.attribute` names it. |
| `movement_factor_invalid` | 409 | The linked record's conversion factor is missing or not greater than zero. `details.attribute` names it. |
| `movement_target_missing` | 409 | No record has the movement's key values, and the movement does not create one. `details` has `blueprint` and `key`. |
| `movement_immutable` | 409 | A value the record's movement read or set cannot change. Reverse the record instead. `details.attribute` names it. |
| `movement_target_key_immutable` | 409 | The attribute is part of the unique key movements find this record by, such as a stock item's product, and cannot change. `details.attribute` names it. |
| `referenced_value_locked` | 409 | The attribute declares [`lock_when_referenced`](/reference/blueprint/#common-keys) and another record links to this one, so its value cannot change. `details.attribute` names it. |
| `owned_records_readonly` | 422 | The request tries to write an [`owned_records`](/reference/blueprint/#owned-records) attribute, which lists the records that are part of this one and holds no value. `details.attribute` names it. Change those records instead. |
| `owned_record_moved` | 409 | The record is part of another record and its back link cannot change to a different one. `details.attribute` names the back link. |
| `owned_records_exceeded` | 422 | The record has more owned records than `include=owned_records` returns. `details.max_records` is the limit. |
| `duplicate_disabled` | 422 | The record's blueprint revision declares no [`duplicate`](/reference/blueprint/#duplicates), so its records cannot be duplicated. `details.blueprint_code` names it. |
| `duplicate_needs_unique_values` | 422 | A copy of the record, or of a record that is part of it, would lack a unique value its record schema requires. `details` has `blueprint_code` and `attributes`. Give the record's values in the duplicate's `values`; for a record that is part of it, create a new record instead. |
| `duplicate_value_not_accepted` | 422 | A duplicate's `values` name an attribute whose value the copy keeps. Only unique key attributes the copy leaves out can be given. `details.attribute_code` names it. |
| `duplicate_owned_records_forbidden` | 403 | You can't read some of the records the duplicate would copy as part of the record. `details.blueprint_codes` names their blueprints. Nothing is copied. |
| `duplicate_owned_movements_applied` | 409 | A copy of a record that is part of the record would post a movement, or would arrive unposted under an order copy that stays posted. `details.blueprint_codes` names their blueprints. Nothing is copied. Reset the status with `duplicate.values`. |
| `duplicate_owned_records_exceeded` | 422 | The record owns more records than one duplicate copies. `details` has `max_records` and `max_depth`. |
| `movement_record_undeletable` | 409 | Movement records cannot be deleted. Reverse the record instead. |
| `movement_already_reversed` | 409 | The record is already reversed. `details` has `record_id` and `reversed_by`. |
| `movement_reversal_of_reversal` | 409 | The record reverses another record and cannot be reversed itself. `details.record_id` names it. |
| `movement_not_applied` | 409 | None of the record's movements has applied yet, so there is nothing to reverse. `details.record_id` names it. |
| `movement_lines_locked` | 409 | The order's line movements have applied, so its lines cannot be added, moved or deleted. `details.order_id` names the order. |
| `movement_lines_exceeded` | 422 | A status change would apply the movements of more lines than `details.limit` allows. |
| `movement_reversal_mismatch` | 422 | A value submitted on a reversal differs from the record it reverses. `details.attribute` names it. |
| `stale_record` | 409 | `expected_updated_at` no longer matches the record. Reload it and try again. |
| `stale_rule` | 409 | `expected_version` no longer matches the rule. `details.version` is its current revision. |
| `status_precondition_required` | 428 | A write to a status attribute did not send `expected_updated_at`. Read the record and send its `updated_at`. |
| `status_transition_forbidden` | 403 | The status transition requires a permission or role the caller does not have. |
| `status_separation_of_duties` | 403 | The status transition must be made by someone other than the person who made an earlier transition. Holders of `records.unlock` are exempt. |
| `record_locked` | 409 | The record's status locks the content being changed, or the record cannot be deleted while it is locked. |
| `status_not_locked` | 409 | An unlock named a status that does not lock the record. |
| `record_id_taken` | 409 | A batch `create` chose an `record_id` that already exists. |
| `invalid_search_cursor` | 400 | `page.cursor` is malformed or belongs to another sort or result scope. Search again from the first page. |
| `invalid_search_sort` | 422 | The search can't be sorted that way, for example by a column or publication channel that no longer exists. Drop the sort and search again. |
| `relationship_path_sort_requires_single_result_version` | 422 | Sorting by a related value across several blueprint revisions. |
| `relationship_path_type_conflict` | 422 | A relationship path passes through a relationship to several blueprints that declare its next field with different value types, or a relationship with different targets. `details.conflicts` names the blueprints of each kind. |
| `file_processing` | 409 | The file is not ready to download yet. |
| `file_scan_pending` | 409 | The file is still being checked for malware; it cannot be downloaded or attached yet. `details.file_id` names it. |
| `file_infected` | 422 | The malware scan rejected the file; it is never served. `details.file_id` names it. |
| `approval_already_decided` | 409 | An agent tool call was already approved or rejected. |
| `service_unavailable` | 503 | The server is at request capacity, a write conflicted with another and can be retried, or a service the route needs is not set up, such as an AI provider for agent routes. |
| `record_check_failed` | 422 | An `x-attricat-checks` check fails in some context. |
| `transition_conditions_unmet` | 422 | A status transition's conditions are not met. |
| `rule_violation` | 422 | The write leaves the record violating an enforcing rule. |
| `publication_checks_failed` | 422 | A channel's required checks fail. `details.context` is the channel code. |
| `bulk_publish_too_large` | 422 | The blueprint revision has more records than one request can publish. `details.max` is the limit. |
| `invalid_rule_definition` | 422 | The rule YAML is invalid or does not fit the latest published revision of its blueprint. |
| `blueprint_not_published` | 422 | The blueprint has no published revision yet, for example when creating a rule for it. |
| `blueprint_archived` | 409 | The blueprint is archived: it takes no new records, and a new revision cannot relate to it or own its records. `details.blueprint` is its code. Restore it first. |
| `blueprint_in_use` | 409 | The blueprint cannot be archived while published blueprints relate to it or own its records. `details.blueprints` lists their codes. |
| `rule_revision_unchanged` | 409 | The saved definition is identical to the rule's current revision, so nothing was saved. `details.version` is that revision. An earlier revision's definition can be saved again. |
| `rule_not_enabled` | 422 | A normal manual run needs an enabled rule. Enable the rule first, or start a dry run. |
| `workflow_not_enabled` | 422 | A manual workflow run needs an enabled revision. Enable the workflow first. |
| `rule_dry_run_required` | 409 | Enabling an enforcing rule, or saving an enforcing change to an enabled one, needs a completed full dry run of that definition first. If the latest dry run stopped at its record limit, `details` is `{"truncated": true, "existing_violations": …}`. |
| `rule_has_existing_violations` | 409 | The dry run found violations. `details.existing_violations` is the count. |

### Error details

`record_check_failed`, `transition_conditions_unmet`, `rule_violation`, and `publication_checks_failed` list up to 50 violations in `error.details.violations`:

```json
{"error": {"code": "transition_conditions_unmet", "message": "…", "details": {"violations": [
  {"source": "transition_condition", "code": "approver-set", "message": "Set an approver before release",
   "contexts": ["default"], "attributes": ["approved_by"],
   "transition": {"attribute_code": "status", "from": "review", "to": "released"},
   "evidence": {"attribute_code": "approved_by"}}
]}}}
```

| Field | Description |
| --- | --- |
| `source` | `record_check`, `transition_condition`, `rule`, or, for publication only, `record_schema`. |
| `code` | The check, condition, or rule code. |
| `message` | The check's or condition's custom message, the rule's name, or a generated one. |
| `contexts` | Codes of the contexts where it failed. |
| `attributes` | Attributes of this record involved, such as both sides of a comparison or the relationship of a `linked` check. Use them to highlight fields. |
| `severity` | For rules: the rule's severity. |
| `transition` | For conditions and guarded transitions: `attribute_code`, `from`, and `to`. |
| `evidence` | Details such as the compared values or the IDs of failing linked records. Publication bulk failures add `record_id`. |

`publication_checks_failed` also has `details.context`, the channel code. For what each error means and how to fix it, see [Validation](/builders/validation/#errors-and-how-to-fix-them).

## Routes

The [operation reference](/reference/api-operations/) lists every route with what it does, its parameters, request body, responses and required permissions. It is generated from the API itself.

| Area | Covers |
| --- | --- |
| [Blueprints](/reference/api-operations/operations/tags/blueprints/) | Blueprints, revisions, counters, record migrations and reusable attributes. |
| [Records](/reference/api-operations/operations/tags/records/) | Records with their values, relationships, history, statuses and comments, and batch changes. |
| [Search and CSV](/reference/api-operations/operations/tags/search-and-csv/) | Record search, facets, saved searches, and CSV import and export. |
| [Files](/reference/api-operations/operations/tags/files/) | Uploads, downloads and retention holds. |
| [Contexts and publication](/reference/api-operations/operations/tags/contexts-and-publication/) | Contexts, publication channels and publishing records. |
| [Rules](/reference/api-operations/operations/tags/rules/) | Rules, their runs and findings. |
| [Workflows](/reference/api-operations/operations/tags/workflows/) | Workflows, their revisions and runs. |
| [Agents](/reference/api-operations/operations/tags/agents/) | Agent conversations, runs and approvals. |
| [Notifications](/reference/api-operations/operations/tags/notifications/) | Your inbox. |
| [Translations](/reference/api-operations/operations/tags/translations/) | The lexicon that translates labels. |
| [Extensions](/reference/api-operations/operations/tags/extensions/) | Registries, installed extensions, grants, configuration, secrets and webhooks. |
| [Extension runs and exports](/reference/api-operations/operations/tags/extension-runs-and-exports/) | Operations, runs, schedules, connections and export status. |
| [Solution packs](/reference/api-operations/operations/tags/solution-packs/) | Inspecting, planning, applying, checking and undoing packs. |
| [Sign-in and account](/reference/api-operations/operations/tags/sign-in-and-account/) | Sessions, two-step login, single sign-on, personal API tokens and your preferences. |
| [Workspace and access](/reference/api-operations/operations/tags/workspace-and-access/) | Members, roles, teams, invitations, settings, the identity provider, usage and exports. |
| [Health and operations](/reference/api-operations/operations/tags/health-and-operations/) | Data health, the running version and failed event deliveries. |
| [Web app and development](/reference/api-operations/operations/tags/web-app-and-development/) | What the web app loads to draw itself, and extension development tools. Not covered by the [compatibility promise](/reference/compatibility/). |
| [Operator](/reference/api-operations/operations/tags/operator/) | Running the deployment: workspaces, their controls, limits, installs and exports. |

Required permissions for each area are in the [permissions reference](/reference/permissions/).

## System tags

A record carries up to 100 system tags of at most 128 bytes each, not counting
Core tags. Their form says who owns them:

| Form | Owner | Example |
|---|---|---|
| Any tag without the `attricat.` prefix | You, through `system_tags` on record writes, and workflow actions | `needs-review` |
| `<extension-id>:<tag>` | An extension, through its annotations | `acme.shop:pending` |
| `attricat.<name>`, without `:` | Attricat Core | `attricat.needs_attention` |

Core tags are reserved. A write that adds or removes one fails with
`invalid_system_tags`, and a write that replaces the whole `system_tags` list
keeps the record's Core tags even when the list leaves them out. The one
exception is the sample marker, which a write may drop. You can still filter and
sort by Core tags:

- `attricat.sample` marks sample data that a solution pack installed.
- `attricat.needs_attention` marks a record with at least one open rule finding.
  It changes when the record's checks run and when someone acknowledges its last
  open finding.

## Operator API

These routes run the deployment rather than one workspace, and exist only when the `operator_api_token` secret is set. They accept only `Authorization: Bearer <operator token>`: personal tokens and browser sessions are refused, and the operator token works nowhere else. Block `/api/operator` at your proxy so that only trusted networks reach it.

The [Operator](/reference/api-operations/operations/tags/operator/) area of the operation reference lists the routes.

### Solution pack installs

The operator can set a new workspace up with a [solution pack](/builders/solution-packs/), for example one a customer picked at signup. It installs only the packs the deployment offers: reviewed archives in the directory `SOLUTION_PACK_CATALOG_DIR` names, listed in a `catalog.json` there:

```json
{
  "format_version": 1,
  "solution_packs": [
    { "archive": "example-1.2.0.tar.zst", "prefix": "example", "names": { "en": "Example", "pl": "Przykład" } }
  ]
}
```

`prefix` is the plan prefix of the codes the pack creates. The catalog is checked at startup, and an invalid one stops it. `GET /operator/solution-packs/catalog` lists each pack's `id`, `version`, `names`, whether it has `sample_data`, `archive_sha256`, and its `prerequisites`: the packs (`id` and a semver `version` range) that must already be applied in the workspace. A workspace takes one install, so a pack with prerequisites cannot be installed this way; its install is refused with a `prerequisite_missing` conflict. Do not offer such packs at signup.

[`POST /operator/workspaces/{workspace_id}/solution-pack-installs`](/reference/api-operations/operations/post_operator_workspaces_workspace_id_solution_pack_installs/) describes the install.

### Demo workspaces

A public demo can be one workspace of a shared installation. Visitors sign in with sample accounts whose password the sign-in page shows, so the demo refuses what would let one visitor lock out the others, send email or run code on the server.

In a demo workspace these requests return `403 disabled_in_demo`: installing, uploading or upgrading extensions, adding extension registries, installing, applying or undoing solution packs, changing members, role grants, ownership and invitations, creating users, single sign-on settings and linking, the two-step login requirement, and changing a password or two-step login. Its sign-in page offers no single sign-on, the web app hides Solutions, and its agent can only read.

Passwords and two-step login belong to an account, not a workspace. They are refused for a *demo account* everywhere: a sample account, or an account whose only workspaces are demos. A password reset for a demo account answers like any other but sends no email. Someone who is also a member of a normal workspace changes them from there.

[`PUT /operator/workspaces/{workspace_id}/sample-accounts`](/reference/api-operations/operations/put_operator_workspaces_workspace_id_sample_accounts/) gives a demo workspace its sample accounts, and [`POST /operator/workspaces/{workspace_id}/demo-reset`](/reference/api-operations/operations/post_operator_workspaces_workspace_id_demo_reset/) returns it to its starting state. A workspace becomes a demo through its [controls](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/).

The whole-deployment switch `ATTRICAT_DEMO_MODE` applies the same rules to every workspace and turns the operator API off.

## Probes and metrics

These paths answer outside `/api` and are not part of the operation reference.

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/health`, `/health/live`, `/health/ready` | Probes. |
| `GET` | `/metrics` | Prometheus metrics (`Authorization: Bearer`, the `api_metrics_token` secret). |

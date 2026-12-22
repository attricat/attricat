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
| `extension_not_allowed` | 403 | The workspace's [extension allowlist](#workspace-controls) leaves the extension out. `details.extension_id` names it. |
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

The [operation reference](/reference/api-operations/) lists every route with its parameters, request body and responses, generated from the API itself. The tables below group the routes by area and explain what they do.

### Blueprints

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/blueprints` | Published record blueprints, without [archived](/builders/revisions/#archive-a-blueprint) ones. Add `include_drafts=true` to include drafts and `include_archived=true` to include archived blueprints. Each has `archived_at`, `null` unless archived. |
| `GET` | `/blueprints/catalogue` | All blueprint families and revisions, archived ones included, each with `archived_at`. |
| `POST` | `/blueprints` | Create a blueprint (first draft) from `{"definition": "<yaml>"}`. |
| `GET`, `POST` | `/blueprints/{id}/versions` | List revisions, or create the next draft. |
| `POST` | `/blueprints/validate`, `/blueprints/{id}/versions/validate` | Run every check that creating the blueprint, or its next draft, would run, without storing it. Returns the resulting blueprint and attributes, or the same error the save would. |
| `GET` | `/blueprints/{id}` | Current published revision. |
| `GET` | `/blueprints/{id}/versions/{version}` | Exact revision, including drafts. |
| `POST` | `/blueprints/{id}/archive`, `/blueprints/{id}/restore` | Archive a record blueprint or restore it (`blueprints.publish`). Returns the blueprint with `archived_at`. Archiving fails with `blueprint_in_use` while published blueprints relate to it or own its records. |
| `POST` | `/blueprints/{id}/versions/{version}/publish` | Publish a draft. Rules never block it. If enabled [rules](/builders/rules/#rules-and-blueprint-revisions) do not fit the new revision, the response has `rule_warnings`: `[{rule_id, code, name, reason, message}]`, where `reason` is `attribute_missing`, `attribute_type_changed`, or `status_changed`. It also has `reference_warnings`: `[{blueprint_id, blueprint_code, blueprint_name, attribute_code, setting, message}]`, the relationships whose [`picker_filter`](/reference/blueprint/#picker-filter) or [`target_scope`](/reference/blueprint/#target-scope) (`setting`) the new revision no longer fits. |
| `GET` | `/blueprints/by-code/{code}` and `/blueprints/by-code/{code}/versions/{version}` | Look up by code. A blueprint whose records are [part of another blueprint's](/reference/blueprint/#owned-records) has `owner`: `{blueprint, attribute, back_link}`, the published owner, its `owned_records` attribute and the link back. |
| `GET` | `/blueprints/{id}/migration-batches` | Background migration batches. |
| `GET` | `/blueprints/{id}/versions/{version}/safe-migration-impact` | What migrating compatible records to this revision would do: `eligible_records`, `removed_attribute_codes`, `records_with_removed_values`, `removed_values`, `requires_removal_disposition`, and `blockers`: `[{kind, attribute_code}]`, the changes that keep records from migrating automatically, empty when they can. `kind` is `record_schema_narrowed`, `value_type_changed`, `value_schema_narrowed`, `file_policy_narrowed`, `relationship_targets_narrowed`, `cardinality_narrowed`, `target_cardinality_narrowed`, `context_editable_narrowed`, `generated_changed`, `hierarchy_changed`, `balance_changed`, or `extension_type_changed`; `attribute_code` is `null` for the record schema. |
| `POST` | `/blueprints/{id}/versions/{version}/safe-migration-batches` | Start a background batch that migrates compatible records to this revision (`blueprints.publish`). It is refused with `409 blueprint_migration_not_safe` while the impact lists `blockers`. When the revision removes attributes that have values, send `{"removal_disposition": "archive"}`. Returns `202`. |
| `GET` | `/blueprints/{id}/sequences` | Counters of the blueprint's [generated attributes](/reference/blueprint/#counters), with `attribute_code`, `period`, `next_value`, and `updated_at`. |
| `POST` | `/blueprints/{id}/sequences/{attribute_code}/advance` | Raise a counter with `{"next_value": 10000, "period": "2026"}`. `period` defaults to the current one. Needs `blueprints.publish`. |
| `GET` | `/blueprints/{id}/connector-jobs` | Connector jobs. |
| `POST` | `/blueprint-connector-jobs/{id}/run` | Run a connector job, with `{"idempotency_key": "…"}`. |
| `POST` | `/blueprint-connector-jobs/{id}/resync` | Export again every published record of an export job: `{"idempotency_key": "…"}`, plus either `record_ids` (only those records) or `status` (only records with that export status on the job's connection; more than 10,000 such records is a `422`, so resync the whole job instead). Returns `{"run_ids": [...]}`. |
| `GET`, `POST` | `/reusable-attributes`; `POST /reusable-attributes/{id}/versions`; `POST /reusable-attribute-revisions/{id}/publish`; `GET`, `POST /reusable-attribute-groups`; `PATCH`, `DELETE /reusable-attribute-groups/{id}` | Reusable attributes. A group lists its members as `reusable_attribute_codes` (`namespace:code`); its own `code` cannot change. Applying a group attaches each member's latest published revision. Editing or deleting a group does not change records. |
| `POST` | `/reusable-attributes/validate`, `/reusable-attributes/{id}/versions/validate` | Run every check that creating the reusable attribute, or its next revision, would run, without storing it. |

### Records

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/v1/records` | Create a record with values, optional uploaded `files`, and optional `system_tags` and `system_metadata`. See [Files on a new record](#files-on-a-new-record). |
| `POST` | `/v1/records/batch` | Create, update, and delete several records at once: all changes are saved, or none are. See [Batch changes](#batch-changes). |
| `GET`, `PUT` | `/v1/records/{id}` | Read or update a record's form: values, relationships, removals, annotations. See [Owned records in a record read](#owned-records-in-a-record-read) for `?include=owned_records`. |
| `GET`, `DELETE` | `/records/{id}` | Read or delete a record. Deleting a record deletes its [owned records](/reference/blueprint/#owned-records) too, or nothing when one of them can't be deleted. |
| `POST` | `/v1/records/{id}/duplicate` | Create a copy of a record with its values, relationships, and files, when its blueprint declares [`duplicate`](/reference/blueprint/#duplicates); its `values` replace the original's. Unique-key values, generated values, balances and the values a movement sets are left out. An optional body `{"values": [...]}`, shaped as in a create, gives the copy new default-context values for unique key attributes, and must include those the record schema requires; they are validated like any new record's; a copied movement record applies its own movement. Records that are [part of it](/reference/blueprint/#owned-records) are copied too, up to 4 levels deep; `owned_records` counts them per blueprint (`blueprint_code`, `blueprint_name`, `count`). |
| `GET` | `/v1/records/{id}/duplicate/preview` | `{"owned_records": [...], "required_values": [...]}`: the owned records you can read that a duplicate would copy too, in the same shape, and the codes of the required unique key attributes the duplicate must be given. Nothing is written. |
| `POST` | `/v1/records/search` | Search. See below. |
| `POST` | `/v1/records/export?separator=…` | Every record a search body finds, as CSV that imports back. See [CSV import and export](#csv-import-and-export). |
| `GET`, `POST` | `/v1/record-imports` | Your recent imports (`?blueprint=…`), or upload a CSV file (`?blueprint=…&file_name=…`, the file as the body). |
| `GET` | `/v1/record-imports/{id}` | One of your imports, with progress and issues. |
| `POST` | `/v1/record-imports/{id}/preview`, `/start`, `/cancel` | Check every row with a mapping, import the checked rows, or stop. |
| `GET` | `/v1/record-import-options?blueprint=…` | The attributes, contexts and unique keys a mapping may use. |
| `POST` | `/v1/records/labels` | Display labels for up to 100 record IDs: `{"record_ids": [...]}`. Returns only live records you can read; other IDs are left out. |
| `POST` | `/v1/records/facets/relationship-tree/children` | One page of a relationship facet's children, with counts. |
| `GET` | `/v1/records/reusable-attributes?blueprint=…` | The reusable attributes the Explorer offers as filters on a blueprint: those attached to its current-version records whose revision sets `searchable` and `facetable`. |
| `POST` | `/v1/records/facets/system-tags` | The system tags a blueprint's records carry, with counts. See [System tag facet](#system-tag-facet). |
| `GET` | `/records/{id}/preview` | Values per context, with related records inline. |
| `GET` | `/records/{id}/resolved-preview?context_id=…` | Values resolved in one context, with the context each came from, and in `suffix_values` the values of the layout's [`suffix`](/builders/views/#units-after-numbers) paths, keyed by path. |
| `GET` | `/records/{id}/hierarchy` | Ancestors along a relationship. |
| `GET` | `/records/{id}/events` | Server-sent events while the record is open: `record.changed` with `{"record_id", "updated_at"}` when the stream opens and whenever the record changes, whoever changed it, and `record.deleted` before the stream ends. Read the record again to see what changed. An `error` event ends the stream when your access ends; it also closes after 15 minutes or at shutdown, and reconnecting starts with the current version. `503` when you already hold too many. |
| `POST` | `/v1/records/{id}/incoming-relationships` | Records linking to this one. |
| `GET` | `/records` | Browse relationship targets. |
| `GET` | `/records/{id}/values/current` | Current direct values and links. |
| `POST` | `/records/{id}/values` | Append values. |
| `POST` | `/records/{id}/relationships/replace`, `/remove` | Replace or remove relationship targets. |
| `GET` | `/records/{id}/changes` | Change history. Add `limit` (1 to 50) and `offset` for pages. History doesn't keep a file alive: a change's `deleted_file_ids` names the files it mentions that are no longer stored. |
| `GET` | `/records/{id}/values/history` | Value history. Same paging. |
| `POST` | `/records/{id}/values/history/{history_id}/restore` | Restore an earlier value. |
| `GET` | `/v1/records/{id}/movements` | The movements that changed the record's [balances](/reference/blueprint/#balance-attributes), such as a stock item's receipts and issues, in the order they changed them: `{items, next_after}`. Each item has `sequence` (from 1, without gaps), `record_id`, `record_blueprint`, `movement_code`, `balance`, `amount` (a decimal string), `direction` (`in` or `out`) and `applied_at`. Pass `after` (a sequence) and `limit` (1–500, default 100); `next_after` is absent on the last page. Replaying the items rebuilds every balance of the record. `record_id`, `record_blueprint` and `movement_code` are `null` for a record you may not read. |
| `POST` | `/v1/records/{id}/blueprint-migration/preview` | Check migration to the current revision. An issue about a stored value carries that value's `context_id`. |
| `POST` | `/v1/records/{id}/blueprint-migration` | Migrate. `discard_attributes` archives an attribute in every context; `remove_values` (`attribute_code`, `context_id`) archives it in one; `files` claims staged uploads, so a newly required file can be supplied. |
| `POST` | `/v1/records/{id}/reusable-attributes`, `/v1/records/{id}/reusable-attribute-groups/{group_id}` | Attach a reusable attribute or group. |
| `GET` | `/v1/records/{id}/status-transitions?context_id=…` | Declared transitions from the saved status in one context (default context if omitted): `{"items": [{attribute_code, from, to, code, allowed, denial_code, denial_reason, waives_separation, unmet}]}`. `denial_code` is `status_transition_forbidden`, `status_separation_of_duties` or `transition_conditions_unmet`; `waives_separation` is `true` when the transition is allowed only because the caller holds `records.unlock`; `unmet` lists unmet conditions and enforcing rules as violations. |
| `POST` | `/v1/records/{id}/status-unlock` | Change a locking status to any of its options, outside the blueprint's transitions: `{"attribute_code": "…", "context_id": "…", "to": "…", "expected_updated_at": "…"}`, with `context_id` optional (default context). Only the status changes. Requires `records.unlock` (owners and admins). Returns the record. |
| `GET` | `/v1/records/{id}/approvals` | Approvals recorded by status transitions, newest first and 20 per page, with who approved, when, a digest of the covered content, and why an approval was voided. Returns `{"items","has_more"}`; continue with `before_time` (the last item's `approved_at`) and `before_id`. |
| `GET` | `/v1/records/{id}/export-status` | The record's export status at every export extension (`statuses`: connection, status, external ID, error, last sync) and the enabled export destinations (`destinations`). |
| `GET` | `/v1/records/{id}/retention-holds` | Retention holds on the record's files, newest first and 20 per page. Returns `{"items","has_more"}`; continue with `before_time` (the last item's `created_at`) and `before_id`. |
| `GET`, `POST` | `/v1/records/{id}/comments` | The record's comments, newest first and 30 per page, with `has_more`; continue with `before_time` and `before_id`. Post `{"body": "…"}` (Markdown, up to 10,000 characters) to add one; returns `204`. Anyone who can read the record can comment. |
| `GET` | `/v1/records/{id}/comments/count` | `{"count"}`. |
| `PATCH` | `/v1/records/{id}/comments/{comment_id}` | Edit your own comment: `{"body", "revision"}`, with the `revision` you read. Returns `204`, or `409` `comment_conflict` if the comment changed since. |
| `DELETE` | `/v1/records/{id}/comments/{comment_id}?revision=<n>` | Delete your own comment, with the `revision` you read. Returns `204`, or `409` `comment_conflict` if the comment changed since. |

#### Owned records in a record read

`GET /v1/records/{id}?include=owned_records` adds `owned_records` to the record's form: an object keyed by the code of each [`owned_records`](/reference/blueprint/#owned-records) attribute, each a list of `{record, owned_records}` in creation order. A record's own `owned_records` nests what it owns in the same way, up to 4 levels deep, and is left out when it owns nothing.

```json
{ "owned_records": { "lines": [
  { "record": { "id": "…", "blueprint_id": "…" } }
] } }
```

Only records you can read are listed. More than 2,000 owned records returns `422 owned_records_exceeded`, and any other `include` value `422 invalid_input`. Without `include`, the response has no `owned_records`.

### Batch changes

Some changes only make sense together: releasing a new document revision and marking the previous one superseded, or recording a movement and updating the item's current location. Send them as one batch so a failure cannot leave half of the change saved.

```json
POST /api/v1/records/batch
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

- `op` is `create`, `update`, or `delete`. `create` takes the same fields as `POST /v1/records`, plus an optional `record_id` you choose so later operations can link to the new record. `update` takes the same fields as `PUT /v1/records/{id}`. `delete` takes `record_id`.
- `expected_updated_at` on `update` and `delete` is a precondition: if the record changed since you read it, the batch fails with `409 stale_record`. Status changes need it, as in a single update.
- Operations run in order, and each is checked like the equivalent single request when it runs: values, schemas, status transitions, relationship rules, and unique keys. Order them so each is valid at its turn.
- A batch has 1 to 50 operations and up to 1,000 values, links, and removals. A record can appear in only one operation.
- Every operation needs its own permission: `records.write` on the record to update it, `records.delete` to delete it, and workspace-wide `records.write` to create. If any is missing, nothing runs and the response is `403`.

A successful batch returns `200` with one result per operation, such as `{"op": "update", "record": {…}}` or `{"op": "delete", "record_id": "…"}`. Each operation is recorded in the audit log and emits its usual event, but only after the whole batch is saved.

If an operation fails, nothing is saved. The response has that operation's status and error code, the message starts with `operation <index>:`, and `error.details` includes `operation_index` and `record_id`. Fix that operation and send the whole batch again. The CLI equivalent is `acli record batch --operations <file>`.

### Search

```json
POST /api/v1/records/search
{
  "blueprint": { "code": "product", "version": 3 },
  "query": "colors.name:red linen",
  "filters": [{ "field": "price", "operator": "lt", "value": 50 }],
  "relationship_tree_facets": [{
    "source_relationship_field": "categories",
    "hierarchy_field": "parent",
    "context_id": "00000000-0000-4000-8000-000000000001",
    "selected_target_ids": ["e8b7a8d3-c954-4c0f-b658-0f686ba466a3"]
  }],
  "system_tags": ["needs-review"],
  "export_status": { "extension_id": "acme.shopify", "connection": "shop-eu", "status": "rejected" },
  "data_quality": "open",
  "context_code": "PL",
  "sort": { "field": "title", "direction": "asc" },
  "page": { "size": 50, "cursor": null }
}
```

- Omit `blueprint.version` to search all published revisions.
- `query` uses the [search syntax](/guides/search-syntax/).
- `source_relationship_field` can be a relationship path of up to three hops, such as `model.brand`. Each hop needs a single target blueprint and `cardinality: one`, and resolves in the facet's context with its own context fallback. The children endpoint accepts the same paths.
- A `relationship_tree_facets` item without `source_relationship_field` filters the searched blueprint by its own `hierarchy_field`: a record matches when it is a selected node or one of its descendants. The children endpoint accepts the same omission to list the blueprint's own tree, counting each node and everything below it.
- `export_status` keeps records with that export status at one extension's connection, or its default destination when `connection` is omitted. `status` is `pending`, `synced`, `rejected`, `retrying`, `uncertain`, or `withdrawn`. It combines with the other filters like any of them, with no limit on how many records have the status.
- `data_quality` keeps records by their unresolved rule findings: `open` (at least one open finding), `acknowledged` (unresolved findings, all acknowledged), or `clean` (none). It requires `rules.read`; without it the request returns `403 data_quality_filter_forbidden`.
- Filter operators are `eq`, `contains`, `starts_with`, `gt`, `gte`, `lt`, `lte`, and `is_set`, whose `value` is `true` or `false`. `field` can be a relationship path of up to three hops.
- `relationship_filters` (`[{"field", "selected_target_ids"}]`) keeps records that reach the selected targets through `field`, a relationship path of up to three hops. `field` can also be the code of an [`owned_records`](/reference/blueprint/#owned-records) attribute, such as `lines`: a record then matches when one of its owned records links to a selected record through any relationship except the one back to the owner. With `"match": "all"`, each selected record may be on a different owned record.
- A filter, sort or `relationship_filters` path may pass through a relationship to several blueprints. The segment after it is looked up on every target. At least one must declare it, and all that do must agree on its value type and, for a relationship the path continues through, on its targets. Otherwise the request returns `422 relationship_path_type_conflict`. Records linked to a blueprint without the segment have no value there. Blueprint responses list a table column's path in `table_path_attributes`, with `declared_on` naming the blueprints that have its last attribute when not all of them do.
- `outdated: true` keeps records pinned to an older published blueprint revision.
- `page.size` defaults to 20 and can be at most `RECORD_MAX_PAGE_SIZE` (100 by default).
- `context_code` (default `default`) is the context in which filters, sorting, and `table_values` are resolved, inheriting from parent contexts per attribute. `query` matches values in every context.
- `sort.field` must be a scalar column in the blueprint's table view, `blueprint_version`, `system_tag:<tag>`, or `publication_status` (with `sort.context_code` naming a channel). `system_tag:<tag>` sorts records that carry the tag apart from the rest, by record ID within each group.
- `system_tags` (at most 20) keeps records that carry every listed tag, including [Core tags](#system-tags) such as `attricat.needs_attention`.
- Responses contain `items`, `next_cursor`, `result_version_scope`, and, for each item, `system_tags` and `table_values`. Pass `next_cursor` back as `page.cursor` with the same sort.
- For a relationship-path column with `link: true`, an item also has `table_links`: for that column's path, a list of `{id, value}`, each value with the ID of the record it was read from. Items without such values leave `table_links` out.
- For columns with a [`suffix`](/builders/views/#units-in-table-columns), an item also has `suffix_values`: the value of each suffix path that has one for the caller, keyed by path, resolved in `context_code`. A column shows its first listed path's value after each number. Items without such values leave `suffix_values` out.
- `include_total` returns a first-page total in `total_count`, capped at 500; `total_count_capped` says when the cap was reached.
- `include_blueprint: false` leaves `blueprint` out of the response, for later pages when you kept the first page's.
- `include_previews: false` leaves out each item's `preview` and `related` records, unless a table column uses an extension renderer. `display` and `table_values` are always returned.

#### System tag facet

`POST /v1/records/facets/system-tags` lists the system tags a blueprint's live records carry, with how many records have each, the most used first:

```json
POST /api/v1/records/facets/system-tags
{ "blueprint": { "code": "product" }, "prefix": "needs", "limit": 50 }

{ "items": [{ "tag": "needs-review", "count": 12 }], "truncated": false }
```

- Omit `blueprint.version` to count records of every revision.
- `prefix` keeps tags that start with it, ignoring case.
- `limit` is 1 to 100 (default 50). `truncated` is `true` when more tags match.
- `attricat.sample` is never listed; records show it as the sample badge.
- The facet reads every record of the blueprint, so call it when someone opens a tag picker rather than with every search. When `truncated` is `false` the answer holds every tag, so filter it yourself as the person types; the same goes for a complete answer to a shorter prefix.

#### System tags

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

### CSV import and export

The [CSV import and export guide](/guides/csv-import-export/) describes the file format.

- `POST /v1/records/export` takes a search body and returns `text/csv`. `separator` is `,` (default), `;` or a tab (`%09`). More than 50,000 records returns `422 csv_export_too_large`.
- `POST /v1/record-imports?blueprint=product&file_name=products.csv`, with the file as the body (up to 10 MB), returns `201` with the file's `columns` and a `suggested_mapping`. Files that cannot be read return `422` with a `csv_*` code, such as `csv_not_utf8`.
- `POST /v1/record-imports/{id}/preview` with `{"mapping": {"columns": [{"column": 0, "attribute_code": "sku"}], "update_key": "sku"}}` checks every row in the background, writing nothing. Read the import until `status` is `previewed`; `preview` then counts the rows that create, update or fail, and `issues` lists problems by `row` and `column`.
- `POST /v1/record-imports/{id}/start` imports the checked rows in the background, skipping rows with problems, until `status` is `completed` or `failed`.
- Imports need `records.write`, run with your permissions, and are visible only to you.

### Files

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/records/{record_id}/file-attributes/{attribute_code}/uploads` | Upload with `multipart/form-data`: one or more `files` parts and an optional `context_id` part. Returns `201`. |
| `POST` | `/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads` | Upload files for a record you are about to create. Same body as above. Returns `201` with `files` and `expires_at`. |
| `PUT` | `/records/{record_id}/file-attributes/{attribute_code}/references` | Reorder or remove a file attribute's files: `{"context_id"?, "expected_file_ids", "file_ids"}`. `expected_file_ids` is the current list and `file_ids` the new one, taken from it. Returns `{"record_updated_at"}`, or `409` `file_references_changed` if the list changed. Removed files stay in history. |
| `GET` | `/files/{file_id}` | Metadata and processing status. |
| `GET` | `/files/{file_id}/download` | Original file. Supports one `Range`. |
| `GET` | `/files/{file_id}/variants/{kind}/download` | `thumbnail` or `display` variant. |
| `GET`, `POST` | `/files/{file_id}/retention-holds` | List a file's retention holds, or place an explicit hold with `{"days": 365, "reason": "…"}` (`files.hold`). |
| `POST` | `/files/{file_id}/retention-holds/{hold_id}/release` | Release an explicit hold early (`files.hold`). Holds placed by a status cannot be released. |

Downloads return `409 file_processing` until the file is `ready`. With malware scanning enabled, a new file is `scanning` until its scan finds it clean, and `infected` if the scan rejects it.

#### Files on a new record

A record whose schema requires a file is created with its files in one request. First upload each file to `/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads`, which needs permission to create records. Then pass the returned IDs to `POST /v1/records`:

```json
{
  "blueprint": { "code": "product" },
  "values": [],
  "files": [{ "attribute_code": "photos", "file_ids": ["…"] }]
}
```

Add `context_id` to an entry for a context other than the default. Uploaded files can only be used by you, for the same blueprint, attribute and context, and only once. They are deleted if no record uses them within an hour. Otherwise the request returns `422 invalid_file_references`.

### Contexts and publication

| Method | Path | Description |
| --- | --- | --- |
| `GET`, `POST` | `/contexts` | List or create contexts. |
| `GET` | `/contexts/{code}` | Read by code. |
| `PUT`, `DELETE` | `/contexts/id/{id}` | Update or delete. |
| `GET` | `/publication-channels` | Channel contexts. |
| `PUT` | `/publication-channels/{context_id}` | `{"enabled": true}` to make a context a channel. Optional `required_rule_codes` (up to 32 rule codes) and `require_valid_record` set the checks publication requires; omitted fields keep their current value. Invalid or repeated codes, or codes that name no rule in the workspace, return `422 invalid_input`. |
| `GET`, `POST` | `/v1/records/{id}/publications` | Publication status, or publish with `{"context_id": "…"}`. |
| `POST` | `/v1/records/publications` | Publication statuses for up to 100 record IDs: `{"record_ids": [...]}` returns `{"items": [{"record_id", "publications"}]}`. Returns only live records you can read; other IDs are left out. |
| `POST` | `/v1/records/{id}/publications/unpublish` | Unpublish from one channel. |
| `POST` | `/v1/records/{id}/publications/publish-all` | Publish to every channel. |
| `GET` | `/v1/records/{id}/publications/readiness` | For each enabled channel: `{context_id, context_code, ready, violations}`. |
| `POST` | `/blueprints/{id}/versions/{version}/record-publications`, `…/publish-all` | Publish all records of a revision. |

### Saved searches

| Method | Path | Description |
| --- | --- | --- |
| `GET`, `POST` | `/saved-views` | List (optional `q`) or create named searches. Create takes `kind` (`explorer_search`), `name`, optional `description`, `visibility` (`private` or `workspace`), and `state`. |
| `GET`, `PUT`, `DELETE` | `/saved-views/{id}` | Read your own or a search shared with the workspace; update or delete your own. |
| `POST`, `GET` | `/view-state-links`, `/view-state-links/{id}` | Create or read a shareable snapshot. |

State is at most 32 KiB and uses the Explorer URL keys: `blueprint`, `version`, `allVersions`, `query`, `context`, `locked`, `sort`, `attributeFilters`, `relationshipFacets`, `browseBy`, `exportStatus`, `systemTags`, and `dataQuality`.

### Notifications

Every route acts on your own [inbox](/guides/inbox/) in the current workspace and needs only an active membership. Another member's notification returns `404`.

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/notifications` | Newest first, 30 per page, with `has_more` and `unread_count`. `unread_only=true` skips read ones; continue with `before_time` and `before_id` from the last item. |
| `GET` | `/notifications/unread-count` | `{"count"}`. |
| `GET`, `DELETE` | `/notifications/{id}` | Read one, or delete it permanently. |
| `PATCH` | `/notifications/{id}` | `{"read": true}` or `{"read": false}`. |
| `POST` | `/notifications/read-all` | Mark every unread notification read; optional `{"up_to": "<RFC 3339>"}` keeps later ones unread. Returns `{"updated"}`. |

Each notification has `id`, `kind` (for example `record.assigned`), a plain-text `title`, an optional `body`, the actor, an optional `subject` (`{"kind": "record" | "agent_conversation" | "rule", "id"}`), kind-specific `data`, `read`, `read_at`, and `created_at`. New kinds can appear; show `title` for kinds you do not recognize.

### Translations

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/lexicon/entries` | List entries, optionally for one `language` (`records.read`). |
| `PUT` | `/lexicon/entries` | Create or replace an entry: `key`, optional `context`, `language`, optional `plural_category` (default `other`), and `text` (`blueprints.write`). |
| `DELETE` | `/lexicon/entries` | Delete the entry identified by the `key`, `context`, `language`, and `plural_category` query parameters (`blueprints.write`). |
| `GET` | `/lexicon/export` | Export one `language` as an import file (`blueprints.read`). |
| `POST` | `/lexicon/import` | Import a file for one language; `mode=replace` also deletes entries missing from it (`blueprints.write`). |
| `GET` | `/lexicon/report` | Untranslated references, missing plural categories, and orphaned entries for comma-separated `languages` (`blueprints.read`). |

See [Translate labels](/builders/translations/).

### Rules and workflows

`GET` rule, run, and finding routes need `rules.read`; the other rule routes need `rules.manage`.

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/rules` | One item per rule, optionally narrowed by `blueprint_id`. Each item has the current revision's `id`, `blueprint_id`, `context_id`, `code`, `name`, `version`, `definition`, `definition_hash`, `compiled_plan`, `enabled`, `created_at` and `updated_at`, and `not_applicable`: `[{blueprint_version, reason, message}]`, the revisions the rule skips among the latest published revision and the revisions that have live records. |
| `GET` | `/rules/{id}` | One rule, in the same shape. |
| `POST` | `/rules` | `{"blueprint_id": "…", "context_id": null, "definition": "<yaml>"}`. Creates a disabled rule at revision 1. The definition is checked against the blueprint's latest published revision. |
| `POST` | `/rules/validate` | The same body; checks the rule without saving it. |
| `PUT` | `/rules/{id}` | `{"definition": "<yaml>", "expected_version": 3, "accept_existing_violations": false}`. Saves a new current revision. With `expected_version`, the save fails with `stale_rule` if another revision became current. |
| `GET` | `/rules/{id}/revisions` | The changelog, newest first: `{rule_id, version, name, definition, definition_hash, created_by_user_id, created_at}`. |
| `GET` | `/rules/{id}/revisions/{version}` | One revision. |
| `POST` | `/rules/{id}/enable`, `/rules/{id}/disable` | Enable or disable the rule. `/enable` accepts an optional `{"accept_existing_violations": true}` for an enforcing rule whose dry run found violations. |
| `POST` | `/rules/{id}/run-now` | `{"record_id": null, "dry_run": false, "idempotency_key": "…"}`. A normal run needs the rule enabled. A dry run may add `"definition": "<yaml>"` to check a definition that is not saved yet; otherwise it checks the current revision. Returns `202` with `id`. |
| `GET` | `/rule-runs`, `/rule-findings` | Runs and findings. A run has the `definition_hash` it checked and `candidates_skipped`, the records it skipped because the rule does not fit their blueprint revision. Its `truncated` is `true` when it stopped at its record limit before checking every record. Add `limit` and `offset` for pages; the `x-next-offset` header gives the next page's offset. `unresolved=true` leaves out resolved findings. Findings also narrow by `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity` (`info`, `warning`, `error`, `critical`) and `state` (`open`, `acknowledged`, `resolved`). Rules in `GET /rules` and `GET /rules/{id}` carry `open_findings` and `acknowledged_findings`. `GET /rule-runs` narrows by `rule_id` and `record_id`. `scope=all_records` keeps runs over every record and `scope=record` runs that checked one record. |
| `GET` | `/rule-runs/{id}` | One run. A dry run adds `dry_run_failures`: the first 50 records it would flag, each with `record_id`, `message` and `evidence`. |
| `GET` | `/rule-findings/count` | `{count}` of the findings the list's filters match: `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity`, and `state`. Without `state` it counts open and acknowledged findings; `unresolved=false` counts every state. |
| `POST` | `/rule-runs/{id}/replay`, `/rule-findings/{id}/acknowledge` | Replay a dead letter; acknowledge a finding. |
| `POST` | `/rule-findings/acknowledge` | Acknowledge many open findings. Body `{finding_ids}` (1 to 5,000) or `{matching: {record_id, rule_id, blueprint_id, context_id, severity}}`, which acknowledges up to 5,000 open findings that match. Returns `{acknowledged}`. |
| `POST` | `/rule-findings/recheck` | Re-check one record against every enabled rule of its blueprint. Body `{record_id, idempotency_key}`; returns `202 {run_ids}`. Pass `record_id` to `GET /rule-runs` or `/rule-findings` to follow one record. |
| `GET` | `/v1/records/{id}/rule-findings`, `/v1/records/{id}/rule-findings/count`, `/v1/records/{id}/rule-runs`, `/v1/records/{id}/rules` | One record's open and acknowledged findings (with `limit` and `offset`), their `{count}`, the runs that checked it, and the rules of its blueprint. They need `records.read` on the record, not `rules.read`. |
| `POST` | `/workflows/validate` | Validate workflow YAML. |
| `GET`, `POST` | `/workflows`, `/workflows/{id}/versions` | List or create workflows and revisions. |
| `GET` | `/workflows/{id}`, `/workflows/{id}/versions/{version}` | One workflow, or one of its revisions. |
| `POST` | `/workflows/{id}/versions/{version}/publish`, `/enable`; `/workflows/{id}/disable` | Lifecycle. |
| `POST` | `/workflows/{id}/run-now` | Manual run. |
| `GET` | `/workflow-runs` | Run history. `workflow_id` limits it to one workflow. |
| `GET` | `/workflow-runs/summary` | Each workflow's `dead_letters`, `latest_status` and `latest_created_at`, counted over all its runs. |
| `GET` | `/workflow-runs/{id}/targets` | Per-record outcomes of a `referencing_records_update` action. |
| `POST` | `/workflow-runs/{id}/replay` | Replay a dead letter. |

### Agents

While the deployment operator has agents off for the workspace, these routes return `403 agents_disabled`.

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/agent/conversations` | Create a conversation, optionally about a record (`record_id`, `context_id`). |
| `GET` | `/agent/conversations/search` | Pages of conversations, newest first. `q` matches titles and user messages. Lists conversations not about a record unless `scope=all`; `record_id` (and optionally `context_id`) lists the conversations about one record. |
| `GET`, `PATCH`, `DELETE` | `/agent/conversations/{id}` | Read, rename, or archive. |
| `PUT` | `/agent/conversations/{id}/auto-approval` | `{"enabled": true}` approves the agent's changes in a conversation about a record automatically, on your behalf. Turning it on needs `records.write` on the record; anyone who can read the conversation can turn it off. |
| `GET`, `POST` | `/agent/conversations/{id}/messages` | Messages. Posting starts a run and returns `202`. |
| `POST` | `/agent/conversations/{id}/uploads` | Upload an attachment. |
| `GET` | `/agent/conversations/{id}/runs` | Runs. |
| `GET` | `/agent/runs/{run_id}` | One run and its status. |
| `GET` | `/agent/runs/{run_id}/events` | Server-sent events. Reconnect with `Last-Event-ID`. |
| `GET` | `/agent/approvals` | Pending approvals. |
| `POST` | `/agent/tool-calls/{id}/approve`, `/reject` | Decide. |
| `POST` | `/agent/smart-fill` | Suggest values for a record's fields from text and attachments, without saving them: `{"record_id", "context_id", "is_default_context", "content", "conversation_id"?, "draft_values"?, "attachment_ids"?}`. Returns `{"fields", "explanation"}`. |

### Workspace and access

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/auth/discover`, `/auth/login`, `/auth/renew`, `/auth/logout` | Sessions. `/auth/login` returns the session, or `{"sign_in_step": "two_step" \| "choose_workspace", "ticket", "expires_at"}` (with `workspaces` for a choice) when another step follows. |
| `POST` | `/auth/login/two-step` | `{"ticket", "code"}`: an authenticator or recovery code for a sign-in that asked for one. Returns the session or the workspace choice; `422 two_step_code_invalid`, or `410 sign_in_expired` once the ticket is spent, expired or out of tries. |
| `POST` | `/auth/login/workspace` | `{"ticket", "workspace_id"}`: the workspace the sign-in enters. `404` for a workspace the account is not in, `410 sign_in_expired` for a spent ticket. |
| `GET` | `/auth/workspaces` | The signed-in account's active workspaces, with `current` and `switchable`. Browser sessions only. |
| `POST` | `/auth/workspaces/switch` | `{"workspace_id"}`: move this password session to another of the account's workspaces; returns the new session with new cookies, and the sign-in's age carries over. `404` for a workspace the account is not in, `409 workspace_switch_requires_sign_in` for single sign-on sessions or workspaces that restrict passwords. |
| `GET` | `/auth/two-step` | Your [two-step login](/operate/workspaces/#two-step-login): `available`, `enabled`, `recovery_codes_remaining`, `required`. |
| `POST` | `/auth/two-step/totp`, `/auth/two-step/totp/confirm` | Start setting up an authenticator (returns `secret` and `otpauth_uri`), then turn two-step login on with `{"code"}`, which returns the ten `recovery_codes` once. Browser sessions only. |
| `POST` | `/auth/two-step/recovery-codes` | `{"code"}`: replace the recovery codes. |
| `POST` | `/auth/two-step/disable` | `{"code", "password"}`: turn two-step login off. `409 two_step_required` while a workspace of the account requires it. Returns `204`. |
| `POST` | `/auth/two-step/verify` | `{"code"}`: pass the second step for this session in a workspace that requires it. Returns the session. |
| `POST` | `/auth/password` | Change your own password from a signed-in browser, `{"current_password", "new_password"}`. Ends your other browser sessions, keeps personal API tokens, and returns the replacement session. |
| `POST` | `/auth/account/delete` | Delete your own account in every workspace from a signed-in browser, with `{"current_password"}` if the account has a password. `409 account_billing_contact` while you are a workspace's billing contact, and `409 account_sole_owner` while you are its only owner. It cannot be undone; see [Deleting your account](/operate/workspaces/#deleting-your-account). |
| `POST` | `/auth/password-reset`, `/auth/password-reset/confirm` | Request a reset link with `{"email"}`, then set the password with `{"token", "password"}`. Both return `204`. |
| `POST` | `/auth/password-reset/inspect` | Return `{"email"}` of the account a reset link's `{"token"}` would change, without using the link up. An unusable link returns `422 password_reset_invalid`. |
| `POST` | `/onboarding/complete` | Set a new user's password from their onboarding link: `{"invitation_secret", "onboarding_secret", "password"}`. |
| `POST`, `GET` | `/auth/oidc/start`, `/auth/oidc/callback/{workspace_id}` | Sign in through the workspace's identity provider. `start` returns `authorization_url`, and takes `invitation_secret` to accept an invitation. |
| `POST` | `/auth/oidc/invitation` | From an invitation's `secret`, its `login_identifier`, provider `display_name`, and `password_allowed`: whether `POST /auth/login` with `invitation_secret` can accept it. |
| `GET`, `POST` | `/auth/oidc/link` | Whether the caller's account is linked to the provider; start linking it. |
| `DELETE` | `/workspace/members/{id}/identity` | Remove a member's link to the provider (`workspace.manage`). |
| `GET`, `PUT` | `/workspace/two-step-requirement` | Read or set `{"required"}`, whether every member who signs in with a password needs two-step login (`workspace.manage`). Setting it needs an active owner, and turning it on needs that owner to use two-step login (`409 two_step_not_enabled`). Returns `required` and `members_without_two_step`. |
| `GET` | `/auth/session` | Current identity and capabilities. |
| `PATCH` | `/auth/preferences` | Your display preferences: `time_zone` (an IANA name such as `Europe/Warsaw`), `language` (`en` or `pl`), `color_mode` (`light` or `dark`) and `format_locale` (a locale such as `pl-PL` whose conventions format numbers). A field you leave out keeps its value; `null` clears it. Returns the session. |
| `PUT`, `DELETE` | `/auth/display-name` | Set your display name, `{"display_name"}` with 2 to 64 letters, digits, and spaces, or clear it. Returns the session. |
| `PUT`, `DELETE` | `/auth/avatar` | Upload your avatar as `multipart/form-data` with one `file` part (returns `201`), or remove it. |
| `POST` | `/auth/access` | Which of the named records, blueprints or contexts (`kind`, `ids`, at most 500) the caller holds a `permission` on, counting record, blueprint-family and context-subtree grants. |
| `GET`, `POST`, `DELETE` | `/personal-access-tokens[/{id}]` | Personal API tokens. The secret is returned once. |
| `GET` | `/workspace/members`; `PUT /workspace/members/{id}` | Members and state. |
| `POST`, `DELETE` | `/workspace/members/{id}/grants[/{grant_id}]` | Role grants. |
| `POST` | `/workspace/members/{id}/transfer-ownership` | Transfer ownership. |
| `GET`, `POST`, `PUT` | `/workspace/roles[/{id}]`, `…/duplicate`, `…/retire` | Roles. |
| `GET` | `/workspace/permissions`, `/workspace/assignable-roles`, `/workspace/token-permissions`, `/workspace/grant-targets/{scope}` | Lookups for administration screens. |
| `GET`, `POST`, `DELETE` | `/workspace/invitations[/{id}]`; `POST /workspace/invitations/accept` | Invitations. |
| `POST` | `/workspace/users` | Create a user. |
| `GET`, `PUT` | `/workspace/navigation`; `GET /workspace/navigation/sidebar` | Sidebar shortcuts. |
| `GET`, `PUT` | `/workspace/agent-settings` | How agent bulk edits are approved (`agents.manage`): `{"bulk_edits": "per_proposal" \| "per_record", "bulk_edit_max_records": 1–5000}`. |
| `GET` | `/workspace/usage` | The workspace's [usage](/operate/workspaces/#usage) against its limits (`usage.read`): `{"records", "files", "reconciled_at"}`, each meter with `used`, `limit`, `allowed`, `state`, `exceeded_at` and `grace_ends_at`. |
| `GET` | `/workspace/agent-usage` | The agent's runs, model calls, tokens and tool calls in one UTC month, in total, by model and by member, with the monthly token budget (`agents.manage`). `?month=YYYY-MM`, the current month by default. |
| `GET`, `PATCH` | `/workspace/tag-colors` | Colors of record system tags. `GET` (`records.read`) returns `{"defaults": {tag: color}, "overrides": {tag: color}}`; a tag's color is its override, else its default. `PATCH` (`tag_colors.manage`) takes `{"set": {tag: color}, "reset": [tag]}` and returns the result. Colors: `gray`, `blue`, `teal`, `green`, `yellow`, `orange`, `red`, `purple`, `pink`. |
| `POST` | `/workspace/catalog-reset` | Return the workspace's catalog to that of a new workspace (`workspace.manage`); see [Start over](/builders/solution-packs/#start-over). Takes `{"dry_run": bool, "confirm": login_identifier}`. Without `dry_run`, `confirm` must equal the workspace's login identifier, otherwise the request fails with `catalog_reset_not_confirmed`. Unless the server runs with `ATTRICAT_SETUP_MODE=true`, only the dry run is allowed (`403 setup_mode_required`). Returns `{"dry_run": bool, "deleted": {table: rows}, "updated": {table: rows}}`; a dry run changes nothing. |
| `GET`, `POST` | `/workspace/exports` | The workspace's 20 most recent [exports](/operate/workspaces/#export-the-workspace), or start one (`workspace.manage`). `POST` returns `202` with the new export, or `200` with the one already running. |
| `GET` | `/workspace/exports/{id}`, `/workspace/exports/{id}/download` | One export with its `status` (`queued`, `running`, `ready`, `failed`, `expired`), progress (`records_done` of `records_total`, `files_done` of `files_total`, `bytes_written`) and `expires_at`; download a `ready` one as a ZIP archive, with `Range` support (`workspace.manage`). |
| `GET` | `/directory` | Users and teams that user or team attributes can reference (`records.read`). |
| `GET` | `/directory/users/{user_id}` | One workspace member's profile with their teams (`records.read`). |
| `GET`, `POST`, `PATCH`, `DELETE` | `/workspace/teams[/{id}]` | Teams (`members.manage`). `PATCH` takes `name` and/or `member_user_ids`, which replaces every member. |
| `GET` | `/audit-events` | Audit log. |

### Extensions

| Method | Path | Description |
| --- | --- | --- |
| `GET`, `POST`, `DELETE` | `/extension-registries[/{id}]`; `GET /extension-registries/discover`; `GET /extension-registries/extensions/{owner}/{repo}[/icon]` | Registries and discovery. |
| `GET` | `/extension-registries/updates` | Installed extensions that have a newer version in a registry: `extension_id`, `installed_version`, `latest_version`, `repository`, and `registry_source`. |
| `GET`, `POST` | `/extensions` | List or install. |
| `POST` | `/extensions/sideload` | Install an uploaded `application/zstd` archive. |
| `POST` | `/extensions/{id}/upgrade-archive` | Upgrade from an uploaded `application/zstd` archive of a newer version. |
| `POST` | `/extensions/{id}/{contribution_id}/input-uploads` | Upload the multipart `file` an action asks for; returns `{"file"}`. Needs `records.write`. Pass its ID as `input_file_id` when starting the operation. |
| `GET`, `DELETE` | `/extensions/{id}` | Read or remove. |
| `POST` | `/extensions/{id}/upgrade`, `/enable`, `/disable`, `/quarantine` | Lifecycle. |
| `PUT` | `/extensions/{id}/configure` | Configuration. |
| `POST`, `DELETE` | `/extensions/{id}/grants[/{kind}/{grant_id}]` | Grants. |
| `GET` | `/extensions/runtime` | Enabled client contributions. |
| `PUT` | `/workspace/extensions-mode` | `{"enabled": false}` turns off all extensions in the workspace. |
| `GET` | `/workspace/extension-allowlist` | The extension allowlist the deployment operator set, `{"extension_ids": [...]}`, or `{"extension_ids": null}` without one. Read-only. |
| `GET`, `PUT` | `/workspace/extension-layout` | Contribution layout. |
| `GET`, `PUT`, `DELETE` | `/extensions/{id}/secrets[/{name}]` | The extension's secrets: declared and set ones by name on read, values write-only. Needs `extensions.manage`, also to read. |
| `POST` | `/extensions/{id}/operations` | Start an operation. `{"operation_id", "input", "idempotency_key", "source_reference"?, "destination_reference"?}`. Returns `202` with `id`. |
| `GET` | `/extension-operation-runs[/{id}]`, `…/artifacts`, `…/deliveries` | Runs, outputs, deliveries. |
| `GET` | `/extension-operation-runs/{id}/artifacts/{artifact_id}/download` | Download an output. |
| `POST` | `/extension-operation-runs/{id}/cancel`, `…/replay` | Cancel a run (`204`), or replay one (`202`). |
| `POST`, `GET`, `PATCH` | `/extensions/{id}/operation-schedules`, `/extension-operation-schedules[/{id}]` | Schedules. |
| `POST` | `/extensions/{id}/{contribution_id}/operations` | Start an interactive operation from an action or dialog on the selected records: `{"release_id", "operation_id", "input", "idempotency_key", "input_file_id"?, "selection": {"blueprint_id", "blueprint_version", "context_id", "record_ids"}}`. Returns `202` with `run_id`. |
| `POST` | `/extensions/{id}/{contribution_id}/command` | Run a command of an installed extension: `{"release_id", "command_id", "payload"}`. Needs `records.write`. |
| `GET`, `POST` | `/extensions/{id}/{contribution_id}/artifact`, `/extensions/{id}/{contribution_id}/storage/{release_id}` | A contribution's client bundle, and its extension storage. Need `records.read`. |
| `POST` | `/extensions/{id}/{contribution_id}/frame-failures` | Report that a contribution's frame could not start or went blank: `{"kind": "start_failed" \| "stopped_working"}`. Counted in `attricat_extension_frame_failures_total`; answers `204`. Needs `records.read`. |
| `GET` | `/extension-runs` | Your recent interactive runs, optionally for one `extension_id`. |
| `GET` | `/extension-runs/{run_id}` | One interactive run with its outputs. You see your own runs; `extensions.manage` holders see every run. Add `scope=own` to see only your own. |
| `POST` | `/extension-runs/{run_id}/cancel` | Cancel a run that has not finished. Returns `204`, or `409` once it can no longer be cancelled. Its initiator can always cancel it, even after losing access to a selected record. An optional `extension_id` refuses another extension's run. |
| `GET` | `/extension-runs/{run_id}/artifacts/{artifact_id}/download` | Download an output of a completed run. Takes `scope=own` like the run. |
| `GET` | `/extensions/{id}/export-status` | Status counts per connection and status, a page of export mappings (`?connection=&status=&after=&limit=`, up to 100, continue with `next`), and the 20 most recent rejected or exhausted event deliveries (`handler_failures`); counts and failures come only with the first page. It names records across the workspace, so it also needs a workspace-wide `records.read` grant. |
| `POST` | `/extensions/{id}/export-status/retry` | `{"connection"?, "record_ids"?, "status"?, "run"?, "idempotency_key"?}`, with record IDs, a status, or both: set up to 1,000 matching records back to `pending` (records chosen by ID alone that were never exported start as `pending` when one of the extension's export jobs covers their blueprint and connection, or the extension handles retry requests itself; deleted records and withdrawn mappings are never selected, and `"status": "withdrawn"` is refused: publish the record again instead) and send the extension `export.retry_requested.v1` for each. With `"run": true`, also resync just those records on the extension's export jobs for that connection; with `idempotency_key` (1–40 ASCII bytes) the same request sent again retries nothing twice: it finds the records it retried and the runs it started, and starts a run only for a job that could not start before. Returns `202` with `{"record_ids", "run_ids", "job_errors"}`; a job that cannot resync is listed in `job_errors` as `{"job_id", "code", "message", "details"}` and does not fail the retry: `code` is `export_job_resync_failed` (with `job_id` and `job_code` in `details`) unless the cause has a more specific error code, which keeps its own details plus those two. Needs a workspace-wide `records.read` grant too; an extension that is not installed with `exports.mappings` is a `404`, and a disabled one a `422`. |
| `POST` | `/extensions/{id}/exports/{export_id}/preview` | `{"record_id", "connection"?}`: the payload the destination's preview command builds for one record, conventionally `{"payload", "issues"}`. Nothing is pushed. Needs `records.write`, like other extension commands, and `records.read` across the whole workspace; `connection` must be a connection of the export's kind. |
| `GET`, `POST` | `/extensions/{id}/connections` | List connections, or create one: `{"connection", "kind", "display_name", "grant_type", "token_url", "device_authorization_url"?, "authorization_url"?, "client_id", "scope"?, "parameters"?, "client_secret"?, "refresh_token"?}`. Responses never contain secrets or tokens, only whether they are stored. |
| `PATCH`, `DELETE` | `/extensions/{id}/connections/{connection}` | Change `display_name`, `token_url`, `device_authorization_url`, `authorization_url`, `scope` (an empty string clears it), or `parameters`, or replace `client_secret` or `refresh_token`; or delete the connection with its credentials. Moving `token_url` or `device_authorization_url` to another host needs `client_secret` again and drops the stored tokens, so the connection waits for authorization unless a `refresh_token` is sent too. Its export mappings stay, so a connection re-created under the same name keeps the destination's external IDs. |
| `POST` | `/extensions/{id}/connections/{connection}/device-authorization`, `…/device-authorization/poll` | Start the device authorization grant (the response holds the user code and verification URL), then complete it once the user has approved. An active connection keeps working while a new authorization is pending. |
| `POST` | `/extensions/{id}/connections/{connection}/authorization-code` | Exchange an authorization code: `{"code", "redirect_uri", "code_verifier"?}`. |
| `POST` | `/extensions/{id}/connections/{connection}/authorization` | Start a browser authorization of an authorization-code connection. Returns `{"authorization_url"}`; the provider sends the browser back to `/public/extension-oauth/callback`. Needs a browser session, not an API token. |
| `POST` | `/extensions/{id}/connections/{connection}/test` | Get an access token to check the connection. |
| `GET` | `/extensions/{id}/host-permission-budgets` | Each host permission's declared and lowered request budget. |
| `PUT`, `DELETE` | `/extensions/{id}/host-permission-budgets/{host_permission_id}` | Lower a declared budget with `{"requests", "per_seconds"}`, never above the declared rate, or reset it. |
| `GET`, `POST` | `/extensions/{id}/annotation-namespace` | The extension's [annotation namespace](#system-tags): whether it is claimed and how many records carry its tags or metadata. `POST` adopts tags and metadata already stored under the extension's name; nothing is renamed or deleted. |
| `POST` | `/extensions/{id}/annotation-namespace/records/{record_id}` | Repair or clean up the namespace on one record: `{"add_tags", "remove_tags", "set_metadata", "remove_metadata", "expected_revision"?}`, with local names. Needs `records.write` on the record too. |
| `GET` | `/public/extension-files/{token}` | A file behind a public link an extension issued. No credentials; it works while the link is unexpired and the extension is enabled with `attricat.files.public_links` and `attricat.files.read`. |
| `GET`, `POST` | `/extensions/{id}/webhook-endpoints` | List the extension's [webhook endpoints](/builders/extensions/#webhooks) with `last_request_at` and `last_reply_status`, never their URLs; or create one with `{"webhook", "endpoint"}` for a webhook the installed release declares. Creating returns `201` with the endpoint, its `path`, and its `url` when `EXTENSION_WEBHOOK_BASE_URL` is set; neither is shown again. A name in use is `409 code_taken` with `details.resource` `webhook_endpoint`. Up to 64 endpoints per extension. |
| `POST` | `/extensions/{id}/webhook-endpoints/{endpoint}/rotate` | Issue a new URL, returned once like on creation. The previous URL stops working at once. |
| `DELETE` | `/extensions/{id}/webhook-endpoints/{endpoint}` | Delete an endpoint (`204`). Payloads it already kept are still processed. |
| `GET`, `POST` | `/public/extension-webhooks/{token}` | Where a sender delivers a webhook. No credentials: the extension's component checks the request and chooses the response, which is returned as it is, with `Cache-Control: no-store`. Attricat answers `404 not_found` for an unknown token, `429 rate_limited` above 600 requests a minute to the endpoint, `503 service_unavailable` when the extension is not enabled with `webhooks.receive` or no longer declares the webhook, `413 payload_too_large` for a body over the webhook's limit, and `500 internal_error` when the component fails. See [Receive webhooks](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#receive-webhooks). |

### Solution packs

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/solution-packs/inspect` | Inspect an `application/zstd` archive. |
| `POST` | `/solution-packs/plans?prefix=…&blueprint_publication=draft\|publish[&include_sample_data=true]` | Create a plan. The body is the `application/zstd` archive, or `multipart/form-data` with an `archive` part and `blueprint_map` (`{key, code}`), `asset_map` (`{key, id}`), and `context_map` (`{key, code}`) parts that map the pack's keys to existing resources. |
| `GET` | `/solution-packs/plans/{id}` | Read a plan. |
| `POST` | `/solution-packs/plans/{id}/apply` | Apply. |
| `GET` | `/solution-packs/applications[/{id}]` | Application history. |
| `POST` | `/solution-packs/applications/{id}/abandon` | Permanently stop an unfinished application. See [Solution packs](/builders/solution-packs/). |
| `GET`, `POST` | `/solution-packs/applications/{id}/checks` | Check runs. |
| `GET` | `/solution-packs/applications/{id}/checks/{run_id}` | One check run. |
| `GET` | `/presentation-assets[/{id}[/content]]` | Presentation assets. |

### Identity provider

`GET`, `PUT`, `PATCH`, and `DELETE /workspace/identity-provider` manage the workspace's OpenID Connect provider and require `workspace.manage`. The operator API has the same operations at `/operator/workspaces/{id}/identity-provider`.

`PUT` takes `issuer`, `client_id`, `display_name`, and `client_secret`. The secret is required for a new provider, issuer, or client ID, and no response includes it. `redirect_uri` in each response is the address to register with the provider.

A new provider is unverified and off. It can be enabled with `PATCH { "enabled": true }` only after a test sign-in, and `PATCH { "password_sign_in": "owners" }` needs an enabled provider. Changing the issuer or client ID makes it unverified and off again and restores password sign-in for everyone.

### Operator API

These routes run the deployment rather than one workspace, and exist only when the `operator_api_token` secret is set. They accept only `Authorization: Bearer <operator token>`: personal tokens and browser sessions are refused, and the operator token works nowhere else. Block `/api/operator` at your proxy so that only trusted networks reach it.

| Method | Path | Description |
| --- | --- | --- |
| `PUT` | `/operator/workspaces/{id}` | Create a workspace from `name`, `login_identifier`, `owner_email`, and optional `owner_display_name`, and invite its owner. |
| `GET` | `/operator/workspaces` | Workspaces, oldest first. |
| `GET` | `/operator/workspaces/{id}` | One workspace, with `has_active_owner` and `owner_invitation_expires_at`. |
| `GET`, `PUT` | `/operator/workspaces/{id}/controls` | Read or replace the workspace's [controls](#workspace-controls). |
| `GET`, `PUT`, `DELETE` | `/operator/workspaces/{id}/sample-accounts` | Read, give or withdraw a demo workspace's [sample accounts](#demo-workspaces). |
| `POST` | `/operator/accounts/erase` | `{"email"}`: delete a person's account in every workspace at their request, as [Deleting your account](/operate/workspaces/#deleting-your-account) describes. Answers with `billing_contact_workspaces`, the workspaces the address was the billing contact of. `404` for an address no person's account holds; `409 account_sole_owner` while the account is a workspace's only owner. |
| `POST` | `/operator/workspaces/{id}/demo-reset` | [Reset a demo workspace](#demo-workspaces) and install its solution pack again. |
| `GET`, `PUT` | `/operator/workspaces/{id}/sign-in-domains` | Read or replace `{"domains": [...]}`, the email domains whose single sign-on starts in this workspace (at most 50). Domains are lowercased and deduplicated; `422 invalid_sign_in_domain` for one that is not a domain name, `409 sign_in_domain_taken` when another workspace has it. |
| `DELETE` | `/operator/workspaces/{id}/members/{user_id}/two-step` | Remove a member's two-step login, for someone who lost their app and recovery codes. It belongs to the account, so it changes every workspace the account is in. `404` for someone who is not a member, `409 two_step_not_enabled` without one. |
| `POST` | `/operator/workspaces/{id}/owner-invitation` | Replace the owner invitation, optionally with a new `owner_email` or `owner_display_name`, while the workspace has no active owner. Otherwise returns `409 workspace_owner_exists`. |
| `GET` | `/operator/workspaces/{id}/agent-usage` | The workspace's agent usage in one month, as `/workspace/agent-usage` reports it, for invoicing. |
| `GET`, `PUT` | `/operator/workspaces/{id}/agent-budget` | Read or set the monthly agent token budget: `{"monthly_token_budget": 2000000}`, or `null` for none. The field is required. |
| `POST` | `/operator/workspaces/{id}/suspend` | Suspend a workspace. |
| `POST` | `/operator/workspaces/{id}/resume` | Resume a suspended workspace. |
| `DELETE` | `/operator/workspaces/{id}` | Start deleting a suspended workspace. Returns `202` with the deletion. |
| `GET` | `/operator/workspaces/{id}/deletion` | A deletion's progress, also after it finished. |
| `PUT` | `/operator/workspaces/{id}/billing-contact` | `{"email"}`: name whoever pays for the workspace, or `null` for nobody. That person cannot delete their own account until billing is in someone else's name. |
| `PUT` | `/operator/workspaces/{id}/usage-limits` | Set `record_limit` and `file_bytes_limit` (in bytes). A missing or `null` limit is unlimited. |
| `GET` | `/operator/solution-packs/catalog` | The [solution packs](#solution-pack-installs) the deployment offers. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs` | Install a pack from the catalog: `{"pack_id", "include_sample_data"}`. |
| `GET` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}` | An install's progress, result and errors. |
| `POST` | `/operator/workspaces/{id}/solution-pack-installs/{install_id}/abandon` | Give up on an install that cannot finish. |
| `GET`, `POST` | `/operator/workspaces/{id}/exports` | List or start [workspace exports](/operate/workspaces/#export-the-workspace), also while the workspace is suspended. |
| `GET` | `/operator/workspaces/{id}/exports/{export_id}`, `…/download` | One export's progress; download its archive once `ready`. |

You generate the workspace UUID, so a retry is safe: `201` means it was created, `200` means an identical earlier request stands and any unfinished step was completed, and `409 workspace_conflict` means the ID exists with other values. `409 login_identifier_taken` means another workspace holds the identifier. Attricat does not check that you own an identifier's domain, and an identifier cannot change, so check ownership first.

Every workspace response includes `usage`, the same as `GET /workspace/usage` returns to the workspace's administrators: for `records` and `files` (in bytes), `used`, `limit`, `allowed`, `state` (`ok`, `warning`, `over_limit` or `blocked`), `exceeded_at` and `grace_ends_at`. After a limit is first exceeded, the workspace may use 10% more for 30 days; then creating records fails with `409 record_limit_reached`, or uploading with `409 file_storage_limit_reached`. Attricat never changes a limit on its own.

A new workspace has no owner until someone accepts the seven-day invitation, and being named grants nothing before that. If the email fails, the invitation is withdrawn and the response is `502 invitation_delivery_failed`, so repeat the request.

Without a budget, which is the default, agent use is unlimited. With one, new agent requests are refused with `409 agent_token_budget_reached` once the month's input and output tokens reach it, while runs already started finish. See [agent usage](/guides/agents/#usage).

Every workspace response has a `state`: `active`, `suspended`, or `deleting`, with `suspended_at`. See [Suspend and delete a workspace](/operate/workspaces/#suspend-and-delete-a-workspace) for what each does. The deletion response has `workspace_id`, `phase` (`rows`, `objects`, then `completed`), `requested_by`, `requested_at`, `completed_at`, `rows_deleted`, `objects_deleted`, `objects_remaining`, `users_deleted`, `attempts`, `last_error_code`, and `last_error_at`.

#### Solution pack installs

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

`POST /operator/workspaces/{id}/solution-pack-installs` plans the pack with the catalog's prefix and published blueprints, installs the extensions it needs, starts applying it and returns `201`; the remaining steps run in the background. Poll `GET .../solution-pack-installs/{install_id}` until `state` is no longer `running`: it reports `steps` (`total`, `completed`, `failed`, `pending`), the failed steps in `errors`, and the application's diagnostic. The install's ID is the workspace's solution-pack application ID.

A workspace takes one install. Repeating the request with the same pack and sample-data choice returns the same install with `200` and continues it if it stopped. Otherwise the request is refused with `422 solution_pack_not_in_catalog`, `409 solution_pack_install_conflict` (the workspace already has a pack, or this one with the other sample-data choice), `409 solution_pack_install_blocked` (the plan has conflicts or unmet extension requirements, listed in `details.findings`), or `403 workspace_suspended`. `POST .../abandon` gives up on an install that has not completed; what it created stays, and a new install can start.

Installs act as the operator, because the workspace may have no owner yet: the audit log shows `solution_pack.operator_install` events with no actor user and `metadata.actor` set to `operator`. The pack's saved searches still need an owner, as they would belong to an administrator who applied the pack: they go to the workspace's longest-standing active owner or, before anyone has accepted the owner invitation, to the person it invites. They are shared with the whole workspace, and their owner can edit or delete them. If a new owner invitation names someone else before the first owner joins, the searches pass to the new invitee.

#### Workspace exports

The export routes work for any workspace that is not being deleted, including a suspended one, while its members stay refused. To hand over a closed workspace's data: suspend it, `POST .../exports`, poll the export until its `status` is `ready`, download it, and only then delete the workspace. The operator's exports have `requested_by: "operator"` and appear in the workspace's audit log as `workspace.export.start` and `workspace.export.download`.

#### Workspace controls

`GET /operator/workspaces/{id}/controls` returns `{"extension_allowlist", "agents_enabled", "demo"}`. A new workspace has `{"extension_allowlist": null, "agents_enabled": true, "demo": false}`, which works exactly like a self-hosted installation. `PUT` takes every field and replaces them all.

- `extension_allowlist` is `null` for no allowlist, or up to 500 extension IDs; an empty list allows none. The workspace cannot install, upload, upgrade or enable an extension the list leaves out (`403 extension_not_allowed`). An installed extension taken off the list stops running, but keeps its settings, grants and data, and runs again once it is back on the list.
- `agents_enabled: false` turns agents off: every `/agent` route returns `403 agents_disabled`, queued runs fail instead of starting, and the web app hides agents. Conversations are kept.
- `demo: true` makes the workspace a [public demo](#demo-workspaces). Other workspaces are unaffected.

Changes appear in the workspace's audit log as `workspace.controls.update`.

#### Demo workspaces

A public demo can be one workspace of a shared installation. Visitors sign in with sample accounts whose password the sign-in page shows, so the demo refuses what would let one visitor lock out the others, send email or run code on the server.

In a demo workspace these requests return `403 disabled_in_demo`: installing, uploading or upgrading extensions, adding extension registries, installing, applying or undoing solution packs, changing members, role grants, ownership and invitations, creating users, single sign-on settings and linking, the two-step login requirement, and changing a password or two-step login. Its sign-in page offers no single sign-on, the web app hides Solutions, and its agent can only read.

Passwords and two-step login belong to an account, not a workspace. They are refused for a *demo account* everywhere: a sample account, or an account whose only workspaces are demos. A password reset for a demo account answers like any other but sends no email. Someone who is also a member of a normal workspace changes them from there.

`PUT /operator/workspaces/{id}/sample-accounts` gives a demo workspace the accounts `viewer@<identifier>`, `editor@<identifier>` and `admin@<identifier>`, with that built-in role, where `<identifier>` is the workspace's sign-in identifier. Send `{"password": "..."}`, or `{}` to have one generated; the response lists the accounts and the password, and `GET` reads them back. The sign-in page at `/login/<identifier>` then offers them, with the editor selected. No other workspace's sign-in page shows them. A sample account cannot be a member of another workspace: the request returns `409 sample_account_taken` when an address belongs to someone in another workspace, and a sample account cannot accept another workspace's invitation. `DELETE` withdraws the accounts. Demo cannot be turned off while a workspace has sample accounts (`409 demo_sample_accounts_exist`).

`POST /operator/workspaces/{id}/demo-reset` returns a demo workspace to its starting state, for example from a timer. The body is `{"solution_pack": {"pack_id", "include_sample_data"}}`, naming a pack of the catalog, or `{"solution_pack": null}` for an empty workspace. It deletes the catalog as a [catalog reset](/builders/solution-packs/#start-over) does, with every agent conversation, revokes the sample accounts' API tokens and clears their names, preferences and avatars, then installs the pack again as [above](#solution-pack-installs). Poll the returned `solution_pack_install` until it finishes. Roles, teams, installed extensions and workspace settings outside the catalog stay. A reset while the previous install still runs returns `409 solution_pack_install_running`, and a workspace that is not a demo returns `409 workspace_not_demo`.

The whole-deployment switch `ATTRICAT_DEMO_MODE` applies the same rules to every workspace and turns the operator API off.

### Health and operations

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/health`, `/health/live`, `/health/ready` | Probes. |
| `GET` | `/system/health` | Running API version, source branch, and commit (`data_health.read`). |
| `GET` | `/metrics` | Prometheus metrics (`Authorization: Bearer`, the `api_metrics_token` secret). |
| `GET` | `/export-status` | Export status counts per extension, connection, and status, with the enabled export destinations (`data_health.read`). |
| `GET` | `/data-health/summary`, `/blueprints`, `/freshness`, `/completeness`, `/contexts`, `/relationships`, `/storage`, `/background-processing` | Data health. `summary` and `blueprints` take `stale_after_days`. Needs `data_health.read`. |
| `POST` | `/data-health/refresh` | Clear the data-health cache. |
| `GET` | `/event-deliveries/dead-letters` | Failed event deliveries. Needs `roles.manage`. |
| `POST` | `/event-deliveries/{consumer_id}/{event_id}/replay` | Replay one. Needs `roles.manage`. |

Required permissions for each area are in the [permissions reference](/reference/permissions/).

# Records

Create, read, change and delete records, with their values, relationships, history, statuses and comments.

## POST /records

Create a record

Creates a record with values, optional uploaded `files`, and optional `system_tags` and `system_metadata`.

A record whose schema requires a file is created with its files in one request. First upload each file to `POST /blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads`, then pass the returned IDs:

```json
{
  "blueprint": { "code": "product" },
  "values": [],
  "files": [{ "attribute_code": "photos", "file_ids": ["…"] }]
}
```

Add `context_id` to an entry for a context other than the default. Uploaded files can only be used by you, for the same blueprint, attribute and context, and only once. They are deleted if no record uses them within an hour. Otherwise the request returns `422 invalid_file_references`.

A write that adds or removes a reserved `attricat.` [system tag](/reference/api/#system-tags) fails with `invalid_system_tags`.

## POST /records/batch

Change several records at once

Creates, updates, and deletes several records: all changes are saved, or none are. Some changes only make sense together, such as releasing a new document revision and marking the previous one superseded. Send them as one batch so a failure cannot leave half of the change saved.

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

- `op` is `create`, `update`, or `delete`. `create` takes the same fields as `POST /records`, plus an optional `record_id` you choose so later operations can link to the new record. `update` takes the same fields as `PUT /records/{record_id}`. `delete` takes `record_id`.
- `expected_updated_at` on `update` and `delete` is a precondition: if the record changed since you read it, the batch fails with `409 stale_record`. Status changes need it, as in a single update.
- Operations run in order, and each is checked like the equivalent single request when it runs: values, schemas, status transitions, relationship rules, and unique keys. Order them so each is valid at its turn.
- A batch has 1 to 50 operations and up to 1,000 values, links, and removals. A record can appear in only one operation.
- Every operation needs its own permission: `records.write` on the record to update it, `records.delete` to delete it, and workspace-wide `records.write` to create. If any is missing, nothing runs and the response is `403`.

A successful batch returns one result per operation, such as `{"op": "update", "record": {…}}` or `{"op": "delete", "record_id": "…"}`. Each operation is recorded in the audit log and emits its usual event, but only after the whole batch is saved.

If an operation fails, nothing is saved. The response has that operation's status and error code, the message starts with `operation <index>:`, and `error.details` includes `operation_index` and `record_id`. Fix that operation and send the whole batch again. The CLI equivalent is `acli record batch --operations <file>`.

## GET /records/{record_id}

Read a record's form

The record's form: values, relationships and annotations.

`?include=owned_records` adds `owned_records`: an object keyed by the code of each [`owned_records`](/reference/blueprint/#owned-records) attribute, each a list of `{record, owned_records}` in creation order. A record's own `owned_records` nests what it owns in the same way, up to 4 levels deep, and is left out when it owns nothing.

```json
{ "owned_records": { "lines": [
  { "record": { "id": "…", "blueprint_id": "…" } }
] } }
```

Only records you can read are listed. More than 2,000 owned records returns `422 owned_records_exceeded`, and any other `include` value `422 invalid_input`. Without `include`, the response has no `owned_records`.

## PUT /records/{record_id}

Update a record's form

Updates values, relationships, removals and annotations in one request. A write to a status attribute must send `expected_updated_at`, otherwise it fails with `428 status_precondition_required`; a stale one fails with `409 stale_record`.

## DELETE /records/{record_id}

Delete a record

Deleting a record deletes its [owned records](/reference/blueprint/#owned-records) too, or nothing when one of them can't be deleted.

## POST /records/{record_id}/duplicate

Duplicate a record

Creates a copy of a record with its values, relationships, and files, when its blueprint declares [`duplicate`](/reference/blueprint/#duplicates); its `values` replace the original's. Unique-key values, generated values, balances and the values a movement sets are left out.

An optional body `{"values": [...]}`, shaped as in a create, gives the copy new default-context values for unique key attributes, and must include those the record schema requires. They are validated like any new record's; a copied movement record applies its own movement.

Records that are [part of it](/reference/blueprint/#owned-records) are copied too, up to 4 levels deep; `owned_records` in the response counts them per blueprint (`blueprint_code`, `blueprint_name`, `count`).

## GET /records/{record_id}/duplicate/preview

Preview a duplicate

Returns `{"owned_records": [...], "required_values": [...]}`: the owned records you can read that a duplicate would copy too, counted per blueprint, and the codes of the required unique key attributes the duplicate must be given. Nothing is written. `422 duplicate_disabled` when the record cannot be duplicated.

## POST /records/labels

Read display labels

Display labels for up to 100 record IDs: `{"record_ids": [...]}`. Returns only live records you can read; other IDs are left out.

## POST /records/default-values

Preview the values a link would copy

`{"blueprint_id", "blueprint_version", "context_id"?, "relationship", "target_record_id"}` answers `{"values": [{"attribute_code", "value"}]}`: the values a save linking that target would copy into the record, read with your permissions.

## GET /records

Browse relationship targets

## GET /records/{record_id}/preview

Read a record's preview

Values per context, with related records inline.

## GET /records/{record_id}/resolved-preview

Read a record's values in one context

Values resolved in the context `context_id` names, with the context each came from, and in `suffix_values` the values of the layout's [`suffix`](/builders/views/#units-after-numbers) paths, keyed by path.

## GET /records/{record_id}/hierarchy

Read a record's ancestors

Ancestors along a relationship.

## GET /records/{record_id}/events

Follow a record's changes

Server-sent events while the record is open: `record.changed` with `{"record_id", "updated_at"}` when the stream opens and whenever the record changes, whoever changed it, and `record.deleted` before the stream ends. Read the record again to see what changed.

An `error` event ends the stream when your access ends; it also closes after 15 minutes or at shutdown, and reconnecting starts with the current version. `503` when you already hold too many.

## POST /records/{record_id}/incoming-relationships

List the records linking to a record

## GET /records/{record_id}/values/current

Read current values and links

The record's current direct values and links.

## POST /records/{record_id}/values

Append values

## POST /records/{record_id}/relationships/replace

Replace relationship targets

## POST /records/{record_id}/relationships/remove

Remove relationship targets

## GET /records/{record_id}/changes

List a record's changes

Change history, 25 per page unless `limit` (1 to 50) says otherwise. History doesn't keep a file alive: a change's `deleted_file_ids` names the files it mentions that are no longer stored.

## GET /records/{record_id}/values/history

List a record's earlier values

Value history, 25 per page unless `limit` (1 to 50) says otherwise.

## POST /records/{record_id}/values/history/{history_id}/restore

Restore an earlier value

The restore is recorded as a new change.

## GET /records/{record_id}/movements

List a record's movements

The movements that changed the record's [balances](/reference/blueprint/#balance-attributes), such as a stock item's receipts and issues, in the order they changed them.

Each item has `sequence` (from 1, without gaps), `record_id`, `record_blueprint`, `movement_code`, `balance`, `amount` (a decimal string), `direction` (`in` or `out`) and `applied_at`. `limit` is 1–500, default 100. Replaying the items rebuilds every balance of the record. `record_id`, `record_blueprint` and `movement_code` are `null` for a record you may not read.

## POST /records/{record_id}/blueprint-migration/preview

Check a record's migration

Checks migration to the blueprint's current revision. An issue about a stored value carries that value's `context_id`.

## POST /records/{record_id}/blueprint-migration

Migrate a record to the current revision

`discard_attributes` archives an attribute in every context; `remove_values` (`attribute_code`, `context_id`) archives it in one; `files` claims staged uploads, so a newly required file can be supplied.

## GET /records/reusable-attributes

List a blueprint's reusable attribute filters

The reusable attributes the Explorer offers as filters on the blueprint `blueprint` names: those attached to its current-version records whose revision sets `searchable` and `facetable`.

## POST /records/{record_id}/reusable-attributes

Attach a reusable attribute

## POST /records/{record_id}/reusable-attribute-groups/{group_id}

Attach a reusable attribute group

Attaches each member's latest published revision.

## GET /records/{record_id}/status-transitions

List a record's status transitions

Declared transitions from the saved status in one context (the default context if `context_id` is omitted): `{"items": [{attribute_code, from, to, code, allowed, denial_code, denial_reason, waives_separation, unmet}]}`.

`denial_code` is `status_transition_forbidden`, `status_separation_of_duties` or `transition_conditions_unmet`; `waives_separation` is `true` when the transition is allowed only because the caller holds `records.unlock`; `unmet` lists unmet conditions and enforcing rules as violations.

## POST /records/{record_id}/status-unlock

Unlock a record's status

Changes a locking status to any of its options, outside the blueprint's transitions: `{"attribute_code": "…", "context_id": "…", "to": "…", "expected_updated_at": "…"}`, with `context_id` optional (default context). Only the status changes. Requires `records.unlock` (owners and admins). Returns the record.

## GET /records/{record_id}/approvals

List a record's approvals

Approvals recorded by status transitions, newest first and 20 per page, with who approved, when, a digest of the covered content, and why an approval was voided.

## GET /records/{record_id}/export-status

Read a record's export status

The record's export status at every export extension (`statuses`: connection, status, external ID, error, last sync) and the enabled export destinations (`destinations`).

## GET /records/{record_id}/retention-holds

List retention holds on a record's files

Newest first and 20 per page.

## GET /records/{record_id}/comments

List a record's comments

Newest first and 30 per page.

## POST /records/{record_id}/comments

Comment on a record

Takes `{"body": "…"}` (Markdown, up to 10,000 characters) and returns the new comment's `id`. Anyone who can read the record can comment.

## GET /records/{record_id}/comments/count

Count a record's comments

Returns `{"count"}`.

## PATCH /records/{record_id}/comments/{comment_id}

Edit your comment

Takes `{"body", "revision"}`, with the `revision` you read. `409 comment_conflict` if the comment changed since.

## DELETE /records/{record_id}/comments/{comment_id}

Delete your comment

Takes the `revision` you read as a query parameter. `409 comment_conflict` if the comment changed since.

## GET /records/{record_id}/rule-findings

List a record's rule findings

The record's open and acknowledged findings, in pages of `limit`. Needs `records.read` on the record, not `rules.read`.

## GET /records/{record_id}/rule-findings/count

Count a record's rule findings

Returns `{count}`. Needs `records.read` on the record, not `rules.read`.

## GET /records/{record_id}/rule-runs

List the rule runs that checked a record

Needs `records.read` on the record, not `rules.read`.

## GET /records/{record_id}/rules

List the rules of a record's blueprint

Needs `records.read` on the record, not `rules.read`.

## GET /records/form-assists

List a revision's form assists

The form assists of enabled extensions for the revision `blueprint_id` and `blueprint_version` name: `{"assists": [{"extension_id", "extension_name", "id", "version", "watch", "proposes"}]}`.

## POST /records/form-assist

Run a form assist

Asks an extension's form assist to propose values while a new record is entered.

## POST /records/extension-field-notes

Read extension notes on record fields

`{"record_ids", "context_id", "locale"}` (up to 100 records) asks every enabled extension that annotates fields and answers `{"records": {"<id>": [{"extension_id", "extension_name", "attributes", "files", "actions"}]}, "incomplete", "client_sources"}`. Only records you may read are answered.

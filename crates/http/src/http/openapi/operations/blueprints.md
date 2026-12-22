# Blueprints

Blueprints, their revisions, counters and record migrations, and the reusable attributes blueprints share.

## GET /blueprints

List published blueprints

Published record blueprints, without [archived](/builders/revisions/#archive-a-blueprint) ones. Add `include_drafts=true` to include drafts and `include_archived=true` to include archived blueprints. Each has `archived_at`, `null` unless archived.

## POST /blueprints

Create a blueprint

Creates a blueprint as its first draft from `{"definition": "<yaml>"}`.

## POST /blueprints/validate

Check a new blueprint

Runs every check that creating the blueprint would run, without storing it. Returns the resulting blueprint and attributes, or the same error the save would.

## GET /blueprints/catalog

List every blueprint and revision

All blueprint families and revisions, archived ones included, each with `archived_at`.

## GET /blueprints/{blueprint_id}

Read a blueprint

The blueprint's current published revision.

## GET /blueprints/{blueprint_id}/versions

List a blueprint's revisions

## POST /blueprints/{blueprint_id}/versions

Create the next draft

## POST /blueprints/{blueprint_id}/versions/validate

Check the next draft

Runs every check that creating the blueprint's next draft would run, without storing it. Returns the resulting blueprint and attributes, or the same error the save would.

## GET /blueprints/{blueprint_id}/versions/{version}

Read one revision

An exact revision, including drafts.

## POST /blueprints/{blueprint_id}/versions/{version}/publish

Publish a draft

Rules never block publication. If enabled [rules](/builders/rules/#rules-and-blueprint-revisions) do not fit the new revision, the response has `rule_warnings`: `[{rule_id, code, name, reason, message}]`, where `reason` is `attribute_missing`, `attribute_type_changed`, or `status_changed`.

It also has `reference_warnings`: `[{blueprint_id, blueprint_code, blueprint_name, attribute_code, setting, message}]`, the relationships whose [`picker_filter`](/reference/blueprint/#picker-filter) or [`target_scope`](/reference/blueprint/#target-scope) (`setting`) the new revision no longer fits.

## POST /blueprints/{blueprint_id}/archive

Archive a blueprint

Needs `blueprints.publish`. Returns the blueprint with `archived_at`. Archiving fails with `blueprint_in_use` while published blueprints relate to it or own its records.

## POST /blueprints/{blueprint_id}/restore

Restore an archived blueprint

Needs `blueprints.publish`. Returns the blueprint with `archived_at`.

## GET /blueprints/by-code/{code}

Read a blueprint by code

The current published revision. A blueprint whose records are [part of another blueprint's](/reference/blueprint/#owned-records) has `owner`: `{blueprint, attribute, back_link}`, the published owner, its `owned_records` attribute and the link back.

## GET /blueprints/by-code/{code}/versions/{version}

Read one revision by code

A blueprint whose records are [part of another blueprint's](/reference/blueprint/#owned-records) has `owner`: `{blueprint, attribute, back_link}`.

## GET /blueprints/by-code/{code}/incoming-relationships

List the blueprints that link to a blueprint

The published record blueprints whose relationships target `code`, as `{items: [{blueprint, fields}]}` sorted by code. `owned_by` is the field an [`owned_records`](/reference/blueprint/#owned-records) attribute of `code` names as its back link, else `null`.

## GET /blueprints/{blueprint_id}/migration-batches

List background migration batches

## GET /blueprints/{blueprint_id}/versions/{version}/safe-migration-impact

Preview an automatic migration

What migrating compatible records to this revision would do: `eligible_records`, `removed_attribute_codes`, `records_with_removed_values`, `removed_values`, `requires_removal_disposition`, and `blockers`: `[{kind, attribute_code}]`, the changes that keep records from migrating automatically, empty when they can.

`kind` is `record_schema_narrowed`, `value_type_changed`, `value_schema_narrowed`, `file_policy_narrowed`, `relationship_targets_narrowed`, `cardinality_narrowed`, `target_cardinality_narrowed`, `context_editable_narrowed`, `generated_changed`, `hierarchy_changed`, `balance_changed`, or `extension_type_changed`; `attribute_code` is `null` for the record schema.

## POST /blueprints/{blueprint_id}/versions/{version}/safe-migration-batches

Migrate compatible records

Starts a background batch that migrates compatible records to this revision. Needs `blueprints.publish`. It is refused with `409 blueprint_migration_not_safe` while the impact lists `blockers`. When the revision removes attributes that have values, send `{"removal_disposition": "archive"}`.

## GET /blueprints/{blueprint_id}/sequences

List a blueprint's counters

Counters of the blueprint's [generated attributes](/reference/blueprint/#counters), with `attribute_code`, `period`, `next_value`, and `updated_at`.

## POST /blueprints/{blueprint_id}/sequences/{attribute_code}/advance

Raise a counter

Takes `{"next_value": 10000, "period": "2026"}`. `period` defaults to the current one. Needs `blueprints.publish`. A lower value fails with `409 generated_sequence_not_raised`.

## GET /reusable-attributes

List reusable attributes

## POST /reusable-attributes

Create a reusable attribute

## POST /reusable-attributes/validate

Check a new reusable attribute

Runs every check that creating the reusable attribute would run, without storing it.

## POST /reusable-attributes/{definition_id}/versions

Create a reusable attribute revision

## POST /reusable-attributes/{definition_id}/versions/validate

Check a reusable attribute revision

Runs every check that creating the reusable attribute's next revision would run, without storing it.

## POST /reusable-attribute-revisions/{revision_id}/publish

Publish a reusable attribute revision

## GET /reusable-attribute-groups

List reusable attribute groups

A group lists its members as `reusable_attribute_codes` (`namespace:code`).

## POST /reusable-attribute-groups

Create a reusable attribute group

A group lists its members as `reusable_attribute_codes` (`namespace:code`). Applying a group to a record attaches each member's latest published revision.

## PATCH /reusable-attribute-groups/{group_id}

Change a reusable attribute group

The group's own `code` cannot change. Editing a group does not change records.

## DELETE /reusable-attribute-groups/{group_id}

Delete a reusable attribute group

Deleting a group does not change records.

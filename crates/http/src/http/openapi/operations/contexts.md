# Contexts and publication

Contexts, the contexts that are publication channels, and publishing records to them.

## GET /contexts

List contexts

## POST /contexts

Create a context

## GET /contexts/by-code/{code}

Read a context by code

## PUT /contexts/{context_id}

Update a context

The default context cannot be changed (`422 default_context_protected`), and a context cannot become its own descendant (`422 context_cycle`). A workspace with more than 5,000 records cannot move a context to another parent (`422 context_move_too_large`).

## DELETE /contexts/{context_id}

Delete a context

A context with descendants, values, or extension runs cannot be deleted (`422 context_in_use`).

## GET /publication-channels

List publication channels

The contexts that are channels.

## PUT /publication-channels/{context_id}

Set up a publication channel

`{"enabled": true}` makes a context a channel. Optional `required_rule_codes` (up to 32 rule codes) and `require_valid_record` set the checks publication requires; omitted fields keep their current value. Invalid or repeated codes, or codes that name no rule in the workspace, return `422 invalid_input`.

## GET /records/{record_id}/publications

Read a record's publication status

## POST /records/{record_id}/publications

Publish a record to a channel

Takes `{"context_id": "…"}`. `422 publication_checks_failed` when the channel's required checks fail.

## POST /records/publications

Read several records' publication status

`{"record_ids": [...]}` (up to 100) returns `{"items": [{"record_id", "publications"}]}`. Returns only live records you can read; other IDs are left out.

## POST /records/{record_id}/publications/unpublish

Unpublish a record from a channel

Takes `{"context_id": "…"}`. Also works after a change to the record or its context ended the approval (`withdrawn_reason` is `record_changed` or `context_changed`), so exporters take down a version they kept live. `404` when there is nothing to unpublish.

## POST /records/{record_id}/publications/publish-all

Publish a record to every channel

## GET /records/{record_id}/publications/readiness

Check a record's readiness to publish

For each enabled channel: `{context_id, context_code, ready, violations}`. Nothing is published.

## POST /blueprints/{blueprint_id}/versions/{version}/record-publications

Publish a revision's records to a channel

A revision with more than 20,000 records returns `422 bulk_publish_too_large`.

## POST /blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all

Publish a revision's records to every channel

A revision with more than 20,000 records returns `422 bulk_publish_too_large`.

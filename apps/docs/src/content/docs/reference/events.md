---
title: Event reference
description: The catalog events Attricat records for every change, their envelope, and delivery guarantees.
---

Every catalog change records an event in the same database transaction as the change and its audit record. If the change is saved, so is the event; if it fails, neither exists.

Events drive [workflows](/builders/workflows/), [rules](/builders/rules/), and [extension event handlers](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#handle-catalog-events). They are not exposed as a public feed.

## Event types

| Type | Recorded when |
| --- | --- |
| `record.created.v1` | A record is created. |
| `record.updated.v1` | A record's values, relationships, system tags, or system metadata change in a save (`PUT /v1/records/{id}`). Editing values through `POST /records/{id}/values` or `acli value` emits `attribute_value.changed.v1` instead, and a change to files or relationships alone has its own event, so to hear about every value change subscribe to those too. |
| `record.annotations_changed.v1` | An extension changes the record tags or metadata in its own namespace. |
| `record.deleted.v1` | A record is deleted. |
| `record.migrated.v1` | A record moves to a newer blueprint revision. |
| `record.published.v1` | A record is published to a channel. |
| `record.unpublished.v1` | A record's publication is withdrawn. |
| `attribute_value.changed.v1` | An attribute value is set, replaced, or removed. |
| `attribute_value.restored.v1` | A value is restored from history. |
| `relationship.changed.v1` | Relationship targets are added or removed. |
| `blueprint.created.v1` | A blueprint is created. |
| `blueprint.revision_created.v1` | A new blueprint revision is drafted. |
| `blueprint.published.v1` | A blueprint revision is published. |
| `blueprint.archived.v1` | A record blueprint is archived: it takes no new records. |
| `blueprint.restored.v1` | An archived blueprint is restored. |
| `context.created.v1`, `context.updated.v1`, `context.deleted.v1` | A context changes. |
| `export.retry_requested.v1` | An operator asks an export extension to push a record again. |
| `webhook.received.v1` | An extension's webhook endpoint keeps the payload of a request. |

Extensions publish their own types, named `plugin.<extension-id>.<name>.vN`. The `record`, `attribute_value`, `relationship`, `blueprint`, `context`, `export`, and `webhook` namespaces are reserved.

A version suffix never changes meaning. An incompatible payload gets a new `.vN` type, and consumers subscribe to the exact versions they understand.

## Envelope

| Field | Description |
| --- | --- |
| `id` | Event UUID. Use it to deduplicate. |
| `event_type` | Such as `record.updated.v1`. |
| `occurred_at` | When the change was saved. |
| `aggregate_kind`, `aggregate_id` | What changed, such as `record` and its UUID. |
| `correlation_id` | Shared by everything that came from one request or job. |
| `causation_id` | The event that directly caused this one, if any. |
| `source_kind` | `api`, `worker`, `plugin`, or `system`. |
| `source_name` | Which producer, such as a workflow (`workflow:<id>`) or extension (`extension:<extension-id>`). |
| `metadata`, `payload` | JSON objects, each up to 64 KiB. |

## Record payloads

Record and value events describe what changed, not the whole record:

```json
{
  "record_id": "7f1c…",
  "blueprint_id": "a2d4…",
  "blueprint_version": 3,
  "facts": [{
    "attribute_id": "c9e0…",
    "attribute_code": "price",
    "context_id": "00000000-0000-4000-8000-000000000001",
    "context_code": "default",
    "relationship_target_record_id": null,
    "change_kind": "set",
    "before_value": 49.0,
    "after_value": 39.0
  }]
}
```

To act on the record's current state, read it; the payload is only a description of the change.

### Which changes produce facts

`facts` contains one entry per attribute value that actually changed. A save that leaves a value as it was adds no fact for it. [Workflow triggers](/builders/workflows/#react-only-to-specific-attributes) can filter on `attribute_code` with `attributes` and on `change_kind` with `change_kinds`.

- **Scalar attributes:** `change_kind` is `set`, `replace`, or `remove`; `restore` on `attribute_value.restored.v1`. `record.created.v1` lists every initial value, including defaults and generated values, as `set`.
- **Relationship attributes:** each added or removed target is its own fact, with `change_kind` `relationship_add` or `relationship_remove`, `relationship_target_record_id` set, and the target ID as the value. A save that only changes relationships records `relationship.changed.v1`; one that also changes other values, including a `default_from` value the change fills, records `record.updated.v1`.
- **File attributes:** uploading, linking, reordering, or removing files records `attribute_value.changed.v1` with one fact for the attribute. `change_kind` is `set`, `replace`, or `remove`, and the values are the ordered lists of file IDs.
- System tag and system metadata changes are not attribute values and add no fact. Instead, `record.created.v1` and `record.updated.v1` list the system tags the save added in `tags_added` and the ones it removed in `tags_removed`. Each is left out when empty. [Workflow triggers](/builders/workflows/#react-only-to-added-or-removed-tags) can filter on them.
- **Migrations:** `record.migrated.v1` has no `facts`. Its payload names the record, its blueprint, `source_version`, `target_version`, and `migration_id`. When the migration dropped or re-pointed a relationship, `released_relationships` lists the targets the record no longer points to, as `attribute_code` and `target_record_ids` (at most 100 per relationship and 1,000 per event).

## Extension annotation changes

`record.annotations_changed.v1` is recorded when an extension, or an operator repairing its namespace, changes the system tags or metadata the extension owns on a record. Its aggregate is the record, and its payload is:

```json
{
  "record_id": "7f1c…",
  "blueprint_id": "a2d4…",
  "blueprint_version": 3,
  "extension_id": "acme.enrich",
  "revision": 4,
  "tags_added": ["reviewed"],
  "tags_removed": [],
  "metadata_keys_set": ["score"],
  "metadata_keys_removed": []
}
```

Tags and keys are the extension's local names, without the `<extension-id>:` prefix. `revision` counts the namespace's changes on that record. An operator repair that replaces a malformed namespace value also adds `replaced_namespace_value`. These changes do not record `record.updated.v1`.

## Export retry requests

`export.retry_requested.v1` is recorded once per record when someone [retries an export](/builders/extensions/#export-status). Its aggregate is the record, and its payload is:

```json
{ "record_id": "7f1c…", "extension_id": "acme.shopify", "connection": "shop-eu" }
```

`connection` is `null` for the extension's default destination. Only the extension named in `extension_id` receives it, and only if one of its handlers subscribes to the type.

## Webhook receipts

`webhook.received.v1` is recorded when an extension's component [keeps the payload of a webhook request](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#receive-webhooks), in the same transaction that stores it. Its aggregate kind is `webhook_receipt`, its source is `system` named `webhook`, and its payload is:

```json
{
  "extension_id": "acme.orders",
  "webhook": "orders",
  "endpoint": "shop-eu",
  "receipt_id": "0b9e…",
  "dedupe_key": "delivery-4711",
  "received_at": "2026-11-20T10:15:00.123Z"
}
```

`dedupe_key` is `null` when the component gave none. The payload itself isn't in the event: the handler reads it with `webhooks.receipt.get.v1` and `receipt_id` within 7 days. Only the extension named in `extension_id` receives it, and only if one of its handlers subscribes to the type.

## Delivery guarantees

- **At least once.** A consumer can receive the same event twice, for example if it crashes after doing its work but before the delivery is recorded. Make handlers idempotent, keyed on the event ID.
- **Unordered.** Events can arrive in a different order from the one they were recorded in.
- **From now on.** A new consumer starts at the current position and does not receive older events.
- **Retries.** A failed delivery is retried after 1, 2, 4, … seconds, up to 60, and becomes a dead letter after five attempts. These are the defaults; see [Background work](/reference/configuration/#background-work).

See [Monitoring](/operate/monitoring/#failed-event-deliveries) for finding and replaying dead letters.

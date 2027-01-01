# Attricat domain eventing

Attricat uses a PostgreSQL **transactional outbox** for durable internal domain
work. It is an internal, per-workspace integration mechanism—not an HTTP API,
a browser feed, or a plugin capability. Never expose `domain_events`, delivery
rows, or their payloads to a client.

## What is guaranteed

A catalog write appends its outbox event in the same SQL transaction as the
catalog mutation and its audit evidence. All three commit, or all roll back.
The database assigns each event an immutable UUID, `occurred_at`, and a
monotonically increasing `sequence`; `(workspace_id, sequence)` is useful for
storage inspection, but is **not** a delivery-order guarantee.

The dispatcher is durable and **at least once**:

- A handler can receive a duplicate, including after it has completed its own
  write but before Attricat persists the delivery acknowledgement, which it
  does for a batch of deliveries at a time (see [Dispatch](#dispatch)).
- Events can be delivered out of sequence. Different handlers, workspaces, and
  recovered leases are independent; do not infer causal ordering from arrival
  order.
- A handler registered for the first time starts at that workspace's current
  high-water mark. It receives future matching events, not historical ones.
- Exact event-type filters determine which delivery rows exist. An unsupported
  version is skipped; it is never coerced into an older payload shape.

## Dispatch

Each API process runs the dispatcher. A delivery is leased before execution, and
PostgreSQL's `FOR UPDATE SKIP LOCKED` prevents concurrent processes from
claiming the same active delivery. A lease that expires is eligible to be
claimed again. Completion and retry updates are conditional on the lease owner,
so a late worker cannot acknowledge a lease now owned by another worker.

Each poll first asks, in one statement per handler, which workspaces have an
event after the handler's watermark or a delivery it can claim now
(`workspaces_with_unread_events`, `workspaces_with_claimable_deliveries`),
and visits only those. Extension event intake and the rule and workflow
schedulers do the same (`workspaces_with_due_rule_schedules`,
`workspaces_with_due_workflow_schedules`), so an idle workspace costs no
statement per tick and a busy one is reached without first polling every idle
workspace; the extension operation sweep likewise skips workspaces with no
extension operation, schedule or connector job
(`workspaces_with_extension_operations`).
`event_deliveries_open_consumer_idx` keeps both a workspace's claim and the
claimable-delivery check from reading past another workspace's backlog.

A handler delivers several workspaces at once, at most
`EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` (4) per API process, through its own
connection pool (`DATABASE_DISPATCHER_POOL_CONNECTIONS`, 8), so the
dispatcher neither waits for nor takes the task workers' connections. Each
round gives every busy workspace one time slice, starting from a different
workspace each round. A workspace's deliveries are handed to the handler one
at a time, in claim order (when each became due, then event ID), never two at
once. A workspace yields after 64 deliveries or once it has spent 250 ms in
the round, so a workspace with a backlog of slow deliveries delays the
others by about one time slice rather than a whole batch, and as long as any
workspace has deliveries left the next round starts without waiting for
`EVENT_DISPATCHER_POLL_MILLIS`.

Within its slice a workspace claims deliveries in batches of up to
`EVENT_DISPATCHER_CLAIM_BATCH` (16): one transaction moves the watermark,
creates the new deliveries and leases the batch, and one statement
acknowledges the batch's successful deliveries after the last of them. A
failure is recorded for its retry at once. The batch is sized from the
handler's recent pace to fit the rest of the slice; deliveries the dispatcher
does not reach, because the slice ended or a quarter of the lease passed
since the claim, are released: they become pending again in the same place
and get back the attempt their claim counted. Because the acknowledgement
follows the batch, a process that stops mid-batch leaves its handled
deliveries leased, and they are delivered again once the lease runs out.

## Envelope and producer contract

The durable envelope has these fields:

| Field | Meaning |
| --- | --- |
| `id` | Immutable event UUID. Use it as the deduplication key for one consumer. |
| `sequence` | Database-assigned outbox sequence; scoped inspection/order aid only. |
| `workspace_id`, `occurred_at` | Event tenancy and timestamp. |
| `event_type` | Versioned routing contract, such as `record.updated.v1`. |
| `aggregate_kind`, `aggregate_id` | The affected aggregate's kind and UUID. |
| `correlation_id`, `causation_id` | Trace an operation and, for follow-on work, its direct triggering event. |
| `source_kind`, `source_name` | Producer identity (`api`, `worker`, `plugin`, or `system`) and stable name. |
| `metadata`, `payload` | JSON objects containing non-routing facts. Each is at most 64 KiB. |

Routing and operational facts are normalized columns, not payload JSON. Event
payloads describe the smallest useful affected facts; they are not record
snapshots or projections. In particular, record and value mutations identify
the record (and, when applicable, its blueprint), while `facts` contains
attribute/context IDs and codes, relationship target IDs, a change kind, and
before/after values. A consumer needing current state must read and authorize
that state itself.

`facts` is the audit before/after diff of the mutation, so it has one entry per
value that actually changed: an identical re-save yields no fact. Relationship
attributes produce one fact per added or removed target (`relationship_add` or
`relationship_remove`). File attribute writes (uploads, links, reorders and
removals) emit `attribute_value.changed.v1` with one fact per changed
attribute/context; its `before_value` and `after_value` are the ordered array of
file IDs, or `null` when the list is empty. Every file write archives the
previous list to value history, including appends to a many-valued attribute.
System tags and metadata are not attribute values and produce no facts.
Workflow event triggers can filter on these facts' `attribute_code` values; see
[Workflows](workflows.md#changed-attribute-filters).

`record.migrated.v1` carries no facts: its payload is `record_id`,
`blueprint_id`, `source_version`, `target_version` and `migration_id`, plus
`released_relationships` when the migration dropped or re-pointed a
relationship. Each entry has an `attribute_code` and the ascending
`target_record_ids` the record stopped pointing to, at most 100 per
relationship and 1,000 across the event (attributes in code order), and at
most 48 KiB of JSON however long the codes are, so the payload stays within
its size limit. Rule fan-out uses it
to re-evaluate `referenced_by` dependents the migration released.

Core types are constants in `api::domain_events` and currently include:

- `record.created.v1`, `record.updated.v1`, `record.deleted.v1`,
  `record.migrated.v1`, `record.published.v1`, and `record.unpublished.v1`.
  `record.created.v1` and `record.updated.v1` payloads (`RecordMutationV1`)
  carry optional `tags_added` and `tags_removed` lists of the system tags the
  write changed, omitted when empty.
  Publication payloads carry `record_id`, `context_id` (the channel),
  `published_at`, `published_by_user_id` and an optional `reason`.
  `record.published.v1` has `reason = "blueprint_bulk"` when it comes from
  publishing a blueprint revision's records, and no reason otherwise.
  `record.unpublished.v1` always has one of these reasons:
  - `manual`: a person unpublished the record from the channel.
  - `record_changed`: a record edit withdrew every publication, because the
    actor holds no `[publication].retain_on_edit_roles` role.
  - `checks_failed`: a retained edit left the record failing the channel's
    required rules or `require_valid_record`, so only that channel's
    publication was withdrawn.
  - `context_changed`: the channel context was changed or deleted.
  - `record_deleted`: the record was deleted. Emitted for every channel the
    record was ever published to, also where its approval was already withdrawn.

  `manual` can follow `record_changed` or `context_changed` for the same
  channel without a publication in between: a person took down a version an
  exporter may have kept live.

  A record edit also records its publication outcome under `publication` in
  the edit event's `metadata` and in its audit row's metadata. It is either
  `{"disposition": "withdrawn", "reason": "record_changed"}` or
  `{"disposition": "retained", "role_code": …, "withdrawn_context_ids": [...]}`,
  where `role_code` is the actor's retaining role and `withdrawn_context_ids`
  lists, in ascending order, the channels whose publication the edit withdrew
  with `checks_failed` (empty when every publication was kept).
- `record.annotations_changed.v1`, emitted when an extension (or an operator
  repair) changes one extension's annotation namespace. Its payload names the
  record, blueprint revision, `extension_id`, new `revision`, and the tags and
  metadata keys that changed, never their values.
- `attribute_value.changed.v1` and `attribute_value.restored.v1`
- `relationship.changed.v1`
- `blueprint.created.v1`, `blueprint.revision_created.v1`,
  `blueprint.published.v1`, `blueprint.archived.v1`, and
  `blueprint.restored.v1`
- `context.created.v1`, `context.updated.v1`, and `context.deleted.v1`

Core namespaces (`record`, `attribute_value`, `relationship`, `blueprint`, and
`context`) are reserved. A plugin producer must use
`plugin.<publisher>.<name>.v<version>`—for example,
`plugin.acme.score_recomputed.v1`. Every dot-separated identifier must be
lowercase ASCII letters, digits, `_`, or `-`; routing fields are non-blank and
at most 128 bytes. Core event types are closed: do not invent a core-looking
name.

A payload change is a new contract. Keep an existing version immutable and emit
a new `.vN` event type for an incompatible change. Consumers must explicitly
filter the exact versions they understand and ignore other versions.

Use one correlation ID for the request or job that initiated a change. An
initial event normally has no `causation_id`. A worker event retains the
triggering event's `correlation_id` and sets `causation_id` to the triggering
event ID. Do not repurpose either ID as a record ID or an arbitrary request
label.

The `EventPublisher::enqueue_event` boundary accepts a `NewDomainEvent` and the
**caller-owned SQL transaction**. It appends to the outbox; it does not publish
to a broker. This boundary intentionally leaves room for a future RabbitMQ (or
other) transport adapter without making broker availability part of a catalog
write transaction. There is no RabbitMQ configuration or outbound webhook
transport today. Inbound webhooks enter the outbox the same way: an extension's
webhook endpoint enqueues `webhook.received.v1` in the transaction that stores
the payload; see
[Inbound webhooks](extensions.md#inbound-webhooks-attricathost-12).

## Backend handler author guide

A handler implements `api::event_dispatcher::EventHandler` and is installed in
an `EventHandlerRegistry`. Its `name()` is a durable consumer identity, so make
it stable across deploys (for example, `acme.search_index`). Renaming it creates
a new consumer at the current watermark and does not migrate its old delivery
history. Handler names must be unique in the registry and use the database's lowercase
dotted consumer-identifier format. Event `source_name` is broader: it accepts
letter-led names containing letters, digits, `.`, `_`, `:`, or `-` (for example,
`extension:attricat-extension-example`).

`event_types()` returns an exact, non-empty list of supported version strings.
Do not subscribe broadly and inspect an unknown payload in `handle`; register
the version deliberately. The handler receives a typed `DomainEvent` and an
`EventHandlerCommandContext`:

```rust
impl EventHandler for SearchIndexHandler {
    fn name(&self) -> &'static str { "acme.search_index" }

    fn event_types(&self) -> &'static [&'static str] {
        &["record.updated.v1", "record.deleted.v1"]
    }

    async fn handle(
        &self,
        event: DomainEvent,
        context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Treat event.id as a durable idempotency key before making a side effect.
        // Use context.repository() for catalog writes so worker provenance,
        // correlation_id, and causation_id are derived from `event`.
        Ok(())
    }
}
```

Make all effects idempotent with a durable key such as `(handler name, event.id)`
or an equivalent unique upsert in the downstream system. In-memory deduplication
is insufficient across restarts and lease recovery. Return an error for a
retryable failure; do not acknowledge work by swallowing it. A handler may be
called again after success, and it must be safe when its external side effect
already happened.

Prevent feedback loops. If a handler writes catalog state, its derived event is
`source_kind = "worker"` and its `source_name` is the handler name. Ignore an
event with that source when processing it would recursively produce the same
work. Apply a more specific provenance/causation guard as needed, but never
assume delivery order alone breaks a loop. Every event a handler causes,
including those of extensions, keeps the triggering event's
`workflow_causal_depth`, so a loop that passes through a workflow stops at the
workflow depth limit. A loop between handlers alone has no such limit.

## Retry, dead letters, and retention

A failed attempt is recorded with an error and `failed_at`. The dispatcher uses
bounded exponential delay: by default 1 second, 2 seconds, 4 seconds, and so
on, capped at 60 seconds. The claim itself counts as an attempt. At the default
fifth failed attempt the delivery becomes `dead_letter`; its immutable
`domain_events` row is unchanged. Replaying a dead letter sets that delivery to
`pending` immediately, clears its failure/lease diagnostics, and **does not**
reset `attempts`. It can therefore become a dead letter again on its next
failure.

The [retention sweep](configuration.md) deletes events older than
`DOMAIN_EVENT_RETENTION_DAYS` once every consumer has passed them and all their
deliveries completed. An event with a dead-lettered delivery is kept until that
delivery is replayed and completes, so unattended dead letters accumulate. Do
not manually delete `domain_events`, `event_consumers`, or `event_deliveries`:
their foreign keys and consumer watermarks are part of the delivery contract.

Before purging an unpublication, the sweep saves the latest withdrawal per
record and channel in `withdrawal_recovery`. A separate row with no channel
tracks deletion for unscoped exports. These rows keep only identifiers,
sequence, time and cause, not the event payload or actor. They survive until
replaced, the record is physically removed, or the catalog is reset. Only the
withdrawn feed uses them; they cannot replay events for other consumers.

## Operator runbook

The dispatcher emits Prometheus metrics on the normal `/metrics` endpoint
(`data_health.read`):

- `attricat_event_deliveries_total{outcome="claimed|completed|retry|dead_letter"}`
  counts lifecycle outcomes.
- `attricat_event_delivery_queue_depth{workspace_id,consumer,status="pending|leased|completed|dead_letter"}`
  is refreshed every 5 seconds by one dispatcher handler loop per API process,
  for each active workspace. For every consumer with deliveries in a workspace
  all four statuses are reported; a status with no deliveries is set to `0`, so
  a drained queue does not keep its last non-zero depth. This is the only
  metric with a workspace label.

Alert on a growing `pending` queue, a lease that does not recover after the
lease period, or new/increasing dead letters. A consumer with no deliveries in
a workspace reports no series there, so use the dead-letter endpoint for a
definitive operator list.

1. Check API logs for `event delivery claimed`, handler failures, or dispatcher
   poll errors. Record the handler name, event ID, attempt count, and error.
2. Inspect terminal failures with a bearer token that has `data_health.read`:

   ```sh
   acli --token "$ATTRICAT_TOKEN" event dead-letters
   # Equivalent HTTP: GET /event-deliveries/dead-letters
   ```

   The JSON array includes `consumer_id`, `event_id`, `consumer_name`,
   `event_type`, `attempts`, `failed_at`, and `last_error`.
3. Fix the handler, dependency, or data condition first. Verify that retrying is
   idempotent and will not recreate an external side effect.
4. Replay one terminal delivery with a token authorized for `roles.manage`:

   ```sh
   acli --token "$ATTRICAT_TOKEN" event replay <consumer-id> <event-id>
   # Equivalent HTTP: POST /event-deliveries/{consumer_id}/{event_id}/replay
   ```

   Success returns `{"consumer_id":"…","event_id":"…","status":"pending"}`.
   A non-dead-letter, wrong-workspace, or unknown pair returns `404`; replay is
   not a general event republishing facility.
5. Watch the metrics and logs for a subsequent claim/completion. If it fails
   again, preserve the diagnostic and remediate rather than repeatedly replaying.

Tune only these positive-integer API-process environment variables:
`EVENT_DISPATCHER_LEASE_SECONDS` (default `30`),
`EVENT_DISPATCHER_RETRY_INITIAL_SECONDS` (`1`),
`EVENT_DISPATCHER_RETRY_MAX_SECONDS` (`60`),
`EVENT_DISPATCHER_MAX_ATTEMPTS` (`5`),
`EVENT_DISPATCHER_POLL_MILLIS` (`250`),
`EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` (`4`, at most 64), and
`EVENT_DISPATCHER_CLAIM_BATCH` (`16`, at most 64), plus the dispatcher pool
size `DATABASE_DISPATCHER_POOL_CONNECTIONS` (`8`). Invalid, zero, or
out-of-range values prevent API startup. A shorter lease can increase
duplicate execution; a higher attempt limit delays dead-letter visibility.

## Client boundary

The outbox never reaches the browser. Extension frames talk to the host only
through the client broker (see [Client API](extensions.md#client-api)), which
carries record IDs and bounded requests, never domain-event envelopes,
payloads, or authorization decisions.

## Workflow consumer

`attricat.workflows` is an internal consumer of the supported record v1 events. Its delivery handler is intentionally limited to durable workflow-run fan-out; independent workflow-run leases perform mutations. Delivery and worker attempts are at-least-once and unordered, but each run/action key, record mutation, audit record, and emitted outbox event commit in one transaction, so lease reclaim cannot duplicate effects. Workflow emitted events retain correlation/direct causation and persisted root/depth lineage, use `workflow:<id>` as source, and are not fed back into workflows by default (depth is capped at 8). Disabling cancels queued and leased runs; diagnostics expose no domain-event payloads.

Fan-out and each action hold the workflow's lifecycle row `FOR SHARE`, so runs of one workflow and new fan-outs for it do not wait for each other. Enabling and disabling lock it `FOR UPDATE`: they wait for running actions, and actions and fan-outs that start later wait for them and then see the new state. An action takes the lifecycle before its run and before the outbox boundary its record write needs; enabling likewise locks the lifecycle before the boundary.

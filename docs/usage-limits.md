# Workspace usage and limits

Every workspace counts its records and its stored file bytes. A deployment
that serves several organizations from one installation can give each
workspace a limit through the [operator API](api.md#operator-api). A limit
that is not set is unlimited, which is the default, so a self-hosted
deployment that never sets one behaves exactly as it would without this
feature: nothing is warned about and nothing is refused.

The code is in `crates/repository/src/repository/usage.rs`; the maintenance
loop is `crates/workers/src/usage_maintenance.rs`.

## What counts

A **record** counts while it is live and is a catalog record of its own:

- Records that are part of another record, through an
  [`owned_records`](blueprints.md) attribute of a published blueprint, such as
  an order's lines, do not count. Ownership is decided by blueprint: a
  blueprint that the latest published revision of any record blueprint owns
  is owned.
- Records of a blueprint revision that declares [`movements`](movements.md),
  such as goods receipt lines, do not count. The stock items those movements
  create do.
- [Sample data](solution-pack-sample-data.md), recognized by the
  `attricat.sample` system tag, does not count. Clients can remove the tag but
  never add it, so removing it to keep a sample record as real data makes it
  count.
- Deleted records do not count. History and revisions never count.

**File storage** is the bytes of every stored original and its variants
(previews and extracted text). A deleted file keeps counting until the file
worker purges its stored objects, when `files.purged_at` is set. A file
the malware scan finds infected loses its objects at once and stops counting
the same way; one still waiting for its scan counts. Avatars count like any
other file.

Upgrading a record to a revision, publishing a blueprint and resetting the
catalog can change which records count; each keeps the count right, see
below.

## How it is counted

Counting 250,000 records for every created record would be too slow, and a
single counter row updated by every write would serialize all writers of a
workspace and invert the repository's lock order. Instead:

- Every transaction that creates, deletes or reclassifies a counted record,
  or stores or removes file bytes, upserts its own row in
  `workspace_usage_changes`, keyed by the workspace and the transaction ID.
  Writers never wait for each other, and a rolled-back transaction leaves no
  change behind.
- `workspace_usage` holds the folded total. Reading usage adds the pending
  changes to it, so a read always sees every committed change.
- The maintenance loop runs every minute. For each workspace it locks the
  usage row (skipping one another node is handling), folds the pending
  changes into the total, and every six hours, or when a blueprint was
  published since the last recount, recounts both meters from the data in one
  statement. The recount deletes the pending changes in the same statement,
  so a change committed concurrently is either in the snapshot or kept for
  the next fold, never both. Startup and workspace creation recount too.
- Publishing a blueprint and resetting the catalog recount at once, because
  they change which blueprints are owned.

`records_usage_idx` and `files_unpurged_bytes_idx` keep the recount to index
scans.

## Limits and the grace period

`PUT /operator/workspaces/{id}/usage-limits` sets `record_limit` and
`file_bytes_limit`. A missing or `null` limit is unlimited; `0` refuses every
new counted record or upload. Each change is audited as
`workspace.usage_limits.update` with `metadata.actor` `operator`; repeating the
same limits changes nothing. Attricat never changes a limit on its own.

The first time usage goes over a limit, Attricat records when
(`exceeded_at`). For the next 30 days the workspace may use 10% more than the
limit, rounded down. After that the limit itself applies. The grace period
starts once: going back under the limit does not restart it, so a workspace
that goes over again later has no new allowance. Changing that limit through
the operator API starts it afresh.

| State | Meaning |
| --- | --- |
| `ok` | No limit, or below 80% of it. |
| `warning` | At least 80% of the limit. |
| `over_limit` | Over the limit but within the allowance. |
| `blocked` | One more record, or another byte, would exceed the allowance. |

Concurrent creations each check the usage they can see, so a burst of
parallel writers can together end a few records past the allowance. The count
itself stays exact.

## What is refused

When the allowance is used up, creating a counted record fails with
`409 record_limit_reached` (`details`: `used`, `limit`, `allowed`,
`grace_ends_at`), on every path that creates one: the record form and API,
record batches, duplication, solution-pack application, extension intents
and imports, and agents. All of them go through
`create_record_in_transaction`, which checks the limit. Workflow actions only
change existing records, so like other edits they are never refused. Owned
records, movement lines and sample data are not counted and so are never
refused.

When file storage is used up, uploads fail with
`409 file_storage_limit_reached` (`details`: `used_bytes`, `limit_bytes`,
`allowed_bytes`, `upload_bytes`, `grace_ends_at`). Upload intents are refused
before anything is stored; finishing an upload checks again.

Nothing else is refused. Editing, exporting, reading and deleting work at any
usage. When an edit to an existing record, such as posting a goods receipt,
creates the stock items its movements need, those records count but are not
refused, because the edit must not fail. Preview variants of an accepted
upload are stored even past the limit.

## Warnings

Members with `usage.read` (owners and admins by default) receive a
`workspace.usage_limit` [notification](notifications.md) when a meter reaches
80% and again at 100% of its limit, once each. The `data` holds `meter`
(`records` or `files`), `percent`, `used` and `limit`. Falling back under a
threshold re-arms it, and changing a limit resets both. The web app also
shows them a banner while a meter is at a warning or worse, which they can
close until the situation gets worse.

## Reading usage

`GET /workspace/usage` (`usage.read`) and the `usage` field of every
operator workspace response return:

```json
{
  "records": {"used": 8123, "limit": 10000, "allowed": 11000, "state": "warning",
              "exceeded_at": null, "grace_ends_at": null},
  "files": {"used": 52428800, "limit": null, "allowed": null, "state": "ok",
            "exceeded_at": null, "grace_ends_at": null},
  "reconciled_at": "2026-12-18T06:00:00Z"
}
```

File amounts are bytes. `allowed` is what may be used right now: the limit
plus the grace allowance, or the limit alone once the grace period has
ended. The web app shows the same under **Manage → Workspace management →
Usage**.

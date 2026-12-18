# Workspace exports

A workspace export is one ZIP archive with everything a workspace stores:
every blueprint revision, every record with all its values in every context,
relationships, comments, value history and status changes, saved views,
contexts and publication state, members, roles, teams, rules, workflows,
translations, and the original of every stored file. It is how a workspace
owner takes their data out, and how a deployment hands a customer their data
after cancellation, also while the workspace is suspended.

The archive describes itself: its `README.md` explains the layout and the
record format, and `manifest.json` lists what it holds. The README shipped in
every archive is
[`crates/repository/src/repository/workspace_exports/README.md`](../crates/repository/src/repository/workspace_exports/README.md).

## Who can export

| Who | How |
| --- | --- |
| Workspace owners, and personal API tokens with `workspace.manage` | **Workspace management → Export** in the web app, or `/workspace/exports` in the [API](api.md#workspace-exports). |
| The deployment operator | `/operator/workspaces/{id}/exports` in the [operator API](api.md#exporting-a-workspace), for any workspace, suspended or not. |

Suspension still refuses every member, owners included: while a workspace is
suspended only the operator can start or download an export. An export is
refused once the workspace's deletion has been requested
(`409 workspace_deletion_in_progress`), and an export still running then is
stopped.

Starting and downloading are recorded in the workspace's audit log as
`workspace.export.start` and `workspace.export.download`; the operator's carry
`metadata.actor: "operator"`. Each download request is recorded, including
the range requests that resume a broken download.

## Lifecycle

`POST` starts an export and returns it with `202`. Only one export of a
workspace runs at a time: asking again while one is `queued` or `running`
returns that one with `200`. An export moves through:

| Status | Meaning |
| --- | --- |
| `queued` | Waiting for a worker. |
| `running` | Being written; `records_done`, `files_done` and `bytes_written` grow. |
| `ready` | Downloadable until `expires_at`. `byte_size` is the archive's size. |
| `failed` | Stopped; `failure_code` says why. Start a new one. |
| `expired` | Its retention ended and the archive was deleted. |

Archives are kept for `WORKSPACE_EXPORT_RETENTION_DAYS` days after they were
written (default 7, at most 90; see [configuration](configuration.md#data-retention)).
The maintenance worker deletes them afterwards, and from `expires_at` on a
download returns `409 workspace_export_not_ready` with `details.status:
"expired"`. The export stays listed. A download of an export that is not
ready returns the same error with its status. Downloads support `Range`, so a
large archive can be fetched in pieces or resumed.

## How it is written

The export is a task (`workspace_export.v1`) on the shared task queue, so it
survives restarts and worker crashes, retries with backoff, and runs on any API
process. Unlike every other task kind it also runs while its workspace is
suspended, so the operator can hand over the data of a suspended workspace; it
stops once deletion is requested.

The archive is streamed to object storage as a multipart upload. The writer
fills a part in memory (16 MiB by default, larger for very large workspaces so
that the archive stays within S3's 10,000 parts), uploads it, and in the same
database transaction, fenced by the task's lease, saves the part's entity tag,
the ZIP entries it completed and the writer's position: the section, the last
row written, and the offset into the file being copied. A worker that stops
loses only what it wrote after its last part, and the next run rebuilds that
from the saved position. Memory stays at about one part plus one page of rows
or one chunk of a file, whatever the workspace's size. A long export hands
its worker back every few minutes, so other work of the deployment keeps
running.

The ZIP is written for streaming: every entry has a data descriptor, text is
deflated and binary files are stored as they are, and ZIP64 records appear only
where sizes or offsets need them (entries over 4 GB, archives over 4 GiB, more
than 65,535 entries). Any current unzip tool reads it.

Records are read in pages of a few hundred in short transactions, so an export
locks nothing, blocks no edit, and creates no records: it does not count
toward any record limit. Because people may keep working while it runs, an
export of an active workspace is not a point-in-time snapshot. An export of a
workspace that stayed suspended for its whole run is, and its manifest says so
(`suspended_throughout: true`).

## What it contains

Only data of the exported workspace goes in: every query is filtered by the
workspace, records deleted to the trash are left out along with their
comments, history and publications, and files are included only when a current
or earlier record value refers to them. Files still being checked for malware,
found infected, or deleted are left out; a file whose stored content cannot be
read is listed in the manifest's `missing_files` and the export continues.

Built-in roles appear in `workspace/roles.jsonl` because members' grants refer
to them. Secrets are never exported: no passwords, tokens, extension secrets
or identity provider credentials. Audit events, notifications, agent
conversations, extension installations and their storage are not part of the
export.

## Bringing it back

Each blueprint's records are also written as CSV in the format the
[CSV import](../apps/docs/src/content/docs/guides/csv-import-export.md) reads,
in files of at most 5,000 records. Into an empty workspace: create the contexts,
publish the blueprints from their YAML definitions, then import the CSV files,
relationship targets first. That brings back current attribute values.

There is no import of a whole archive. Files, comments, history, publication
state, saved views, members and the original record IDs are not imported;
they are in the archive in open formats for reference and for other systems.
A blueprint without a published revision gets no CSV file; it is listed under
`csv_skipped` in the manifest and its records are still in `records/`.

## Operating notes

- Archives live under `workspace-exports/<workspace id>/` in the deployment's
  bucket, and workspace deletion removes them with the workspace's other
  objects.
- The maintenance sweep also aborts the multipart uploads of failed exports.
  A bucket lifecycle rule that aborts incomplete multipart uploads after a few
  days is still worth having as a backstop for uploads a crash left behind.
- Metrics: `attricat_task_*` with `kind="workspace_export.v1"`,
  `attricat_object_store_operations_total{operation="multipart"}` and
  `attricat_workspace_export_expiries_total`.

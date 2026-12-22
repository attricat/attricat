# Extension runs and exports

The work extensions do: operations and their runs, schedules, connector jobs, credential connections, and export status.

## POST /extensions/{extension_id}/operations

Start an operation

`{"operation_id", "input", "idempotency_key", "source_reference"?, "destination_reference"?}`. Returns the run's `id`.

## GET /extension-operation-runs

List operation runs

## GET /extension-operation-runs/{run_id}

Read an operation run

## GET /extension-operation-runs/{run_id}/artifacts

List an operation run's outputs

## GET /extension-operation-runs/{run_id}/artifacts/{artifact_id}/download

Download an operation run's output

## GET /extension-operation-runs/{run_id}/deliveries

List an operation run's deliveries

## POST /extension-operation-runs/{run_id}/cancel

Cancel an operation run

## POST /extension-operation-runs/{run_id}/replay

Replay an operation run

## POST /extensions/{extension_id}/operation-schedules

Schedule an operation

## GET /extension-operation-schedules

List operation schedules

## PATCH /extension-operation-schedules/{schedule_id}

Change an operation schedule

## POST /extensions/{extension_id}/{contribution_id}/operations

Start an operation on selected records

Starts an interactive operation from an action or dialog on the selected records: `{"release_id", "operation_id", "input", "idempotency_key", "input_file_id"?, "selection": {"blueprint_id", "blueprint_version", "context_id", "record_ids"}}`. Returns `run_id`.

A retried identical request returns the same `run_id`; reusing the key with different input or selection returns `409 idempotency_key_reused`.

## GET /extension-runs

List your interactive runs

Your recent interactive runs, optionally for one `extension_id`.

## GET /extension-runs/{run_id}

Read an interactive run

One interactive run with its outputs. You see your own runs; `extensions.manage` holders see every run. Add `scope=own` to see only your own.

## POST /extension-runs/{run_id}/cancel

Cancel an interactive run

Cancels a run that has not finished; `409` once it can no longer be cancelled. Its initiator can always cancel it, even after losing access to a selected record. An optional `extension_id` refuses another extension's run.

## GET /extension-runs/{run_id}/artifacts/{artifact_id}/download

Download an interactive run's output

An output of a completed run. Takes `scope=own` like the run.

## GET /extension-failures/runs

List failed runs

Dead-lettered runs, runs waiting to retry, and completed runs with failed records, newest first, 50 a page. `extension_id` lists one extension's instead of every installed extension's. Each item's `state` is `failed`, `retrying` or `completed_with_failures`. Needs `extensions.read` and a workspace-wide `records.read` grant.

## GET /extension-failures/deliveries

List failed event deliveries

The event deliveries handlers rejected or gave up on, newest first, 50 a page. `extension_id` lists one extension's instead of every installed extension's. Needs `extensions.read` and a workspace-wide `records.read` grant.

## GET /blueprints/{blueprint_id}/connector-jobs

List a blueprint's connector jobs

## POST /blueprint-connector-jobs/{job_id}/run

Run a connector job

Takes `{"idempotency_key": "…"}`.

## POST /blueprint-connector-jobs/{job_id}/resync

Export an export job's records again

Exports again every published record of an export job: `{"idempotency_key": "…"}`, plus either `record_ids` (only those records) or `status` (only records with that export status on the job's connection; more than 10,000 such records is a `422`, so resync the whole job instead). Returns `{"run_ids": [...]}`.

## GET /export-status

Count export statuses

Export status counts per extension, connection, and status, with the enabled export destinations. Needs `data_health.read`.

## GET /extensions/{extension_id}/export-status

Read an extension's export status

Status counts per connection and status, a page of export mappings in `items` (narrowed by `connection` and `status`; `limit` up to 100), and the 20 most recent rejected or exhausted event deliveries (`handler_failures`); counts and failures come only with the first page. It names records across the workspace, so it also needs a workspace-wide `records.read` grant.

## POST /extensions/{extension_id}/export-status/retry

Retry exports

`{"connection"?, "record_ids"?, "status"?, "run"?, "idempotency_key"?}`, with record IDs, a status, or both: sets up to 1,000 matching records back to `pending` and sends the extension `export.retry_requested.v1` for each.

Records chosen by ID alone that were never exported start as `pending` when one of the extension's export jobs covers their blueprint and connection, or the extension handles retry requests itself. Deleted records and withdrawn mappings are never selected, and `"status": "withdrawn"` is refused: publish the record again instead.

With `"run": true`, it also resyncs just those records on the extension's export jobs for that connection. With `idempotency_key` (1–40 ASCII bytes) the same request sent again retries nothing twice: it finds the records it retried and the runs it started, and starts a run only for a job that could not start before.

Returns `{"record_ids", "run_ids", "job_errors"}`. A job that cannot resync is listed in `job_errors` as `{"job_id", "code", "message", "details"}` and does not fail the retry: `code` is `export_job_resync_failed` (with `job_id` and `job_code` in `details`) unless the cause has a more specific error code, which keeps its own details plus those two.

Needs a workspace-wide `records.read` grant too; an extension that is not installed with `exports.mappings` is a `404`, and a disabled one a `422`.

## POST /extensions/{extension_id}/exports/{export_id}/preview

Preview a record's export

`{"record_id", "connection"?}`: the payload the destination's preview command builds for one record, conventionally `{"payload", "issues"}`. Nothing is pushed. Needs `records.write`, like other extension commands, and `records.read` across the whole workspace; `connection` must be a connection of the export's kind.

## GET /extensions/{extension_id}/connections

List an extension's connections

Responses never contain secrets or tokens, only whether they are stored.

## POST /extensions/{extension_id}/connections

Create a connection

`{"connection", "kind", "display_name", "grant_type", "token_url", "device_authorization_url"?, "authorization_url"?, "client_id", "scope"?, "parameters"?, "client_secret"?, "refresh_token"?}`. Responses never contain secrets or tokens, only whether they are stored. A name in use returns `409 code_taken` with `details.resource` `connection`.

## PATCH /extensions/{extension_id}/connections/{connection}

Change a connection

Changes `display_name`, `token_url`, `device_authorization_url`, `authorization_url`, `scope` (an empty string clears it), or `parameters`, or replaces `client_secret` or `refresh_token`.

Moving `token_url` or `device_authorization_url` to another host needs `client_secret` again and drops the stored tokens, so the connection waits for authorization unless a `refresh_token` is sent too.

## DELETE /extensions/{extension_id}/connections/{connection}

Delete a connection

Deletes the connection with its credentials. Its export mappings stay, so a connection re-created under the same name keeps the destination's external IDs.

## POST /extensions/{extension_id}/connections/{connection}/device-authorization

Start a device authorization

Starts the device authorization grant; the response holds the user code and verification URL. An active connection keeps working while a new authorization is pending.

## POST /extensions/{extension_id}/connections/{connection}/device-authorization/poll

Complete a device authorization

Completes the grant once the user has approved.

## POST /extensions/{extension_id}/connections/{connection}/authorization-code

Exchange an authorization code

Takes `{"code", "redirect_uri", "code_verifier"?}`.

## POST /extensions/{extension_id}/connections/{connection}/authorization

Start a browser authorization

Starts a browser authorization of an authorization-code connection. Returns `{"authorization_url"}`; the provider sends the browser back to `/public/extension-oauth/callback`. Needs a browser session, not an API token.

## POST /extensions/{extension_id}/connections/{connection}/test

Test a connection

Gets an access token to check the connection.

# Rules

Rules that check records, their runs and their findings. `GET` rule, run, and finding routes need `rules.read`; the other rule routes need `rules.manage`.

## GET /rules

List rules

One item per rule, optionally narrowed by `blueprint_id`. Each item has the current revision's `id`, `blueprint_id`, `context_id`, `code`, `name`, `version`, `definition`, `definition_hash`, `compiled_plan`, `enabled`, `created_at` and `updated_at`, the counts `open_findings` and `acknowledged_findings`, and `not_applicable`: `[{blueprint_version, reason, message}]`, the revisions the rule skips among the latest published revision and the revisions that have live records.

## POST /rules

Create a rule

`{"blueprint_id": "…", "context_id": null, "definition": "<yaml>"}`. Creates a disabled rule at revision 1. The definition is checked against the blueprint's latest published revision.

## POST /rules/validate

Check a rule

Takes the same body as creating a rule and checks it without saving it.

## GET /rules/{rule_id}

Read a rule

One rule, in the same shape as the list.

## PUT /rules/{rule_id}

Save a rule revision

`{"definition": "<yaml>", "expected_version": 3, "accept_existing_violations": false}`. Saves a new current revision. With `expected_version`, the save fails with `stale_rule` if another revision became current. Saving a definition identical to the current revision fails with `409 rule_revision_unchanged`.

## GET /rules/{rule_id}/versions

List a rule's revisions

The changelog, newest first: `{rule_id, version, name, definition, definition_hash, created_by_user_id, created_at}`.

## GET /rules/{rule_id}/versions/{version}

Read one rule revision

## POST /rules/{rule_id}/enable

Enable a rule

Accepts an optional `{"accept_existing_violations": true}` for an enforcing rule whose dry run found violations. Enabling an enforcing rule needs a completed full dry run of that definition first (`409 rule_dry_run_required`).

## POST /rules/{rule_id}/disable

Disable a rule

## POST /rules/{rule_id}/run-now

Run a rule

`{"record_id": null, "dry_run": false, "idempotency_key": "…"}`. A normal run needs the rule enabled. A dry run may add `"definition": "<yaml>"` to check a definition that is not saved yet; otherwise it checks the current revision. Returns the run's `id`.

## GET /rule-runs

List rule runs

A run has the `definition_hash` it checked and `candidates_skipped`, the records it skipped because the rule does not fit their blueprint revision. Its `truncated` is `true` when it stopped at its record limit before checking every record.

Narrow by `rule_id` and `record_id`. `scope=all_records` keeps runs over every record and `scope=record` runs that checked one record.

## GET /rule-runs/{run_id}

Read a rule run

A dry run adds `dry_run_failures`: the first 50 records it would flag, each with `record_id`, `message` and `evidence`.

## POST /rule-runs/{run_id}/replay

Replay a failed rule run

Replays a dead letter.

## GET /rule-findings

List rule findings

`unresolved=true` leaves out resolved findings. Narrow by `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity` (`info`, `warning`, `error`, `critical`) and `state` (`open`, `acknowledged`, `resolved`).

## GET /rule-findings/count

Count rule findings

`{count}` of the findings the list's filters match: `record_id`, `rule_id`, `blueprint_id`, `context_id`, `severity`, and `state`. Without `state` it counts open and acknowledged findings; `unresolved=false` counts every state.

## POST /rule-findings/{finding_id}/acknowledge

Acknowledge a finding

## POST /rule-findings/acknowledge

Acknowledge many findings

Body `{finding_ids}` (1 to 5,000) or `{matching: {record_id, rule_id, blueprint_id, context_id, severity}}`, which acknowledges up to 5,000 open findings that match. Returns `{acknowledged}`.

## POST /rule-findings/recheck

Check a record against its rules again

Re-checks one record against every enabled rule of its blueprint. Body `{record_id, idempotency_key}`; returns `{run_ids}`. Pass `record_id` to `GET /rule-runs` or `GET /rule-findings` to follow one record.

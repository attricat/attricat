# Workflows

Workflows, their revisions and their runs.

## GET /workflows

List workflows

## POST /workflows

Create a workflow

Creates the workflow's first draft.

## POST /workflows/validate

Check a workflow

Validates workflow YAML without saving it.

## GET /workflows/{workflow_id}

Read a workflow

## GET /workflows/{workflow_id}/versions

List a workflow's revisions

## POST /workflows/{workflow_id}/versions

Create the next workflow draft

## GET /workflows/{workflow_id}/versions/{version}

Read one workflow revision

## POST /workflows/{workflow_id}/versions/{version}/publish

Publish a workflow revision

## POST /workflows/{workflow_id}/versions/{version}/enable

Enable a workflow revision

Enables an exact published revision.

## POST /workflows/{workflow_id}/disable

Disable a workflow

## POST /workflows/{workflow_id}/run-now

Run a workflow

A manual run needs an enabled revision (`422 workflow_not_enabled`).

## GET /workflow-runs

List workflow runs

Run history. `workflow_id` limits it to one workflow.

## GET /workflow-runs/summary

Summarize workflow runs

Each workflow's `dead_letters`, `latest_status` and `latest_created_at`, counted over all its runs.

## GET /workflow-runs/{run_id}/targets

List a run's per-record outcomes

Per-record outcomes of a `referencing_records_update` action.

## POST /workflow-runs/{run_id}/replay

Replay a failed workflow run

Replays a dead letter.

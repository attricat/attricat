# Solution packs

Inspect, plan, apply, check and undo [solution packs](/builders/solution-packs/). These routes need `solution_packs.manage`. Installing, applying and undoing are refused with `403 disabled_in_demo` in a [demo workspace](/reference/api/#demo-workspaces).

## GET /solution-packs/catalog

List the packs the registry offers

With the version this server would install (or `null`), their prerequisites and whether each is installed, and `has_icon`. `503 solution_pack_registry_unavailable` when the registry cannot be read.

## GET /solution-packs/catalog/{pack_id}/icon

Read a pack's icon

`404` when the pack is not listed or names no icon; `503 solution_pack_registry_unavailable` when the registry cannot be read.

## GET /solution-packs/installs

List installs

Started installs, newest first.

## POST /solution-packs/installs

Plan a registry pack's install

Plans a registry pack and the prerequisites it still needs for review, without changing the workspace. Body `{"pack_id", "prefixes"?: {pack_id: prefix}, "include_sample_data"?: bool}`; returns the install in state `review` and the first pack's `plan_id`.

## GET /solution-packs/installs/{install_id}

Read an install

Its `state` (`review`, `queued`, `running`, `completed`, `failed`), diagnostic, and each pack's `state`, `plan_id`, `application_id` and step progress.

## POST /solution-packs/installs/{install_id}/start

Start an install

Queues a reviewed or stopped install. Starting accepts the plans shown so far. One install runs per workspace (`409 solution_pack_install_active`).

## POST /solution-packs/inspect

Inspect a pack archive

Inspects an uploaded `application/zstd` archive without applying it.

## POST /solution-packs/plans

Plan a pack archive

`?prefix=…&blueprint_publication=draft|publish[&include_sample_data=true]`. The body is the `application/zstd` archive, or `multipart/form-data` with an `archive` part and `blueprint_map` (`{key, code}`), `asset_map` (`{key, id}`), and `context_map` (`{key, code}`) parts that map the pack's keys to existing resources.

## GET /solution-packs/plans/{plan_id}

Read a plan

## POST /solution-packs/plans/{plan_id}/apply

Apply a plan

Starts or resumes the plan's application.

## GET /solution-packs/applications

List applications

Application history.

## GET /solution-packs/applications/{application_id}

Read an application

With its ordered step results.

## POST /solution-packs/applications/{application_id}/abandon

Abandon an unfinished application

Permanently stops an unfinished application. What it already created stays.

## GET /solution-packs/applications/{application_id}/undo

Preview an undo

The packs removed and kept, the resources removed (`changed` when edited since), record counts, extensions that stay, `blockers`, and a `fingerprint`. `include_prerequisites` chooses whether prerequisites are removed too.

## POST /solution-packs/applications/{application_id}/undo

Undo an application

Takes `{"fingerprint", "include_prerequisites"?}` from the preview. `409 solution_pack_undo_changed` when the preview no longer matches, `409 solution_pack_undo_blocked` with `details.blockers` while work outside the pack uses it, `409 solution_pack_already_undone`.

## GET /solution-packs/applications/{application_id}/checks

List an application's check runs

## POST /solution-packs/applications/{application_id}/checks

Run an application's checks

Runs the application's checks against the workspace as it is now. Check runs change nothing.

## GET /solution-packs/applications/{application_id}/checks/{run_id}

Read a check run

## GET /presentation-assets

List presentation assets

`limit` is 1–100. Assets come from solution packs; none can be created, changed or deleted here.

## GET /presentation-assets/{asset_id}

Read a presentation asset

## GET /presentation-assets/{asset_id}/content

Download a presentation asset

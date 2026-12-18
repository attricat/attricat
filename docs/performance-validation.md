# Performance validation

## Rust compile-time benchmark

Use the isolated API compile benchmark to compare crate-boundary changes without
invalidating the normal development target directory:

```sh
scripts/benchmark-api-compile.sh all
# Reuse retained artifacts for a warm-only sample:
scripts/benchmark-api-compile.sh warm
```

It measures clean and warm `cargo check -p api --all-targets` runs plus
representative domain, repository, HTTP, and extension-runtime edit/recheck
samples. Record the Rust version, host hardware, git revision, and emitted real
timings when comparing results.

## Explorer performance validation

Explorer performance is measured locally against a large catalog written through the public API; the load test measures API reads only.

## Prepare a dataset

Use a dedicated local database for performance work. Start a release-mode API against it and load the catalog through the API before benchmarking; Core no longer ships a catalog generator. Point `ATTRICAT_BLUEPRINT` at the blueprint the workload searches. `perf/explorer.js` sorts by `price`, `sku`, and the `manufacturer.name` relationship path, and expands a relationship facet, so the blueprint needs those fields. Finish loading, including file processing, before running a benchmark.

## Run the local workload

Install [k6](https://grafana.com/docs/k6/latest/set-up/install-k6/) and use a personal access token with `records.read`:

```sh
ATTRICAT_TOKEN=cat_pat_... just perf smoke
ATTRICAT_TOKEN=cat_pat_... just perf baseline
ATTRICAT_TOKEN=cat_pat_... just perf load
```

`perf/explorer.js` covers scalar text/price sorting, related-manufacturer sorting, keyset pagination, and relationship-facet root expansion. It fails on request errors or missing `Server-Timing`; latency measurements are reported locally rather than treated as a gate until a stable hardware baseline is established.

Save the k6 JSON summary, a description of the dataset, API git revision, PostgreSQL version/settings, host CPU/RAM, and the selected profile when comparing runs. Keep cold-start and warmed runs separate.

Latency often follows the number of database round trips per request.
[Database round trips](../perf/round-trips.md) records the per-path baseline and
how to measure it with the `attricat_db_round_trips_*` metrics.

## Query plans

For index changes or unexpected latency, capture `EXPLAIN (ANALYZE, BUFFERS)` for the equivalent scalar-sort and relationship-sort selection queries using `just sql`. Relationship sorts use fixed one-, two-, or three-hop SQL: indexed non-null leaf values traverse incoming edges back to sources, while missing paths use a separate source-ID/null phase. Compare index scans, buffers, rows removed, and warm/cold timings before adding another declarative index. Do not put query text, fixture values, UUIDs, or SQL text into `Server-Timing` or the browser inspector.

When development tools are enabled, Explorer responses emit aggregate `app`,
`sql`, allowlisted `sql-*` query-count, and phase (`candidate`, `page`,
`related`, and `serialize`) timings. Browser tests continue to cover the
bounded timing buffer and extension-cell frame load/fallback records.

## Multi-workspace load test

`perf/saas/` loads a hosted-style installation, many workspaces with one much
larger than the rest, and measures whether the large one slows the others. It
is plain Node (no k6), because setup follows each owner's invitation email and
the report reads PostgreSQL.

### What it builds

`just perf-saas setup` (`perf/saas/setup.mjs`) creates, through the
[operator API](api.md#operator-api):

- `LOADTEST_WORKSPACES` (200) small workspaces with `LOADTEST_SMALL_ITEMS`
  (500) items and `LOADTEST_SMALL_RECEIPTS` (50) goods receipts each;
- one large workspace with `LOADTEST_LARGE_ITEMS` (250,000) items and
  `LOADTEST_LARGE_RECEIPTS` (25,000) receipts.

Every workspace gets the same catalog (`perf/saas/catalog.mjs`): a category
tree, items with a unique SKU, a `balance` and an image attribute, and
receipts whose owned lines post a stock [movement](movements.md) to their
item. A warning rule on items and two workflows (tag new items, tag repriced
items) make every item write queue background tasks.

Each owner completes onboarding from the invitation email, read from Mailpit's
API (`MAILPIT_UI_URL`), and issues a personal token. Records are written with
`POST /v1/records/batch`, 50 operations per batch; the large workspace loads
items and receipts in alternating chunks, so a load stopped by
`LOADTEST_LARGE_BUDGET_SECONDS` still has lines and movements in proportion.
Progress, workspace IDs and tokens are kept in `perf/saas/.state/state.json`
(ignored by git); rerunning setup continues where it stopped. The state file
holds working tokens: delete it, or the workspaces, when you are done.

Point it at a deployment with `ATTRICAT_API_URL`, `ATTRICAT_OPERATOR_TOKEN`
(the `operator_api_token` secret; the recipe reads `.secrets/` locally) and
`MAILPIT_UI_URL`. Owner addresses use `LOADTEST_OWNER_DOMAIN`
(`example.test`) and login identifiers `LOADTEST_IDENTIFIER_DOMAIN`
(`loadtest.example`); use a deployment whose mail goes to a capture server,
never one that delivers mail.

### What it measures

`just perf-saas run` (`perf/saas/run.mjs`) runs two phases of
`LOADTEST_PHASE_SECONDS` (120) each:

1. **baseline**: `LOADTEST_USERS` (48) users spread over the small
   workspaces, each picking a random small workspace per iteration, while
   the large workspace is idle;
2. **mixed**: the same users plus `LOADTEST_LARGE_USERS` (16) users of the
   large workspace, and a backlog there: a manual run of the rule and a
   bulk price change of `LOADTEST_BACKLOG_UPDATES` (5,000) items, which
   queues a workflow run and a rule re-check per item.

Users wait `LOADTEST_THINK_MS` (100, ±50%) between requests and mix record
search (text, relationship sort, keyset pages, filters with totals),
relationship-tree facets, record and receipt reads, a category's item list,
movement history, record create and update, receipt creates (a batch whose
lines post movements) and image uploads. Each create in either tier is
followed until its workflow tag appears, which measures the task queue's
latency per tier and so its [fairness](database.md#tasks) between
workspaces.

The report, printed and written to `perf/saas/.state/report-*.json`, has
p50/p95/p99 latency, request and error counts per path, tier and phase, the
workflow latency, the task queue depth, the database size with its largest
tables (`LOADTEST_DATABASE_URL`, `DATABASE_URL` in the recipe; set it empty
to skip), the host's load average, and `large_neighbour_effect`: the small
workspaces' overall p50/p95 in the mixed phase divided by the baseline.
The driver and the server share a host in a local run, so compare runs only
on the same host and note what else it was doing.

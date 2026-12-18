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
lines post movements) and image uploads. Up to `LOADTEST_PROBES_PER_TIER`
(4) creates per tier at a time are followed until their workflow tag
appears, for at most `LOADTEST_PROBE_TIMEOUT_MS` (120,000); this measures
event dispatch and the task queue per tier, and so their
[fairness](database.md#tasks) between workspaces. Following every create
would let the polling itself become the load once workflows lag.

The report, printed and written to `perf/saas/.state/report-*.json`, has
p50/p95/p99 latency, request and error counts per path, tier and phase, the
workflow latency, the task queue depth, the database size with its largest
tables (`LOADTEST_DATABASE_URL`, `DATABASE_URL` in the recipe; set it empty
to skip), the host's load average, and `large_neighbour_effect`: the small
workspaces' overall p50/p95 in the mixed phase divided by the baseline.
The driver and the server share a host in a local run, so compare runs only
on the same host and note what else it was doing.

### Results

A local run on 2026-12-18, the API built with `--release` and running on the
same 16-core, 62 GB host as PostgreSQL 18 and the driver, with the default
pools (10 request and 10 task connections) and `HTTP_MAX_CONCURRENT_REQUESTS`
256. Other work on the host kept its load average between 4 and 12 during
the runs, and between 30 and 170 during parts of setup. PostgreSQL ran in a
container on this host's disk, where a commit took about 23 ms (50
sequential single-row commits in 1.18 s); storage with faster commits will
shorten everything that commits in sequence.

**Dataset.** 201 workspaces: 200 small ones holding 23,500 items and 2,290
receipts (8 with the full 500 and 50; the rest were cut to 100 and 10 to
finish in time), and a large one with 30,000 items and 3,000 receipts (12,000
lines, each posting a movement). That is 99,396 records, 28,712 movement
applications and 1.3 GB of database, of which `attribute_values` is 487 MB
for 475,000 rows, `domain_events` 226 MB, and `audit_events` with its
changes 325 MB. The 250,000-item target was not reached: see setup
throughput below.

**Setup.** Creating and onboarding 201 workspaces took 19 s. Record loading
is slow. A 50-record batch costs about 2,100 database round trips, the same
42 per record as single creates, and every write in one workspace is
serialized (see the list below), so parallel batches into one workspace do
not add throughput. The large workspace loaded items at 11 per second at
first, falling to 5.5 per second at 15,000 items until the index fix below,
and 12 per second after it; receipts loaded at about one per second (five
records and four movements each). 250,000 items would take about six hours
at that rate.

**Latency.** The same users before and after the fixes below (requests per
second, then p50 / p95 / p99 in ms over all requests of the tier):

| Phase | Tier | Before | After |
| --- | --- | --- | --- |
| baseline (48 small users) | small | 59.5 req/s, 739 / 1,273 / 1,617 | 163.1 req/s, 181 / 411 / 678 |
| mixed (+16 large users, backlog) | small | 27.0 req/s, 2,073 / 4,094 / 5,597 | 80.5 req/s, 643 / 1,306 / 1,837 |
| mixed | large | 2,284 / 5,347 / 27,453 | 795 / 1,589 / 2,126 |

After the fixes, in the baseline phase: text search 253 / 445 ms (p50 /
p95), relationship sort 228 / 412, keyset pages 202 / 379, filters with
totals 242 / 434, tree facets 148 / 438, record read 130 / 269, receipt
with owned lines 259 / 461, category item list 44 / 108, movement history
90 / 211, record create 99 / 220, update 87 / 188, receipt create 348 /
1,155, image upload 236 / 351. In the mixed phase, the large workspace's
searches took 1.0 to 1.3 s at p50 and 1.4 to 1.9 s at p95. No request
failed in either run. An earlier run that followed every create with a probe
saw 2,551 `503` responses at the 256-request cap; that was the driver's own
polling, now sampled.

**Large neighbour.** With the large workspace busy, small-workspace p50
rose 3.6 times and p95 3.2 times, and total throughput halved. The host
was not CPU-bound (load average 12 on 16 cores). The workspaces share the
10-connection request pool, and a large-workspace search holds a connection
four to five times longer than a small one, so the large workspace takes
most of the pool. Nothing limits one workspace's share of request
capacity.

**Workflow latency.** With no requests running but 18,000 workflow
deliveries waiting in the large workspace, a new small-workspace item's tag
appeared 14.7 s after the create: each dispatcher tick spent up to 64
deliveries on the large workspace first. With the time slice below and no
backlog it appears in 0.6 s. Under load it still takes 15 to 100 s, and
most samples hit the two-minute limit. Each workspace's events are
delivered in order, and the load produces events faster than one dispatcher
loop per handler delivers them (12 to 14 workflow deliveries per second
here), so each workspace builds a backlog of its own: 25 minutes after the
run, 184 small workspaces still had 6,505 workflow deliveries waiting. The
task queue itself stayed short: at most five queued tasks.

**Background loops.** With 209 workspaces and nothing happening, the
background loops made about 930 database round trips per second and kept
PostgreSQL at 56% CPU. An event-dispatcher pass made about 1,900 round trips
and took around 30 s, which delayed every rule and workflow by that much.
Asking once per tick which workspaces have work brought it to about 115
round trips per second, several dispatcher passes per second, and 7% CPU.

#### Fixed

- **Background polling is no longer linear in workspaces.** The event
  dispatcher, extension event intake, and the rule, workflow and extension
  operation schedulers ask once per tick which workspaces have work (see
  [eventing](eventing.md)). Index `event_deliveries_open_consumer_idx`.
- **One workspace's event backlog no longer stalls the others.** A handler
  gives each workspace at most 250 ms per tick before moving to the next;
  before, it delivered up to 64 events of one workspace first, about 4.5 s
  at this host's delivery rate.
- **Reading a record no longer scans its workspace.** After five executions
  PostgreSQL may reuse a generic plan that cannot see which workspace a
  parameter names; for `workspace_id = $1 AND record_id = ANY($2)` it read
  every value of the workspace (38 ms at 110,000 values, growing with the
  workspace). Indexes on `(workspace_id, record_id)` for
  `attribute_values` and `attribute_value_history` bring it to 0.25 ms, and
  the record lookup no longer combines its two selections in one statement.
- **Searches are planned for the workspace at hand.** The same generic-plan
  reuse made sorting the large workspace by a relationship path (`category.name`)
  take 11 to 15 s instead of 0.2 s: the plan scanned the workspace's records
  once per sort row (28 million rows). Search, sorted search and facet
  statements now run unprepared, which costs a few milliseconds of planning
  each.

#### Not fixed

- **Writes in a workspace are serialized.** Every relationship write, and
  every record batch, takes the workspace-wide
  `relationship-cardinality:{workspace}` advisory lock up front. Eight
  parallel batch streams into one workspace load as fast as one (about 20
  items per second under load); while a bulk price update ran in the large
  workspace, its record creates waited 14 s at p50, and the lock was the
  statement with the most total time (23 to 62 ms mean wait). Narrowing it to
  the attributes or targets being written touches about 15 call sites and
  their lock order.
- **About 42 database round trips per record write**, batched or not. Many
  are metadata reads that repeat per record in a batch (attribute contexts,
  unique keys, movements, hierarchy attributes, grants, token permissions).
  This sets bulk-load throughput: about 6 hours for 250,000 items here.
- **Event dispatch throughput.** One sequential loop per handler and process
  delivers 12 to 14 workflow events per second here. A delivery is a claim,
  the handler's transaction and a completion, each committed in turn, so the
  loop is bound by commit latency rather than database work (PostgreSQL
  spent about 1.5 s executing statements in 30 s of draining). Under load a
  workflow fan-out also waits on the workflow lifecycle, read `FOR SHARE`
  (50 ms mean) while runs hold it `FOR UPDATE` as their actions execute.
  Under the baseline load the backlog grows and workflow tags arrive 15 to
  100 s late. Claiming several deliveries per commit, or dispatching several
  workspaces at once, would raise it; the latter needs its own connection
  budget, since the dispatcher shares the 10-connection task pool with the
  task workers.
- **No per-workspace share of request capacity.** All workspaces share one
  request pool and the in-flight cap; see the large-neighbour result above.
- **Queue-depth gauges** still run one query per workspace every 5 s (about
  40 per second, 0.7 ms each, with 209 workspaces): now the most frequent
  idle statement.
- **Not exercised:** extension operations (they need an installed
  extension; they share the task queue and its fairness with rules and
  workflows), the full 250,000-item workspace, and a deployment with the
  driver on another host.

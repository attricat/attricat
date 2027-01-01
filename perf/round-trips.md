# Database round trips

`apps/api/tests/round_trip_baseline.rs` measures database round trips (one per
completed SQL statement, including `BEGIN`/`COMMIT`) for hot request and worker
paths using the `attricat_db_round_trips_*` metrics:

```sh
set -a; source .env; set +a
OTEL_EXPORTER_OTLP_TRACES_ENDPOINT= RUST_LOG=warn \
  ROUND_TRIP_EXTENSION_ARCHIVE=../../../extensions/attricat-extension-example/dist/attricat-extension-example-0.2.0.tar.zst \
  cargo test -p api --test integration round_trip_baseline:: -- --ignored --nocapture
```

Without `ROUND_TRIP_EXTENSION_ARCHIVE` the harness installs the unified test
component, whose event handler is a no-op.

In a running server, `attricat_db_round_trips_per_operation{scope}` (per
request route, background tick, or task kind) and
`attricat_db_round_trips_total{scope}` are exported on `/metrics`; set
`RUST_LOG=attricat_repository::round_trips=debug` for a log line per operation.

## Baseline (before optimization)

| Scenario | Round trips |
| --- | ---: |
| Explorer search, 3 filters (cold / warm) | 17 / 16 |
| Record update, 10 values (cold / warm) | 83 / 85 |
| Extension event task, unified no-op handler | 9 |
| Extension event task, example extension | 23 / 22 |
| Idle round trips per second, 1 workspace | 261 |

Idle breakdown (round trips per second): extension coordinator 64.8, task
claim 48.0, each of three event-dispatcher handlers 34.2, rule schedule 22.8,
workflow schedule 22.8, task metrics 0.4.

## After optimization

Measured on the same harness after Phases 1–9 (in-memory cache backend).

| Scenario | Before | After |
| --- | ---: | ---: |
| Explorer search, 3 filters (cold / warm) | 17 / 16 | 8 / 6 |
| Record update, 10 values (cold / warm) | 83 / 85 | 23 / 23 |
| Extension event task, unified no-op handler | 9 | 4 |
| Extension event task, example extension (cold / warm) | 23 / 22 | 12 / 10 |
| Idle round trips per second, 1 workspace | 261 | 37.4 |

Idle breakdown (round trips per second): extension coordinator 9.1, the
workflow and rule event-dispatcher handlers 8.0 and 7.8 (the computed-field
handler was removed), task claim 4.0, rule schedule 4.0, workflow schedule
3.9, task metrics 0.6. Schedule coordinators run only on the replica holding
their advisory lock.

## Bulk record writes

`apps/api/tests/bulk_write_round_trips.rs` counts the statements of a
measured 50-operation batch (run normally, not `--ignored`); set
`BULK_WRITE_LOG=sqlx::query=debug,bulk_write_round_trips=info` to list them
between batch markers. Per record, before and after batches shared their
reads (see [Performance validation](../docs/performance-validation.md)):

| Scenario | Before | After |
| --- | ---: | ---: |
| Item create (unique key, relationship, balance) | 45.1 | 9.6 |
| Item update, 2 values | 31.1 | 11.4 |
| Receipt with owned lines posting movements | 79.3 | 31.4 |
| Built-in CSV import (since removed), simple blueprint | 37.4 | 9.8 |

## Saves that write many rows

`apps/api/tests/write_set_round_trips.rs` counts the statements of one save
that writes many rows (run normally, not `--ignored`); set
`WRITE_SET_LOG=sqlx::query=debug` to list them.

| Scenario | Before | After |
| --- | ---: | ---: |
| Add 40 relationship targets | 107 | 27 |
| Remove 39 relationship targets | 63 | 24 |
| Status change applying 20 lines' movements | 1641 | 1022 |

Links are written together unless the relationship allows one target or one
source or is a hierarchy; those check each link against the ones before it.

---
title: Monitoring
description: Watch catalog data health, background queues, metrics, traces, and failed event deliveries.
---

## Data health

**Manage → Data health** summarizes the state of the catalog:

- **Summary cards**: outdated records, active records, stale records, and relationships pointing at deleted records.
- **Storage**: size per table and in total.
- **Blueprint health**: per blueprint, how many records there are, how many are outdated or stale, and the oldest update.
- **Freshness distribution**: how recently values were updated.
- **Default completeness**: how many records have every field their schema requires in the default context.
- **Context coverage**: how many records have their own values in each context.
- **Relationship integrity**: links whose target has been deleted.

**Stale after** sets what counts as stale, from 1 to 3650 days (90 by default). Results are cached for five minutes by default (`DATA_HEALTH_CACHE_TTL_SECONDS`); **Refresh** clears the cache.

When an extension exports records, the **Exports** card counts the records each destination rejected, could not confirm, or is retrying, next to the synced ones. To see and retry those records, open the extension's page under **Manage → Extensions**; see [Export status](/builders/extensions/#export-status).

Extensions can add cards to this page.

## Background processing

**Manage → Background processing** shows the API's task queue per task type: queued, running, failed, expired leases, and how long the oldest due task has waited. It refreshes every 30 seconds.

- **Queued** includes retries scheduled for later.
- **Expired leases** are tasks whose worker stopped responding; another worker picks them up.
- **Failed** are dead letters that need attention.

File processing has its own queue and is not shown here; watch it through metrics.

## Metrics

Both processes expose Prometheus metrics. Keep them on a private network.

| Process | Endpoint | Access |
| --- | --- | --- |
| API | `GET /api/metrics` | `Authorization: Bearer <token>`, the `api_metrics_token` secret. Metrics cover every workspace, so sessions and personal tokens are refused. Without the secret the endpoint stays closed. |
| File worker | `GET /metrics` on the operations listener (port 3001) | `Authorization: Bearer <token>`, the `file_worker_metrics_token` secret. |

Labels are bounded: routes are reported as templates, and no file name, ID, or URL is ever a label. Extensions are labelled by extension ID, which only installed extensions supply. The only series labelled by workspace are `attricat_event_delivery_queue_depth` and `attricat_record_mutations_total` (`workspace_id`).

Durations (`_seconds`), sizes (`_bytes`), extension fuel and database round trips are histograms with buckets, so Prometheus can add them up across replicas and compute any percentile.

Useful series:

| Series | Watch for |
| --- | --- |
| `attricat_database_ready`, `attricat_file_worker_database_ready`, `attricat_object_store_ready` | Zero for two probe intervals. Each call to `/health/ready`, such as the container healthcheck, sets them. |
| `attricat_task_queue_depth`, `attricat_task_queue_oldest_age_seconds`, `attricat_task_queue_retries` | Growing depth, old tasks, any dead letters. |
| `attricat_file_worker_queue_depth`, `attricat_file_worker_oldest_age_seconds`, `attricat_file_worker_retries` | Same, for file processing. |
| `attricat_file_worker_jobs_failed_total` | Increases. |
| `attricat_file_scanner_ready`, `attricat_file_malware_scan_pending`, `attricat_file_malware_scan_oldest_age_seconds` | With malware scanning enabled: a scanner that stays at zero, and uploads waiting longer than a scan takes. |
| `attricat_file_malware_scans_total{outcome}` | `infected` detections; `unavailable` or `timed_out` scans, which wait and are tried again. |
| `attricat_event_delivery_queue_depth{workspace_id,consumer,status}` | Growing `pending`, any `dead_letter`. |
| `attricat_event_deliveries_total{outcome}` | `dead_letter` increases. |
| `attricat_extension_operation_runs{extension,status}`, `attricat_extension_operation_oldest_age_seconds{extension,status}` | Stuck extension operations, any `dead_letter`. Dead letters count only while they can be replayed, for 30 days. |
| `attricat_extension_invocations_total{extension,hook,outcome}` | A growing share of `failed` or `exhausted` event handler calls. `retrying` calls run again later. |
| `attricat_extension_component_duration_seconds{extension,hook,outcome}`, `attricat_extension_component_fuel_consumed{extension,hook}`, `attricat_extension_component_memory_bytes{extension,hook}` | Time, fuel and peak memory per call into an extension's code, by `hook`: `event`, `command`, `form_assist`, `field_notes`, `export_preview`, `operation`, or `webhook_receive`. Values creeping towards the extension's limits. |
| `attricat_extension_component_terminations_total{extension,hook,reason}` | Any increase. `fuel_exhausted`, `memory_limit` and `timeout` mean the extension hit a limit; `trap` means its code crashed. |
| `attricat_extension_frame_failures_total{extension,contribution,kind}` | Extension pages and panels that could not start (`start_failed`) or went blank (`stopped_working`) in someone's browser. |
| `attricat_extension_host_calls_total{extension,hook,operation,outcome}` | `denied`: the extension asked for something its granted permissions don't allow. |
| `attricat_extension_network_requests_total{extension,hook,outcome}`, `attricat_extension_network_duration_seconds` | `unreachable`, `throttled` or `rate_limited` outcomes from an extension's outbound requests. |
| `attricat_extension_webhook_requests_total{outcome}` | Increasing `failed` (the extension couldn't answer), `unavailable` (the extension is disabled or lacks its grant), or `unknown_endpoint` (a sender uses a deleted or rotated URL). Other outcomes are `too_large`, `rate_limited`, `answered`, `kept`, and `duplicate`. |
| `attricat_file_uploads_total`, `attricat_file_downloads_total`, `attricat_object_store_operations_total` | Error outcomes. |
| `attricat_retention_cleanup_total{family,outcome}` | `failed`. Repeated `budget_exhausted` for a `family` means each cleanup run ends with old data of that kind still left to delete; raise `RETENTION_SWEEP_BUDGET_SECONDS`. A `domain_events` backlog that never shrinks usually means a dead-lettered delivery or a stalled consumer. `attricat_retention_rows_purged_total{family}` counts deleted rows. |
| `attricat_upload_cleanup_total{outcome}` | `failed`. Failed deletions of abandoned uploads are retried. |
| `attricat_query_cache_requests_total{namespace,outcome}` | A falling share of `hit` and `remote_hit` against `miss`. |
| `attricat_query_cache_redis_connected` | `0` on any replica: it has lost its Redis connection and caches in memory only until it reconnects. |
| `attricat_query_cache_redis_circuit_opened_total` | Increases: Redis is connected but keeps timing out or dropping commands, so replicas skip it for a few seconds at a time. |
| `attricat_db_round_trips_per_operation{scope}` | Rising database round trips per request route, task kind or background loop. |
| `attricat_db_round_trips_total{scope}` | A growing `unscoped` rate, or a background loop whose rate rises while the catalog is idle. |
| `attricat_db_pool_connections{process,pool,state}`, `attricat_db_pool_max_connections{process,pool}` | `in_use` close to the maximum: requests wait for a database connection. Raise `DATABASE_REQUEST_POOL_CONNECTIONS`, `DATABASE_TASK_POOL_CONNECTIONS` or `DATABASE_DISPATCHER_POOL_CONNECTIONS`, or look for slow queries. |
| `attricat_db_pool_acquire_seconds{process}` | Rising time to get a connection. |
| `attricat_auth_sign_ins_total{method,outcome}` | A burst of `invalid_credentials`, which can be password guessing. Other outcomes are `succeeded`, `rate_limited`, `not_permitted`, `expired`, and `error`. |
| `attricat_rate_limited_requests_total{limiter}` | Requests refused by the `login`, `workspace_discovery`, `oidc_start` or `password_reset` limits. |
| `attricat_record_mutations_total{workspace_id,operation}` | Records `created`, `duplicated`, `updated`, `deleted`, `migrated` or `restored`, counted after they are saved. Shows how much each workspace changes. |
| `process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_open_fds`, `process_max_fds`, `process_threads` | The standard Prometheus process series of each API replica and file worker. Memory that keeps growing without levelling off, or open files close to the limit. |
| `attricat_temp_dir_free_bytes`, `attricat_temp_dir_size_bytes` | Free and total space of the file system holding the temp directory (`TMPDIR`), where uploads and extension artifacts stage before they reach the object store. Uploads fail when it runs out. |
| `attricat_database_size_bytes` | Size of the database, reported by the API. Watch its growth against the disk PostgreSQL stores it on. |

The resource series are refreshed every 15 seconds; the event delivery gauge every five seconds. For each consumer with deliveries in a workspace, all four statuses are reported, and statuses without deliveries read `0`.

Each request route, task kind and background loop is a round-trip `scope`. To log the count for every operation, set `RUST_LOG=attricat_repository::round_trips=debug`.

## Grafana

The repository's `deploy/monitoring` directory has what you need to watch Attricat in Grafana:

| File | What it is |
| --- | --- |
| `prometheus.example.yml` | Scrape jobs for the API and the file worker, with their bearer tokens. The dashboard and alerts expect the job names `attricat-api` and `attricat-file-worker`. |
| `attricat-alerts.yml` | Alert rules. `severity: page` for outages and anything that failed for good; `severity: warning` for stalled queues, a saturated connection pool, sign-in failure bursts, failing extensions, low memory, busy CPUs and filling disks. A temp directory or host disk with less than 10% free raises a `page` alert, and so do a failing health check from outside and a deployment that stops reporting. `attricat-alerts.test.yml` tests them with `promtool test rules`. |
| `grafana-dashboard.json` | A dashboard with overview tiles and rows for HTTP, the database, background work, extensions, sign-ins and usage, cache and storage, and logs. It also has a resources row: CPU, memory, open files and temp space of each process, database size, and, with the exporters below, CPU, memory and disks of each host and container. The logs row needs Loki and the Alloy setup below: errors by service and route, browser exceptions, and every line of one request, found by the request ID box. Filter it by instance, host and extension. |
| `compose.exporters.yml` | `node_exporter` for the CPU, memory and disks of the host, and cAdvisor for the CPU and memory of each container, PostgreSQL and Redis included. Both join the `attricat_default` network and publish no ports. |
| `alloy.example.alloy`, `compose.alloy.yml` | Grafana Alloy: collects the Attricat containers' logs into Loki, forwards the API's traces to Tempo, and runs the Faro receiver for the web app. Configured through `LOKI_PUSH_URL`, `TEMPO_OTLP_ENDPOINT` and `FARO_ALLOWED_ORIGIN`. |
| `alloy.central.alloy`, `compose.alloy-central.yml` | Grafana Alloy for a deployment that reports to a central monitoring server: scrapes the API, the file worker and the exporters, and pushes metrics, logs and traces there with basic auth. See [Central monitoring server](#central-monitoring-server). |
| `blackbox.yml` | A `blackbox_exporter` module that checks a deployment's public `/health/ready` from outside, with the `attricat-probe` job in `prometheus.example.yml`. |

1. Give Prometheus both metrics tokens as files, add the scrape jobs from `prometheus.example.yml` with your targets, and load `attricat-alerts.yml` as a rule file. Route the alerts with Alertmanager or Grafana Alerting.
2. For host and container figures, run `docker compose -f deploy/monitoring/compose.exporters.yml up -d` on every host after Attricat is up, and keep the `node` and `cadvisor` scrape jobs. If your platform already runs `node_exporter` and cAdvisor, scrape those instead.
3. For logs and traces, set `ATTRICAT_LOG_FORMAT=json` and `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://alloy:4317`, then start Alloy on every host with `LOKI_PUSH_URL=… TEMPO_OTLP_ENDPOINT=… FARO_ALLOWED_ORIGIN=… docker compose -f deploy/monitoring/compose.alloy.yml up -d`. It collects the containers of the Compose project `attricat`; set `ATTRICAT_COMPOSE_PROJECT` for another name. Only `level`, `service`, `container` and `job` become Loki labels; `request_id`, `route` and `trace_id` are structured metadata. In Grafana, give the Loki data source a derived field on `trace_id` that links to Tempo.
4. In Grafana, open **Dashboards → New → Import**, upload `grafana-dashboard.json`, and pick your Prometheus and Loki data sources.

Tune the alert thresholds to your import and export volume.

### Central monitoring server

One Grafana, Prometheus, Loki and Tempo can watch several deployments. The server accepts Prometheus remote write, Loki pushes and OTLP over HTTP behind basic auth, and Grafana Faro reports. On each deployment host:

1. Put the server's ingest password in the secrets directory as `central_ingest_password`, next to `api_metrics_token` and `file_worker_metrics_token`.
2. Set `ATTRICAT_LOG_FORMAT=json`, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://alloy:4317`, `ATTRICAT_FARO_URL` to the server's `/faro/collect` and `ATTRICAT_FARO_ENVIRONMENT` to the deployment's name.
3. Start `compose.exporters.yml`, then `CENTRAL_URL=… DEPLOYMENT=… HOST_NAME=… docker compose -f deploy/monitoring/compose.alloy-central.yml up -d`.

Every series, log line and span gets `deployment` and `host` labels; give each machine of a multi-host deployment its own `HOST_NAME`. The dashboard's **Deployment** and **Host** filters use them, and the alert rules group by them, so two deployments never merge into one alert. Browser reports take their `deployment` from the Faro environment.

To know when a deployment is down even if its whole host is, check it from the monitoring server: run `blackbox_exporter` with `blackbox.yml` and list each deployment's `https://…/health/ready` in the `attricat-probe` job. `AttricatEndpointDown` pages after two minutes of failed checks, `AttricatDeploymentSilent` when a deployment that reported in the last day stops, and `AttricatCertificateExpiring` warns two weeks before a certificate expires. Route alerts to people with Alertmanager or a Grafana Alerting contact point.

## Browser telemetry

Set `ATTRICAT_FARO_URL` to a [Grafana Faro](https://grafana.com/oss/faro/) collector, such as a Grafana Cloud Frontend Observability app or an Alloy `faro.receiver`, and the web app reports what people's browsers see:

- uncaught errors, with their stack traces;
- web vitals and page load timings;
- the timing of the files and API requests a page loads;
- which page someone is on, named by route, such as `/records/$recordId/`, never by record.

Every report carries the release version, and the environment from `ATTRICAT_FARO_ENVIRONMENT`. Before anything leaves the browser, query strings and fragments are removed from every URL, because search text and filters live there. Console output is not sent and no one's identity is attached. Error messages are sent as they are, so treat the collector as part of your data processing.

The collector must accept requests from the app's address: in Grafana Cloud, add it to the app's allowed origins; with `compose.alloy.yml`, set `FARO_ALLOWED_ORIGIN`. Its receiver listens on `127.0.0.1:12347`; publish it through your reverse proxy and set `ATTRICAT_FARO_URL` to that address ending in `/collect`. In Loki, browser reports have `service="web"` and a `kind` label: `exception`, `event`, `measurement` or `log`. Unset, browsers load nothing extra and send nothing.


## Memory use

As a baseline, this is what one API process, one file worker and PostgreSQL used on a single amd64 machine with 5,000 records and one extension. These are the highest values `docker stats` showed in each activity, which leaves out the file cache. Treat them as a starting point, and compare with your own catalog and traffic.

| Activity | API | File worker | PostgreSQL |
| --- | --- | --- | --- |
| Idle after starting | 45 MiB | 3 MiB | 100 MiB |
| Searches and reads from 16 clients | 300 MiB | 3 MiB | 310 MiB |
| Saves that run an extension, from 8 clients | 310 MiB | 4 MiB | 510 MiB |
| Processing 24 images of 6 megapixels, 3 at a time | 400 MiB | 300 MiB | 510 MiB |
| 16 sign-ins at once, four times | 810 MiB | 100 MiB | 550 MiB |

Password hashing causes the largest jump, and the API held on to that memory for at least the 90 seconds measured afterwards, so a high value after a burst of sign-ins doesn't by itself mean a leak. Keep the 2 GiB limit from the [production checklist](/operate/deployment/#production-checklist). Larger images need more file worker memory, up to `FILE_WORKER_MAX_PIXELS`, which this baseline didn't reach.

## Request timing

Every API response has a `Server-Timing` header with the total handling time (`app;dur=…`). Browser developer tools show it under the request's timing. Data-health responses also say whether the cache was hit.

## Logs and traces

The API and file worker log structured events controlled by `RUST_LOG`. `ATTRICAT_LOG_FORMAT=json` writes one JSON object per line, with the fields of the request a line belongs to, such as `request_id`, `route` and `status`, and, when traces are exported, its `trace_id` and `span_id`. The default `text` format is meant for people and is coloured only on a terminal. Each request has an `x-request-id`, returned in the response and recorded in the audit log, so you can find the log lines for a change someone reports.

Set `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` to send traces to an OTLP/gRPC collector.

Logs and traces never contain object keys, file names, passwords, or tokens.

## Failed event deliveries

Attricat changes produce internal events that workflows, rules, and extensions consume. A delivery that keeps failing becomes a **dead letter** after five attempts by default.

1. List dead letters (needs `data_health.read`):

   ```sh
   acli event dead-letters
   ```

   Each entry has the consumer and event IDs, the consumer name, event type, attempt count, failure time, and last error.

2. Fix the cause: the extension, the external dependency, or the data.
3. Make sure running the handler again is safe.
4. Replay the delivery (needs `roles.manage`):

   ```sh
   acli event replay <consumer-id> <event-id>
   ```

Replaying a rule or workflow delivery does not reset its attempt count, so if it fails again it goes straight back to dead letter. An extension delivery starts again with five new attempts. Don't replay the same delivery repeatedly without fixing the cause.

Rule and workflow runs and extension operations have their own dead letters and replay commands; see [Rules](/builders/rules/), [Workflows](/builders/workflows/), and [Operations](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/operations.md).

## Retrying file processing

A file whose processing failed permanently can be queued again:

```sh
docker run --rm --env-file attricat.env ghcr.io/attricat/attricat@sha256:… file-worker --retry <job-uuid>
```

---
title: Configuration reference
description: Every environment variable and secret read by the Attricat API, file worker, and web app.
---

Attricat is configured with environment variables and secret files. The API, the file worker and the `migrate` role read them at startup; nothing on this page can be changed from the web app or the API.

Every process reads and validates the whole configuration before it accepts work. An invalid value, a missing required value, or an S3 bucket they cannot reach stops startup with an error rather than running with a guessed default. A variable that looks like a setting but isn't one, such as a misspelled name, is ignored with an `unknown setting` warning in the API and file worker logs.

`deploy/.env.production.example` in the repository is a starting point for a deployment. Copy it and replace every `replace-me` value. It holds no secrets: those go in [secret files](#secrets).

## Secrets

Attricat never reads a password, key or token from an environment variable. Each secret is a file named after it in `/run/secrets`, where Docker and Docker Compose mount [secrets](https://docs.docker.com/compose/how-tos/use-secrets/). A trailing line break is ignored, and a missing or empty file leaves an optional secret unset. The files must be readable by the container's user, uid `10001`.

| Secret | Default | Description |
| --- | --- | --- |
| `database_url` | Required | PostgreSQL connection string, including its password. Attricat targets PostgreSQL 18. |
| `s3_secret_access_key` | Required | Secret key for `S3_ACCESS_KEY_ID`. |
| `smtp_password` | Unset | SMTP password, used with `SMTP_USERNAME`. |
| `llm_api_key` | Unset | Agent provider API key. Agents are off without it. It is never stored or logged. |
| `redis_url` | Unset | Redis connection URL. Required when `CACHE_BACKEND` is `redis`. Use `rediss://` (or `valkeys://`) for TLS. |
| `bootstrap_owner_password` | Unset | Optional first password for a newly created owner. It is hashed before storage and never changes an existing password. Supply it for the first start only, then empty the file. |
| `file_worker_metrics_token` | Unset | Bearer token required on the file worker's `/metrics`. The file worker refuses a non-loopback operations listener without it. |
| `api_metrics_token` | Unset | Bearer token required on the API's `/metrics`, which stays closed without it. |
| `identity_provider_credential_key` | Unset | 32 random bytes, base64-encoded, that encrypt workspace identity provider client secrets. With `ATTRICAT_WEB_URL` it turns on single sign-on; required with an explicit `OIDC_CALLBACK_URL`. If you change it, workspaces must enter their secrets again. |
| `operator_api_token` | Unset | Bearer token, at least 32 bytes, of the [operator API](/reference/api/#operator-api), which creates workspaces. The API stays off without it, and startup stops on a shorter value. |
| `two_step_credential_key` | Unset | 32 random bytes, base64-encoded, that encrypt the authenticator secrets of [two-step login](/operate/workspaces/#two-step-login) with AES-256-GCM. Two-step login is unavailable without it. Any other length stops startup. Keep it stable: a new key makes stored secrets unreadable, and everyone who uses two-step login must have it removed and set it up again. Generate one with `openssl rand -base64 32`. |
| `extension_credential_key` | Unset | 32 random bytes, base64-encoded, that encrypt extension [connection](/builders/extensions/#connections) credentials (client secrets, refresh and access tokens, device codes) and extension [secrets](/builders/extensions/#secrets) with AES-256-GCM. Without it, connections and secrets cannot be created or used. Any other length stops startup. Keep it stable: a new key makes stored credentials and secrets unreadable, and every connection and secret must be set up again. Generate one with `openssl rand -base64 32`. |

Startup stops if one of these is set as an environment variable, such as `LLM_API_KEY` or `SMTP_PASSWORD`, so a credential is never silently ignored. A `DATABASE_URL` variable is ignored. `ATTRICAT_SECRETS_DIR` reads the files from another directory instead of `/run/secrets`.

## Minimum production configuration

A production API needs, at a minimum, the `database_url` and `s3_secret_access_key` secrets, the `smtp_password` secret if the SMTP server needs one, and:

```sh
ATTRICAT_AUTO_MIGRATE=false
ATTRICAT_BOOTSTRAP_OWNER_EMAIL=owner@example.com
SESSION_COOKIE_SECURE=true
ATTRICAT_DEVTOOLS=false

S3_ENDPOINT=https://s3.example.com
S3_REGION=us-east-1
S3_BUCKET=attricat
S3_ACCESS_KEY_ID=…

SMTP_HOST=smtp.example.com
SMTP_PORT=587
SMTP_TLS_MODE=starttls
MAIL_FROM="Attricat <no-reply@example.com>"
ATTRICAT_WEB_URL=https://attricat.example.com
```

The file worker reads the same configuration and also needs the `file_worker_metrics_token` secret when its operations listener binds outside loopback, as it does in `deploy/compose.yml`.

## Server and database

| Variable | Default | Description |
| --- | --- | --- |
| `DATABASE_REQUEST_POOL_CONNECTIONS` | `10` | Connections in the pool that serves HTTP requests, shared by all workspaces. Integer from 1 to 100. |
| `DATABASE_TASK_POOL_CONNECTIONS` | `10` | Connections in the pool used by background workers, shared by all workspaces. Integer from 1 to 100. The API logs the total of the request, task, dispatcher, and maintenance pools at startup. Each API process may also hold up to three connections outside the pools for background coordinators, and these need session-mode connections: PgBouncer's transaction pooling is not supported. See [Run several API replicas](/operate/deployment/#run-several-api-replicas). |
| `DATABASE_DISPATCHER_POOL_CONNECTIONS` | `8` | Connections in the pool used by the event dispatcher, which turns record changes into workflow and rule runs, shared by all workspaces. Integer from 1 to 100. Each of the two built-in handlers uses at most `EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` connections at once. |
| `BIND_ADDR` | `127.0.0.1:3000` | Address the API listens on. The container image sets `0.0.0.0:3000`. |
| `ATTRICAT_AUTO_MIGRATE` | `true` | Apply database migrations when the API starts. Set `false` in production and run the image's `migrate` role once before rolling out API replicas. |
| `ATTRICAT_WEB_URL` | Unset | The address people open Attricat at, such as `https://attricat.example.com`, with no path. Email links, `CLI_LOGIN_URL`, `EXTENSION_PUBLIC_FILE_BASE_URL`, `EXTENSION_WEBHOOK_BASE_URL` and `EXTENSION_OAUTH_CALLBACK_URL` default to their paths on it, and so does `OIDC_CALLBACK_URL` when the `identity_provider_credential_key` secret exists. Set one of those only when it is served from another address. |
| `ATTRICAT_BILLING_URL` | Unset | Where a workspace's subscription is managed, such as `https://billing.example.com/account/workspaces/{workspace_id}`, where `{workspace_id}` stands for the workspace's ID. When set, the account menu offers **Billing** to people who can manage the workspace. |
| `WEB_DIST_DIR` | Unset | Directory containing the compiled web app. When set, the API serves the app for every path outside `/api` and the health probes. The container image sets `/srv/attricat/web`. |
| `ATTRICAT_SECRETS_DIR` | `/run/secrets` | Directory holding the [secret files](#secrets). |
| `RUST_LOG` | `info` | Log filter, for example `api=debug`. |
| `ATTRICAT_LOG_FORMAT` | `text` | `json` writes one JSON object per log line, with request fields and trace IDs, for Loki and other log stores. `text` is coloured only on a terminal. |
| `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` | Unset | OTLP/gRPC endpoint for trace export from the API and file worker. Leave unset to disable tracing export. |
| `ATTRICAT_FARO_URL` | Unset | [Grafana Faro](/operate/monitoring/#browser-telemetry) collector the web app sends errors, web vitals and page timings to, such as a Grafana Cloud Frontend Observability URL or an Alloy `faro.receiver`. Leave unset to keep browser telemetry off. |
| `ATTRICAT_FARO_ENVIRONMENT` | Unset | Environment name Faro reports, such as `production` or `staging`. Needs `ATTRICAT_FARO_URL`. |
| `ATTRICAT_DEFAULT_LANGUAGE` | Unset | Language the web app opens in: `en` or `pl`. It applies to everyone who has not picked a language with the language switcher in that browser, and replaces the browser's own language. Unset, the app follows the browser's language and falls back to English. Email is always in English. |
| `ATTRICAT_DEVTOOLS` | `false` | Enables the web Inspector and the Explorer's SQL timing entries in the `Server-Timing` header. The local development `.env` sets it to `true`; keep it `false` in production. In other builds, including production, a browser can load the Inspector on demand by setting local storage `attricat.inspector-enabled` to `true` and reloading; SQL timings still require this setting on the API. SQL text and bind values are never exposed. |

## Bootstrap workspace and owner

On startup the API makes sure one workspace and its owner exist. These values are only read by the server; clients cannot supply them.

| Variable | Default | Description |
| --- | --- | --- |
| `ATTRICAT_WORKSPACE_ID` | `00000000-0000-4000-8000-000000000002` | UUID of the workspace created at startup. It does not select a workspace for HTTP requests; the signed-in session or token does that. |
| `ATTRICAT_BOOTSTRAP_WORKSPACE_NAME` | `Default workspace` | Display name of the workspace, shown on its sign-in page, over the logo and as the Explorer panel heading. Startup applies it every time, so changing it renames the workspace at the next start. |
| `ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER` | `default.local` | Sign-in identifier of the bootstrap workspace, such as `acme.example`. It must look like a domain name and is trimmed and lowercased. Startup applies it every time, so changing it renames the workspace's identifier at the next start; people then sign in with the new one, and existing sessions and API tokens keep working. Startup fails if another workspace already uses it. |
| `ATTRICAT_SINGLE_WORKSPACE` | `false` | The deployment serves only the bootstrap workspace, so the sign-in page skips the workspace step, opens that workspace directly and offers no **Change workspace** link. Turning it off brings the workspace step back; nothing else changes. It does not stop the operator API from creating more workspaces: people can still reach those at `/login/<identifier>`, but the sign-in page no longer offers them. |
| `ATTRICAT_SETUP_MODE` | `false` | Allows setup-only operations while the deployment holds no data worth keeping, for example while a solution pack is still changing before go-live. Today this is the [catalog reset](/builders/solution-packs/#start-over). Turn it off once the deployment is in use. |
| `ATTRICAT_BOOTSTRAP_OWNER_EMAIL` | `owner@example.test` | Email of the initial owner. It is trimmed and lowercased. Startup creates the user, membership, and owner grant if they do not exist. Always set a real address in a deployment. |
| `ATTRICAT_BOOTSTRAP_OWNER_ID` | Random UUID | Optional fixed UUID for the bootstrap owner. Its first password is the `bootstrap_owner_password` [secret](#secrets). |
| `ATTRICAT_SAMPLE_ACCOUNTS` | `false` | Creates `viewer@`, `editor@` and `admin@` accounts on the owner's email domain, each with that built-in role and the `bootstrap_owner_password` secret as its password (which must then stay set). The sign-in page offers them in a picker. Anyone who can reach the server can sign in with them, so use it only for local development. |

For a deployment that serves one organization, set `ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER` to an identifier of your own instead of `default.local`, and turn on `ATTRICAT_SINGLE_WORKSPACE`. See [Deployment](/operate/deployment/#one-organization-per-deployment).

## Sessions and security

| Variable | Default | Description |
| --- | --- | --- |
| `SESSION_COOKIE_SECURE` | `true` | Marks the session and CSRF cookies `Secure`. Set `false` only for local HTTP development. |

Session lifetime (eight hours), the login rate limits (twenty failures per email address and 100 per client address in fifteen minutes), and password-reset link lifetime (30 minutes) are fixed.

## HTTP limits

| Variable | Default | Description |
| --- | --- | --- |
| `HTTP_REQUEST_TIMEOUT_SECONDS` | `30` | Wall-clock limit for one request. A request that exceeds it returns `503` with code `request_timeout`. The write may still have happened, so check before retrying it. |
| `HTTP_MAX_CONCURRENT_REQUESTS` | `256` | Maximum requests in flight per API process. Extra requests get `503` immediately instead of queueing. Health checks and open event streams have their own limits. |
| `HTTP_MAX_EVENT_STREAMS` | `128` | Maximum open event streams per API process. |
| `HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL` | `4` | Maximum open event streams per user in a workspace, counted across all of that user's sessions and tokens. |
| `HTTP_MAX_RECORD_STREAMS` | `1024` | Maximum open record change streams per API process. An open record page holds one, so they are counted apart from other event streams. |
| `HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL` | `16` | Maximum open record change streams per user in a workspace. A record page that is refused one still refreshes when the window regains focus. |
| `HTTP_EVENT_STREAM_LIFETIME_SECONDS` | `900` | Longest an event stream stays open. The API then closes it, and clients reconnect with `Last-Event-ID`. |
| `HTTP_DEFAULT_BODY_BYTES` | `2097152` (2 MiB) | Default request body limit. Upload routes use the file limits below instead. |

## Attricat behavior and limits

| Variable | Default | Description |
| --- | --- | --- |
| `PREVIEW_MAX_RELATIONSHIP_DEPTH` | `3` | Deepest relationship nesting a record preview may request. |
| `PREVIEW_MAX_RELATIONSHIP_ITEMS` | `10` | Maximum related records shown inline per relationship in a preview. |
| `RECORD_MAX_PAGE_SIZE` | `100` | Largest page size for record search and relationship target browsing. |
| `INCOMING_RELATIONSHIP_MAX_PAGE_SIZE` | `50` | Largest page size for incoming-relationship lists. Caps `page_size` in `incoming_relationship_list` view blocks. |
| `RELATIONSHIP_FACET_MAX_NODES` | `100` | Maximum nodes returned per page of an Explorer relationship facet. |
| `DATA_HEALTH_CACHE_TTL_SECONDS` | `300` | How long data-health responses are cached. `0` disables the cache. Any recorded catalog change also refreshes them on the next request. |
| `CACHE_BACKEND` | `memory` | Where cached definitions live: `memory` (each process) or `redis` (shared by every replica, which then also share extension network rate limits). Cached data is always correct with either backend. If Redis is unreachable the API keeps working from memory and reconnects on its own. `redis` reads the URL from the `redis_url` [secret](#secrets). |
| `CACHE_MAX_ENTRIES` | `20000` | Maximum number of in-memory cache entries per process. |
| `CACHE_KEY_PREFIX` | `attricat` | First part of every Redis key; a random identifier of the database follows it. A copy of a database keeps that identifier, so a copy that runs alongside its source (such as staging cloned from production) needs a different prefix or Redis database. After restoring a backup in place, change it or flush Redis. |
| `BLUEPRINT_MIGRATION_PAGE_SIZE` | `100` | Records read per page during a background blueprint migration. 1 to 1000. |
| `BLUEPRINT_MIGRATION_CONCURRENCY` | `4` | Records migrated at the same time within one migration batch. 1 to 64. |

## Background work

The API runs a task worker for agent runs, rule runs, workflow runs, extension event deliveries, extension operations, and blueprint migrations. It also runs the event dispatcher that delivers internal domain events to their handlers.

| Variable | Default | Description |
| --- | --- | --- |
| `TASK_WORKER_ID` | Random per process | Stable name for this process's task worker, 1 to 128 bytes. |
| `TASK_WORKER_CONCURRENCY` | `8` | Tasks this process runs at the same time. |
| `TASK_WORKER_POLL_MILLIS` | `250` | Idle delay between polls for new tasks. |
| `TASK_WORKER_SHUTDOWN_GRACE_SECONDS` | `30` | On shutdown, how long running tasks may finish. Unfinished tasks return to the queue, and the restart does not count as a failed attempt. |
| `EVENT_DISPATCHER_LEASE_SECONDS` | `30` | How long one delivery attempt holds its lease. A shorter lease increases the chance of duplicate delivery. |
| `EVENT_DISPATCHER_RETRY_INITIAL_SECONDS` | `1` | First retry delay after a failed delivery. Delays double on each failure. |
| `EVENT_DISPATCHER_RETRY_MAX_SECONDS` | `60` | Upper bound for the retry delay. |
| `EVENT_DISPATCHER_MAX_ATTEMPTS` | `5` | Attempts before a delivery becomes a dead letter. |
| `EVENT_DISPATCHER_POLL_MILLIS` | `250` | Delay between dispatcher polls once every workspace is caught up. With a backlog the next poll starts at once. |
| `EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` | `4` | Workspaces one event handler delivers at once in each API process, from 1 to 64. Events of one workspace are still delivered one at a time. Raise `DATABASE_DISPATCHER_POOL_CONNECTIONS` with it. |
| `EVENT_DISPATCHER_CLAIM_BATCH` | `16` | Most deliveries of one workspace taken in one claim, from 1 to 64. Fewer are taken when recent deliveries were slow. |

All values must be positive integers. Zero or a non-integer stops startup.

## Data retention

Every minute the API deletes old operational data in small batches: finished background work, delivered events, ended sessions and similar records. Each table group is cleaned in turn, so one large backlog cannot hold up the rest. Records that are still pending or running, and anything that live work still needs, are never deleted. A failed cleanup is logged and tried again on the next run; it does not stop the API.

| Variable | Default | What is deleted after this many days |
| --- | --- | --- |
| `RETENTION_SWEEP_INTERVAL_SECONDS` | `60` | How often cleanup starts, 1 to 86400 seconds. |
| `RETENTION_SWEEP_BUDGET_SECONDS` | `10` | Longest one cleanup runs, 1 to 3600 seconds and no longer than the interval. |
| `RETENTION_BATCH_ROWS` | `1000` | Most rows deleted per table in one transaction, 1 to 10000. Each statement must finish within 2 seconds, so raise the budget before raising this. |
| `ATTRIBUTE_VALUE_HISTORY_RETENTION_DAYS` | `90` | Earlier attribute values. Current values are never deleted. |
| `TASK_RETENTION_DAYS` | `7` | Finished background task records. The latest failed attempt stays until its run is deleted, so it can be retried. |
| `RULE_RUN_RECORD_RETENTION_DAYS` | `7` | Finished rule checks of a single record. |
| `RULE_RUN_RETENTION_DAYS` | `90` | Finished full rule runs and failed rule runs. Each rule revision keeps its latest run, and each rule definition its latest completed full dry run, so enabling the rule again does not need a new dry run. |
| `WORKFLOW_RUN_RETENTION_DAYS` | `90` | Finished workflow runs. |
| `EXTENSION_OPERATION_RUN_RETENTION_DAYS` | `90` | Finished extension operations whose outputs have already expired. |
| `AGENT_RUN_EVENT_RETENTION_DAYS` | `90` | The live progress stream of finished agent runs. Conversations, their messages and tool calls stay. |
| `FILE_PROCESSING_JOB_RETENTION_DAYS` | `30` | Finished file metadata jobs. File purge jobs stay. |
| `SOLUTION_PACK_CHECK_RUN_RETENTION_DAYS` | `90` | Manual solution pack check runs. Each application keeps its post-apply check and its latest check. |
| `DOMAIN_EVENT_RETENTION_DAYS` | `90` | Events that every handler and extension has received. Events with an undelivered or failed delivery stay, so failed deliveries can always be replayed. An extension that resumes the change feed from a cursor issued before events after it were deleted gets a "cursor has expired" error and must take a new snapshot. An event handler or extension that no longer runs holds back cleanup for its workspace until it is removed. |
| `BROWSER_SESSION_RETENTION_DAYS` | `7` | Expired and signed-out browser sessions. |
| `USER_ACTION_TOKEN_RETENTION_DAYS` | `7` | Used or expired email verification and password links. |
| `WORKSPACE_INVITATION_RETENTION_DAYS` | `30` | Expired or revoked invitations. Accepted invitations stay. |
| `WORKSPACE_EXPORT_RETENTION_DAYS` | `7` | Finished [workspace export](/operate/workspaces/#export-the-workspace) archives, this many days after they were written, 1 to 90. The export stays listed as expired; unfinished uploads of failed exports are cleaned up on the same sweep. |
| `AUDIT_EVENT_RETENTION_DAYS` | Unset | Audit log entries. Unset keeps the audit log forever. |
| `READ_NOTIFICATION_RETENTION_DAYS` | Unset | Read notifications. Unread notifications are never deleted. Unset keeps them forever. |

Ended sign-in and password-reset rate-limit windows are also deleted; they need no setting. The same goes for extension state: rejected and failed extension deliveries after 30 days, public file links a day after they expire, unfinished browser authorizations of extension connections once they expire, export retry requests after 7 days, and webhook payloads extensions kept after 7 days. Agent conversations, record status history and approvals, migration history, connector definitions and [translations](/builders/translations/) are never deleted by cleanup.

Day counts must be positive integers. An invalid value stops startup.

## Object storage

Attricat stores uploaded files, generated image variants, extension artifacts, and presentation assets in one private S3-compatible bucket. The first four variables and the `s3_secret_access_key` [secret](#secrets) are required.

| Variable | Description |
| --- | --- |
| `S3_ENDPOINT` | Absolute HTTP(S) URL of the S3-compatible service. An HTTPS certificate must come from a public certificate authority; a private one is not supported. |
| `S3_REGION` | Signing region. |
| `S3_BUCKET` | Existing bucket name. Attricat does not create it in production. |
| `S3_ACCESS_KEY_ID` | Access key ID. Its secret key is the `s3_secret_access_key` secret. |
| `S3_FORCE_PATH_STYLE` | `true` or `false`. Use `true` for services without virtual-hosted buckets, or without the wildcard DNS those need, which is common with RustFS or MinIO. Default `false`. |
| `S3_UPLOAD_TIMEOUT_SECONDS` | Timeout for uploads and deletes. A multipart upload applies it to each request: initiation, every part, and completion. Default `30`. |
| `S3_DOWNLOAD_TIMEOUT_SECONDS` | Timeout for downloads and the startup bucket check. Default `30`. |

Grant the credentials only `PutObject`, `GetObject`, `DeleteObject`, `AbortMultipartUpload`, and `ListBucket` on that bucket, keep the bucket private, and use TLS. Clients never receive object keys or signed URLs; every download goes through the API.

The endpoint's TLS certificate has to chain to a public certificate authority. There is no setting to trust a private one, and `SSL_CERT_FILE` has no effect; an untrusted certificate stops startup with the same `cannot access the configured S3 bucket` error as a wrong endpoint.

In a bucket with versioning on, purging a file only adds a delete marker, so its contents stay in the bucket and keep using storage. To remove them, add a lifecycle rule that expires noncurrent versions and delete markers, after a period that suits your retention policy.

Files of 8 MiB or more upload as multipart uploads, which are aborted when any part or the completion fails or times out, or the upload is cancelled. The S3 client honours the standard `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` environment variables (or their lowercase forms); set `NO_PROXY` to the S3 host when a proxy is configured for other traffic but must not carry object-store requests.

## File uploads and processing

| Variable | Default | Used by | Description |
| --- | --- | --- | --- |
| `FILE_UPLOAD_MAX_BYTES` | `52428800` (50 MiB) | API | Largest single uploaded file. A file attribute's `max_bytes` can set a lower limit. |
| `FILE_UPLOAD_MAX_FILES` | `10` | API | Most files in one upload request. An attribute with `cardinality: one` accepts exactly one. |
| `FILE_WORKER_ID` | Random per process | File worker | Stable identifier written on jobs this worker claims. |
| `FILE_WORKER_POLL_MILLISECONDS` | `500` | File worker | Delay between job polls. |
| `FILE_WORKER_OPERATIONS_BIND_ADDR` | `127.0.0.1:3001` | File worker | Private listener for `/health/live`, `/health/ready`, and `/metrics`. Outside loopback, `/metrics` requires the `file_worker_metrics_token` [secret](#secrets). |
| `FILE_WORKER_MAX_PIXELS` | `40000000` | File worker | Largest decoded image, in pixels, the worker will process. |
| `FILE_WORKER_CONCURRENCY` | `4` | File worker | Jobs processed at the same time, 1 to 32. |
| `FILE_WORKER_MAX_ATTEMPTS` | `5` | File worker | Attempts before a processing job fails permanently. |
| `FILE_DELETE_GRACE_SECONDS` | `86400` (one day) | File worker | Time between an unreferenced file being marked deleted and its object being purged. |
| `FILE_SCANNER` | `none` | API, file worker | Malware scanner new uploads wait for: `none` or `clamd`. Set the same value for both. |
| `FILE_SCAN_CLAMD_ADDRESS` | Required with `clamd` | API, file worker | `host:port` of a ClamAV `clamd` daemon listening on TCP. |
| `FILE_SCAN_TIMEOUT_SECONDS` | `60` | API, file worker | Longest one scan may take, 1 to 3600. A longer scan waits and is tried again. |

### Malware scanning

With `FILE_SCANNER=clamd`, every new upload, including files staged for a new record, conversation attachments, avatars, files chosen for extension actions and files extensions attach, waits as `scanning` until the file worker's scan finds it clean. Until then it cannot be downloaded, read by agents or extensions, attached to a record or message, or turned into thumbnails or text, and the web app shows it as being checked. A file found infected is marked `infected`, its stored objects are deleted, the detection is recorded in the audit log as `file.malware_detected`, and its uploader sees that malware was found. Files stored before scanning was enabled are unaffected.

A scanner outage or a scan longer than `FILE_SCAN_TIMEOUT_SECONDS` never loses a file: it keeps waiting and is retried with a backoff of up to 5 minutes, without using up `FILE_WORKER_MAX_ATTEMPTS`. Set clamd's `StreamMaxLength` to at least `FILE_UPLOAD_MAX_BYTES`; a file clamd refuses to scan stays held after its last attempt until you retry its job as below. While the scanner does not answer, the file worker's `/health/ready` fails.

A permanently failed processing job can be queued again. The attempt counter is reset only for a job that has failed permanently:

```sh
docker compose --env-file deploy/.env.production -f deploy/compose.yml run --rm file-worker file-worker --retry <job-uuid>
```

## Email

Attricat sends password-reset, invitation, and onboarding email over SMTP.

| Variable | Default | Description |
| --- | --- | --- |
| `SMTP_HOST` | `127.0.0.1` | SMTP server host. Outside `ATTRICAT_DEVTOOLS`, the API refuses to start unless `SMTP_HOST`, `MAIL_FROM` and either `ATTRICAT_WEB_URL` or all of `PASSWORD_RESET_URL`, `WORKSPACE_INVITATION_URL` and `WORKSPACE_ONBOARDING_URL` are set. |
| `SMTP_PORT` | `1025` | SMTP server port. Normally `587` for `starttls` and `465` for `implicit`. |
| `SMTP_TLS_MODE` | `starttls` | `starttls` or `implicit`. `disabled` is accepted only for an unauthenticated local relay such as Mailpit; startup rejects credentials combined with `disabled`. |
| `SMTP_USERNAME` | Unset | SMTP username. Set both it and the `smtp_password` [secret](#secrets), or neither. |
| `MAIL_FROM` | `Attricat <no-reply@attricat.local>` | Sender address. |
| `PASSWORD_RESET_URL` | On `ATTRICAT_WEB_URL` | Absolute URL of the web app's password-reset confirmation page, for example `https://attricat.example.com/password-reset/confirm`. |
| `WORKSPACE_INVITATION_URL` | On `ATTRICAT_WEB_URL` | Absolute URL used in invitations to existing users, for example `https://attricat.example.com/invitations/accept`. |
| `CLI_LOGIN_URL` | `/cli-login` on `ATTRICAT_WEB_URL`, else beside `WORKSPACE_INVITATION_URL` | The web app page where `acli login` is approved, for example `https://attricat.example.com/cli-login`. Set it only when the web app serves that page elsewhere. |
| `WORKSPACE_ONBOARDING_URL` | On `ATTRICAT_WEB_URL` | Absolute URL used in onboarding links for new users, for example `https://attricat.example.com/onboarding`. |

## Agents

Agents are off until the `llm_api_key` [secret](#secrets) is provided. The rest of the API starts normally without it. The provider must be compatible with the OpenAI Chat Completions API or, with `LLM_API=responses`, the Responses API. See [Agents and approvals](/guides/agents/) for what data a provider receives.

| Variable | Default | Description |
| --- | --- | --- |
| `LLM_API` | `chat_completions` | Which provider API to use: `chat_completions` or `responses`. Recorded on every run. See [Choosing the API](#choosing-the-api). |
| `LLM_BASE_URL` | `https://api.openai.com/v1` | Absolute base URL of the provider's API. |
| `LLM_MODEL` | `gpt-4o-mini` | Model identifier. Recorded on every run. |
| `LLM_REASONING_EFFORT` | Unset | Optional reasoning effort sent with every request. `none` works only on models that accept it. Reasoning models that reject `none` need `LLM_API=responses` to call tools. |
| `LLM_REQUEST_TIMEOUT_SECONDS` | `60` | Timeout for one provider request, 1 to 3600, including reading the whole streamed reply. |
| `LLM_RUN_TIMEOUT_SECONDS` | `300` | Timeout for a whole agent run, 1 to 3600. |
| `LLM_MAX_TOOL_ROUNDS` | `25` | How many times an agent may call tools and continue before it stops, counted again after each approval, 1 to 100. |
| `LLM_STREAM_USAGE` | `false` | `true` asks Chat Completions streams to report the tokens they used, which [agent usage](/guides/agents/#usage) counts. OpenAI reports them only when asked. Leave it off for providers that refuse the option. The Responses API always reports them. |

These agent limits are fixed: 32 KiB per user message, 16 attachments per message, 5 MiB per inline image, 64 KiB per serialized tool result, and 32 tool calls per provider response. A provider reply may carry up to 32 KiB of text and 16 KiB of arguments per tool call; a longer one fails the run as too large.

### Choosing the API

Keep `chat_completions` unless your model needs the Responses API. Most OpenAI-compatible providers offer Chat Completions. Choose `responses` for a reasoning model that cannot turn reasoning off and refuses tools through Chat Completions. Its provider must offer the Responses API at `LLM_BASE_URL`.

With the Responses API, Attricat asks the provider not to store anything. With `LLM_REASONING_EFFORT` set, when the model reasons before calling a tool, the provider returns its reasoning encrypted, and Attricat sends it back with the tool's result. It is kept with the conversation's message, never shown to anyone or given to tools or extensions, and deleted with the conversation.

## Extensions

| Variable | Default | Description |
| --- | --- | --- |
| `EXTENSION_OFFICIAL_REGISTRY` | `attricat/attricat-extensions` | GitHub `owner/repository` used as every workspace's built-in extension registry. |
| `INSTALL_DEFAULT_EXTENSIONS` | `true` | Whether every workspace gets Attricat's own default extensions, such as CSV import and export, from the official registry. `false` installs none and leaves installed ones as they are. |
| `EXTENSIONS_MODE` | `enabled` | Emergency switch. Set `disabled` to stop all extension execution, artifact delivery, commands, storage, host calls, and event delivery across the deployment. Installations and grants are left unchanged. Any other value stops startup. A change takes effect when the API restarts. |
| `EXTENSION_DENYLIST` | Empty | Comma-separated list of extension IDs (`acme.inventory`) or exact releases (`acme.inventory@<release-uuid>`) to block. Read at startup and checked on every runtime call. |
| `EXTENSION_PUBLIC_FILE_BASE_URL` | On `ATTRICAT_WEB_URL` | Externally reachable base URL of the public file links extensions issue, ending in `/api/public/extension-files/`, for example `https://attricat.example.com/api/public/extension-files/`. Marketplaces fetch listing images from it. It must be an HTTP(S) URL ending in `/`. Unset, extensions cannot issue file links. |
| `EXTENSION_WEBHOOK_BASE_URL` | On `ATTRICAT_WEB_URL` | Externally reachable base URL of extension webhook endpoints, ending in `/api/public/extension-webhooks/`, for example `https://attricat.example.com/api/public/extension-webhooks/`. With it, creating or rotating an endpoint shows its full URL. Unset, operators get only the path and put the deployment's public address in front of it. Any other value stops startup. |
| `OIDC_CALLBACK_URL` | On `ATTRICAT_WEB_URL`, with the key secret | Externally reachable URL ending in `/api/auth/oidc/callback`. Each workspace has its own redirect URI below it, shown in its sign-in settings. Single sign-on is unavailable without it. |
| `OIDC_ALLOWED_PRIVATE_HOSTS` | Unset | Comma-separated hosts of internal identity providers, exempt from the check that refuses non-public addresses. Workspace administrators supply provider addresses, so keep this empty on a shared deployment. |
| `TRUSTED_CLIENT_IP_HEADER` | Unset | Header your reverse proxy sets to the client's address, such as `X-Forwarded-For`, whose last entry is read. With it, single sign-on starts are limited to 300 per client in 15 minutes, and failed password sign-ins to 100 per client, across accounts. Without it there is no per-client limit. Set it only if the proxy overwrites or appends to that header. |
| `OIDC_CA_FILE` | Unset | PEM file trusted for identity provider connections, for a provider behind a corporate CA. Every role loads the same configuration, so mount the file in all of them, including `migrate`, which otherwise fails at startup. `deploy/compose.yml` has no mount for it; add one. |
| `EXTENSION_OAUTH_CALLBACK_URL` | On `ATTRICAT_WEB_URL` | Externally reachable URL of the OAuth callback, ending in `/api/public/extension-oauth/callback`, for example `https://attricat.example.com/api/public/extension-oauth/callback`. Operators register it as their apps' redirect URI so authorization-code connections can be authorized in the browser. It must be served from the host operators sign in to Attricat at, because the callback only completes in the browser session that started the authorization and the browser sends that session's cookie to its own host only. A URL with an empty port, such as `http://127.0.0.1:/…`, stops startup. Unset, operators paste authorization codes by hand. |
| `EXTENSION_OAUTH_RETURN_URL` | `/manage/extensions/` on the callback's origin | Where the OAuth callback sends the browser afterwards: the web app's `/manage/extensions/`, ending in `/`. Set it when the web app is served from another origin than the API. |
| `EXTENSION_PRIVATE_EGRESS_CA_FILE` | Unset | PEM file of certificate authorities that extension requests trust only when they reach a private-network service you approved, such as a render service behind your own CA. Public hosts never use it. Startup stops if the file can't be read or holds no certificate. |
| `EXTENSION_DEV_EGRESS_RESOLVE` | Unset | Development only; requires `ATTRICAT_DEVTOOLS=true`, otherwise startup stops. Comma-separated `host=ip:port` or `*.suffix=ip:port` entries that send extension requests for those hosts to a local mock, such as `*.mock.test=127.0.0.1:9443`. They bypass the public-address check, so never set them in production. |
| `EXTENSION_DEV_EGRESS_CA_FILE` | Unset | Development only; requires `ATTRICAT_DEVTOOLS=true`. A PEM file of certificates that extension requests trust in addition to the system roots, for a local mock's certificate. Never set it in production. |
| `SOLUTION_PACK_CATALOG_DIR` | Unset (empty catalog) | Directory of reviewed solution-pack archives and their `catalog.json`, which the [operator API](/reference/api/#solution-pack-installs) can install into workspaces. An invalid catalog stops startup. |
| `SOLUTION_PACK_LOCAL_EXTENSIONS_DIR` | Unset | Development only; requires `ATTRICAT_DEVTOOLS=true`, otherwise startup stops. Directory from which solution packs install locally built extensions. Never set it in production. |

## Web app development server

| Variable | Default | Description |
| --- | --- | --- |
| `ATTRICAT_API_URL` | `http://127.0.0.1:3000/api` | API base URL, including `/api`. The CLI uses it, and the Vite development server proxies `/api` to its origin. |
| `WEB_PORT` | `5173` | Port of the Vite development server. |

## Local development services

The repository's local stack runs PostgreSQL, Mailpit (email capture), Jaeger (traces), and RustFS (S3-compatible storage) in containers. These variables only set their host ports and credentials.

| Variable | Default |
| --- | --- |
| `POSTGRES_DB` | `attricat` |
| `POSTGRES_USER` | `postgres` |
| `POSTGRES_PASSWORD` | `postgres` |
| `POSTGRES_PORT` | `5432` |
| `MAILPIT_SMTP_PORT` | `1025` |
| `MAILPIT_UI_PORT` | `8025` |
| `JAEGER_OTLP_GRPC_PORT` | `4317` |
| `JAEGER_UI_PORT` | `16686` |
| `RUSTFS_PORT` | `9000` |
| `RUSTFS_CONSOLE_PORT` | `9001` |

`ATTRICAT_E2E_FIXTURE_EMAIL` and the `e2e_fixture_password` secret create a test user for end-to-end tests. Never set them in production.

In local development, `just setup` writes the secrets to the repository's ignored `.secrets` directory and points `ATTRICAT_SECRETS_DIR` at it.

## CLI

The `acli` command-line client reads its own variables. See the [CLI reference](/reference/cli/#configuration).

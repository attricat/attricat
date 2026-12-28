# Configuration Reference

The API, file worker and migrate binaries read their configuration once at
startup into a single `Config` (`apps/api/src/config.rs`). Each binary loads
all of it, so one deployment environment configures and validates every role
the same way, and an invalid setting stops startup. Plain settings come from
the environment, after `.env` in the working directory is loaded. Secrets come
only from files; see [Secrets](#secrets).

The API and file worker log a warning for each variable that starts like a
setting (`ATTRICAT_`, `S3_`, `EXTENSION_` and so on) but is none, such as a
misspelling, and ignore it. Every name is listed in
`apps/api/src/config/settings.rs`; a test keeps that list and this page the same.

Run `just setup` once before `just dev`; it creates `.env` from `.env.example`,
writes local secrets to the ignored `.secrets` directory and assigns
persistent, worktree-specific ports. Those port assignments, plus ready-to-open
`WEB_URL`, `MAILPIT_UI_URL`, `JAEGER_UI_URL`, and `RUSTFS_UI_URL` values, are recorded in the ignored
`.worktree` file. The API and file worker validate object-storage
configuration and bucket access during startup; neither starts with a missing
or inaccessible configured bucket.

| Setting | Default | Used by | Purpose |
| --- | --- | --- | --- |
| `ATTRICAT_SECRETS_DIR` | `/run/secrets` | API, file worker, migrate | Directory holding the [secret files](#secrets). Docker mounts secrets at the default; `just setup` points it at the worktree's `.secrets`. |
| `DATABASE_URL` | Unset | SQLx tooling and Rust tests | PostgreSQL connection string for `sqlx`, `just migrate` and `#[sqlx::test]`. The binaries ignore it and read the `database_url` secret. |
| `DATABASE_REQUEST_POOL_CONNECTIONS` | `10` | API | Maximum connections in the single global request/session pool shared by all workspaces. Must be an integer from 1 to 100. |
| `DATABASE_TASK_POOL_CONNECTIONS` | `10` | API | Maximum connections in the single global task/worker pool shared by all workspaces. Must be an integer from 1 to 100. The API logs the request + task + dispatcher + maintenance total at startup. Background coordinators hold up to three further connections outside these pools; see [Coordinator leadership](#coordinator-leadership). |
| `DATABASE_DISPATCHER_POOL_CONNECTIONS` | `8` | API | Maximum connections in the global pool of the [event dispatcher](eventing.md#dispatch), shared by all workspaces, so dispatching several workspaces at once does not take the task workers' connections. Must be an integer from 1 to 100. Each handler uses at most `EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` connections at once; there are two built-in handlers, so the default covers the default concurrency. |
| `BIND_ADDR` | `127.0.0.1:3000` | API | Listener address. The production image sets `0.0.0.0:3000`. |
| `ATTRICAT_AUTO_MIGRATE` | `true` | API | Applies embedded migrations during API startup. Production deployment sets this `false` and runs the image's singleton `migrate` role first. A migration statement waiting over 15 seconds for a lock fails, so rerun it once the long transaction ends. |
| `ATTRICAT_WEB_URL` | Unset | API, CLI | The origin people open the web app at, such as `https://attricat.example.com`; a path, query or credentials stop startup. `PASSWORD_RESET_URL`, `WORKSPACE_INVITATION_URL`, `WORKSPACE_ONBOARDING_URL`, `CLI_LOGIN_URL`, `EXTENSION_PUBLIC_FILE_BASE_URL`, `EXTENSION_WEBHOOK_BASE_URL` and `EXTENSION_OAUTH_CALLBACK_URL` default to their paths on it, and so does `OIDC_CALLBACK_URL` when the `identity_provider_credential_key` secret exists. Setting one of them overrides only that URL. Extensions read it to build links and QR codes, and `acli` links to it from saved searches. |
| `ATTRICAT_BILLING_URL` | Unset | API | Where a workspace's subscription is managed, such as `https://billing.example.com/account/workspaces/{workspace_id}`; `{workspace_id}` stands for the workspace's ID. Published as `billing_url` in `GET /client-config`; the web app's account menu then offers **Billing** to people with `workspace.manage`, opening it in a new tab. Credentials, a query or a fragment stop startup. Unset, no billing link is shown. |
| `WEB_DIST_DIR` | Unset | API | Optional compiled SPA directory. The production image sets `/srv/attricat/web`; the SPA then answers every path outside `/api` and the health probes. |
| `ATTRICAT_WORKSPACE_ID` | Bootstrap `default` workspace UUID | API | Workspace initialized with the configured owner during startup; it is not an HTTP tenancy selector. |
| `ATTRICAT_BOOTSTRAP_WORKSPACE_NAME` | `Default workspace` | API | Display name recorded while initializing the configured workspace. |
| `ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER` | `default.local`; `demo.attricat.com` with `ATTRICAT_DEMO_MODE` | API | Sign-in identifier of the bootstrap workspace. Config validates it with the same rule as the `workspaces_login_identifier_format_check` constraint, after trimming and lowercasing. Startup writes it at every start, so a change renames the identifier; sessions and tokens are keyed by workspace ID and survive. An identifier held by another workspace fails startup. Single-tenant deployments should set their own instead of `default.local`. |
| `ATTRICAT_SINGLE_WORKSPACE` | `false`; implied by `ATTRICAT_DEMO_MODE` | API | Publishes the bootstrap identifier as `sign_in_workspace` in `GET /client-config`, so the web `/login` redirects to `/login/<identifier>` and hides **Change workspace**. It is a sign-in hint only: it is not persisted, and the operator API can still create workspaces, which stay reachable at `/login/<identifier>`. Single-tenant deployments should turn it on. |
| `ATTRICAT_DEFAULT_LANGUAGE` | Unset | API | `en` or `pl`, published as `default_language` in `GET /client-config`. The web app applies it before rendering unless local storage `attricat.language-choice` holds the person's own pick, which only the language switcher writes; it takes precedence over the browser language. Unset leaves detection to the browser language, then English. Mail is not localized. |
| `ATTRICAT_BOOTSTRAP_OWNER_EMAIL` | `owner@example.test` | API | Initial owner email. Startup trims and lowercases it before idempotently creating the bootstrap user, membership, and owner grant. Set a real deployment email; it is never an API input. |
| `ATTRICAT_BOOTSTRAP_OWNER_ID` | Random UUID | API | Optional stable UUID for the bootstrap owner. |
| `ATTRICAT_DEMO_MODE` | `false` | API | Public demo deployments only. Implies `ATTRICAT_SAMPLE_ACCOUNTS`, sets the bootstrap workspace's sign-in identifier to `demo.attricat.com` and its default name to `Demo`, and implies `ATTRICAT_SINGLE_WORKSPACE`, so the web sign-in skips the workspace step, and pre-selects the editor account. The bootstrap owner keeps no password, session or token at any start. Installing or upgrading extensions, adding extension registries, password reset, membership state, role grants, ownership transfer, invitations and user creation return `403 disabled_in_demo`, so visitors cannot lock the shared accounts out or send mail. When an agent provider is configured, the agent is read-only: it is offered no mutation tools, a mutation it names anyway fails the run, and the conversation view says so. Never enable it for a workspace holding private data. It applies to the whole deployment; to run a demo next to other workspaces, leave it off and make one workspace a [demo workspace](demo-workspaces.md) instead. |
| `ATTRICAT_SETUP_MODE` | `false`; `true` in `.env.example` | API | Allows setup-only operations, for a deployment that holds no data worth keeping yet, such as one where a solution pack is still being iterated before go-live. Today this is the [catalog reset](solution-packs.md#start-over) (`POST /workspace/catalog-reset`); without it a reset returns `403 setup_mode_required`, while its dry run still works. Turn it off once the deployment is in use. |
| `ATTRICAT_SAMPLE_ACCOUNTS` | `false`; `true` in `.env.example` | API | Seeds `viewer@`, `editor@` and `admin@` accounts on the bootstrap owner's email domain with those built-in roles and the `bootstrap_owner_password` secret as their password, which it then requires. `GET /auth/sample-logins` publishes these accounts and the password so the sign-in page can offer them. Development and demos only. |
| `SESSION_COOKIE_SECURE` | `true` | API | Adds `Secure` to browser session and CSRF cookies. Set `false` only for local HTTP development or test servers. |
| `RUST_LOG` | `info` | API and file worker | Structured tracing filter (for example, `api=debug`). |
| `ATTRICAT_LOG_FORMAT` | `text` | API and file worker | `text` or `json`. JSON writes one object per line with the event's fields, the fields of its enclosing spans (such as `request_id`, `route`, `status`), and `trace_id`/`span_id` when OTLP export is on. Text is ANSI-coloured only when stdout is a terminal. Anything else fails startup. |
| `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` | Unset | API and file worker | Optional OTLP/gRPC trace collector endpoint. Local development sends traces to Jaeger. Unset it to disable trace export. |
| `ATTRICAT_FARO_URL` | Unset | API | Grafana Faro collector URL, published as `faro` in `GET /client-config` with the release version. The web app then lazy-loads the Faro SDK and reports errors, web vitals and page timings, with views named by route template and query strings and fragments stripped from every URL. Must be http(s) without credentials, query or fragment. Unset keeps browser telemetry off and the SDK unloaded. |
| `ATTRICAT_FARO_ENVIRONMENT` | Unset | API | Faro `app.environment`, such as `production` or `staging`. Requires `ATTRICAT_FARO_URL`. |
| `ATTRICAT_DEVTOOLS` | `true` locally | API process and Vite | Shared switch for development tooling. It controls the web Inspector and sanitized Explorer `Server-Timing` metrics, including aggregate SQL execution time and query count; these Explorer metrics are absent when disabled. Other builds, including production, load the Inspector on demand only in a browser where local storage `attricat.inspector-enabled` is `true`; it then shows server status, the running build, and the session, but no Explorer timings unless the API also enables this setting. SQL statements and bind values are never exposed. |
| `LLM_API` | `chat_completions` | API only | Wire API the agent provider is spoken to with: `chat_completions` (`POST {LLM_BASE_URL}/chat/completions`) or `responses` (`POST {LLM_BASE_URL}/responses`). Anything else fails startup. Recorded on each run beside its provider URL and model. See [Choosing the agent provider API](#choosing-the-agent-provider-api). |
| `LLM_BASE_URL` | `https://api.openai.com/v1` | API only | Absolute HTTP(S) base URL of the OpenAI-compatible provider, under which the API `LLM_API` selects is called. |
| `LLM_MODEL` | `gpt-4o-mini` | API only | Provider model identifier captured on each run, never a browser-selected setting. |
| `LLM_REASONING_EFFORT` | Unset | API only | Optional reasoning effort sent on every agent provider request: `reasoning_effort` with Chat Completions, `reasoning.effort` with the Responses API. Omitted when unset, for providers that do not support it. Use a value your model accepts. `none` turns reasoning off only on models that accept it; some of those reject function tools with Chat Completions unless reasoning is off. Reasoning models that reject `none` need `LLM_API=responses` to call tools. |
| `LLM_REQUEST_TIMEOUT_SECONDS` | `60` | API only | Per-provider-request timeout, 1–3600 seconds. It covers reading the whole reply, so a streamed reply must finish within it. |
| `LLM_RUN_TIMEOUT_SECONDS` | `300` | API only | Total agent-run timeout, 1–3600 seconds. |
| `LLM_MAX_TOOL_ROUNDS` | `25` | API only | Model and tool round trips one agent run may take between human approvals, 1–100. A run that exceeds it fails with `tool_limit`. |
| `LLM_STREAM_USAGE` | `false` | API only | `true` sends `stream_options: {"include_usage": true}` with streamed Chat Completions requests, so the provider reports the tokens each reply used for [agent usage](api.md#agent-usage-and-budget). OpenAI reports them only when asked; turn it on when a workspace has a token budget. Off by default because some compatible providers refuse the option. The Responses API always reports usage. |
| `PREVIEW_MAX_RELATIONSHIP_DEPTH` | `3` | API | Maximum recursive relationship preview depth. |
| `PREVIEW_MAX_RELATIONSHIP_ITEMS` | `10` | API | Maximum inline targets per relationship. |
| `RECORD_MAX_PAGE_SIZE` | `100` | API | Maximum page size for relationship browsing. |
| `DATA_HEALTH_CACHE_TTL_SECONDS` | `300` | API | Data-health response cache lifetime. Any recorded catalog change also makes the next request a miss. |
| `CACHE_BACKEND` | `memory` | API | Query cache backend: `memory` keeps cached definitions in each process; `redis` also shares cached values and extension network rate limits between replicas. Nothing is invalidated through Redis: correctness never depends on the backend (see [Caching](caching.md)). An unreachable Redis degrades to memory while the API reconnects in the background. |
| `CACHE_MAX_ENTRIES` | `20000` | API | Positive maximum number of in-memory query cache entries per process. |
| `CACHE_KEY_PREFIX` | `attricat` | API | First segment of every Redis key, followed by the database's random identity. A copy of a database (a clone or restored backup) keeps that identity: a copy that runs alongside its source needs a different prefix or Redis database. After an in-place restore, change it or flush Redis. Must not contain whitespace. |
| `INCOMING_RELATIONSHIP_MAX_PAGE_SIZE` | `50` | API | Maximum page size for incoming-relationship browsing. |
| `RELATIONSHIP_FACET_MAX_NODES` | `100` | API | Maximum relationship nodes considered while building Explorer facets. |
| `HTTP_REQUEST_TIMEOUT_SECONDS` | `30` | API | Positive wall-clock limit through response creation. Timed-out requests return `503` with code `request_timeout`; mutations must not be blindly replayed. |
| `HTTP_MAX_CONCURRENT_REQUESTS` | `256` | API | Positive process-local in-flight handler cap. Excess requests return `503`. Health probes have independent admission; event-stream bodies have separate limits. |
| `HTTP_MAX_EVENT_STREAMS` | `128` | API | Positive process-local cap held for each SSE response body's lifetime. |
| `HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL` | `4` | API | Positive concurrent SSE cap per workspace/user, shared across that user's tokens and sessions. |
| `HTTP_MAX_RECORD_STREAMS` | `1024` | API | Positive process-local cap on record change streams (`GET /records/{record_id}/events`), separate from `HTTP_MAX_EVENT_STREAMS` so open record pages cannot crowd out agent run streams. |
| `HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL` | `16` | API | Positive concurrent record change stream cap per workspace/user. The web app holds one per visible record page and falls back to refreshing on focus when refused. |
| `HTTP_EVENT_STREAM_LIFETIME_SECONDS` | `900` | API | Positive maximum SSE lifetime. Clients reconnect using `Last-Event-ID`; shutdown also closes streams. |
| `HTTP_DEFAULT_BODY_BYTES` | `2097152` | API | Positive default body limit. Streaming upload routes explicitly disable it and enforce their file-specific limits. |
| `EVENT_DISPATCHER_LEASE_SECONDS` | `30` | API | Positive lease duration for one event-handler attempt. A shorter lease raises duplicate-delivery risk. |
| `EVENT_DISPATCHER_RETRY_INITIAL_SECONDS` | `1` | API | Positive initial failed-delivery retry delay. |
| `EVENT_DISPATCHER_RETRY_MAX_SECONDS` | `60` | API | Positive cap on exponential failed-delivery retry delay. |
| `EVENT_DISPATCHER_MAX_ATTEMPTS` | `5` | API | Positive number of claims before a failed delivery becomes `dead_letter`. |
| `EVENT_DISPATCHER_POLL_MILLIS` | `250` | API | Positive delay between dispatcher polls once no workspace has deliveries left; with a backlog the next round starts at once. |
| `EVENT_DISPATCHER_WORKSPACE_CONCURRENCY` | `4` | API | Workspaces one event handler delivers at once in each API process, from 1 to 64. Each workspace's deliveries stay one at a time. Raise `DATABASE_DISPATCHER_POOL_CONNECTIONS` with it. |
| `EVENT_DISPATCHER_CLAIM_BATCH` | `16` | API | Most deliveries of one workspace leased in one claim, from 1 to 64. The dispatcher claims fewer when the handler's recent pace would not get through them within the workspace's time slice. |
| `TASK_WORKER_ID` | Random process UUID | API | Stable 1–128-byte identity for the supervised generic task worker. |
| `TASK_WORKER_CONCURRENCY` | `8` | API | Positive maximum number of registered generic-task handlers running at once. |
| `TASK_WORKER_POLL_MILLIS` | `250` | API | Positive idle delay for the generic task worker. |
| `TASK_WORKER_SHUTDOWN_GRACE_SECONDS` | `30` | API | Positive bounded drain period; unfinished generic tasks return to the queue without spending a failure. |
| `BLUEPRINT_MIGRATION_PAGE_SIZE` | `100` | API | Record migration candidate keyset page size; must be between 1 and 1000. |
| `BLUEPRINT_MIGRATION_CONCURRENCY` | `4` | API | Maximum concurrent record attempts within one migration batch; must be between 1 and 64. |
| `ATTRICAT_API_URL` | `http://127.0.0.1:3000/api` | Vite, CLI | API base URL, including `/api`. The web app's development proxy forwards `/api` to its origin. |
| `EXTENSION_OFFICIAL_REGISTRY` | `attricat/attricat-extensions` | API | Canonical public GitHub `owner/repository` used as every workspace's immutable official extension source. |
| `INSTALL_DEFAULT_EXTENSIONS` | `true` | API | Whether every workspace gets Attricat's [default extensions](extensions.md#default-extensions) from the official registry, granted and enabled. `false` installs none and leaves installed ones as they are. |
| `SOLUTION_PACK_CATALOG_DIR` | Unset (empty catalog) | API | Directory of reviewed solution-pack archives and their `catalog.json`, which the [operator API](api.md#solution-pack-installs) can install into workspaces. Validated at startup; an invalid catalog stops startup. |
| `SOLUTION_PACK_LOCAL_PACKS_DIR` | Unset | API | Development only; requires `ATTRICAT_DEVTOOLS`, otherwise startup stops. Replaces the official registry's pack list with the `registry.json` in this directory and installs the archives it names from the same directory, so unreleased packs can be tried in the web app. |
| `SOLUTION_PACK_LOCAL_EXTENSIONS_DIR` | Unset | API | Development only; requires `ATTRICAT_DEVTOOLS`, otherwise startup stops. Solution packs install locally built extensions from this directory. |
| `EXTENSIONS_MODE` | `enabled` | API | Deployment emergency gate. Set `disabled` to block all new extension execution, artifacts, runtime descriptors, commands, storage, host calls, and event delivery without changing installations or grants. Any other value stops startup. Changing it takes a restart. |
| `EXTENSION_DENYLIST` | Empty | API | Comma-separated targeted containment entries. Each entry is an extension ID (`acme.extension`) or exact release (`acme.extension@uuid`). Read at startup and applied at every runtime gate. |
| `EXTENSION_PUBLIC_FILE_BASE_URL` | On `ATTRICAT_WEB_URL` | API | Externally reachable base URL of extension-issued public file links, ending in `/api/public/extension-files/`, for example `https://attricat.example.com/api/public/extension-files/`. Marketplaces fetch listing images from it. Unset, `files.link.v1` is unavailable. |
| `EXTENSION_WEBHOOK_BASE_URL` | On `ATTRICAT_WEB_URL` | API | Externally reachable base URL of extension webhook endpoints, ending in `/api/public/extension-webhooks/`, for example `https://attricat.example.com/api/public/extension-webhooks/`. Creating or rotating an endpoint then returns its full `url`. Unset, the response carries only the endpoint's `path`, which operators prefix with the public origin themselves. Any other value stops startup. |
| `OIDC_CALLBACK_URL` | On `ATTRICAT_WEB_URL`, with the key secret | API | Externally reachable URL ending in `/api/auth/oidc/callback`. Each workspace has its own redirect URI below it, shown in its sign-in settings. Sign-in through a provider is unavailable without it. |
| `OIDC_ALLOWED_PRIVATE_HOSTS` | Unset | API | Comma-separated hosts of internal providers, exempt from the check that refuses non-public addresses. Workspace administrators supply issuers, so leave it empty unless you need it, and always on a shared deployment. |
| `TRUSTED_CLIENT_IP_HEADER` | Unset | API | Header your reverse proxy sets to the client's address, such as `X-Forwarded-For`, whose last entry is read. With it, `POST /auth/oidc/start` allows 300 starts per client in 15 minutes, and failed password sign-ins are limited to 100 per client across accounts (see [Sign-in throttling](authentication.md#sign-in-throttling)). Without it there's no per-client limit, because behind a proxy every client looks the same. Don't set it unless the proxy overwrites or appends to that header. |
| `OIDC_CA_FILE` | Unset | API | PEM file trusted for provider connections beyond the system roots, for a provider behind a corporate CA. |
| `EXTENSION_OAUTH_CALLBACK_URL` | On `ATTRICAT_WEB_URL` | API | Externally reachable URL of `GET /api/public/extension-oauth/callback`, registered with providers as the redirect URI of authorization-code connections. Must be on the host browsers sign in through (the session cookie's host), since the callback requires the session that started the authorization; otherwise every callback returns `signed_out`. An empty port (`host:/…`) is refused at startup. Unset, browser authorization is unavailable and operators exchange codes by hand. |
| `EXTENSION_OAUTH_RETURN_URL` | Callback origin + `/manage/extensions/` | API | Web app base the callback redirects the browser to, as `<base><extension-id>?connection=…&authorization=connected\|failed` (or `?authorization=expired\|signed_out`). Must end in `/`. |
| `EXTENSION_PRIVATE_EGRESS_CA_FILE` | Unset | API | PEM bundle of certificate authorities the extension broker trusts, beyond the system roots, only when it connects to an approved private destination (a host permission with `private_destinations`). Never used for public hosts. Startup stops when the file is unreadable or holds no certificate. |
| `EXTENSION_DEV_EGRESS_RESOLVE` | Unset | API | Development only; requires `ATTRICAT_DEVTOOLS=true`. Comma-separated `host=ip:port` (or `*.suffix=ip:port`) overrides that let the extension broker reach a local mock, such as `*.mock.test=127.0.0.1:9443`. They bypass the public-address check, so never set them in production. |
| `EXTENSION_DEV_EGRESS_CA_FILE` | Unset | API | Development only; requires `ATTRICAT_DEVTOOLS=true`. A PEM bundle the extension broker trusts in addition to the system roots, for a local mock's certificate. |
| `POSTGRES_DB` | `attricat` | Docker Compose | Local PostgreSQL database name. |
| `POSTGRES_USER` | `postgres` | Docker Compose | Local PostgreSQL user. |
| `POSTGRES_PASSWORD` | `postgres` | Docker Compose | Local PostgreSQL password. |
| `POSTGRES_PORT` | `5432` | Docker Compose | Host port mapped to PostgreSQL. |
| `WEB_PORT` | `5173` | Vite | Listener port for the development web app. |
| `SMTP_HOST` | `127.0.0.1` | API local development | Mailpit SMTP host. Outside `ATTRICAT_DEVTOOLS` and `ATTRICAT_DEMO_MODE`, the API refuses to start unless `SMTP_HOST`, `MAIL_FROM` and either `ATTRICAT_WEB_URL` or all of `PASSWORD_RESET_URL`, `WORKSPACE_INVITATION_URL` and `WORKSPACE_ONBOARDING_URL` are set. |
| `SMTP_PORT` | `1025` | API local development | Mailpit SMTP port; `just setup` sets it to the worktree-specific port. |
| `SMTP_TLS_MODE` | `starttls` | API | Required SMTP encryption mode: `starttls` or `implicit` in production. `disabled` is only for the trusted local Mailpit relay. Opportunistic TLS is rejected. |
| `SMTP_USERNAME` | Unset | API | Optional SMTP username; requires the `smtp_password` secret, and the password requires it. |
| `MAIL_FROM` | `Attricat <no-reply@attricat.local>` | API local development | Sender address for lifecycle email. |
| `PASSWORD_RESET_URL` | On `ATTRICAT_WEB_URL`, else local | API local development | Absolute web URL used in reset email; `just setup` uses the worktree's `WEB_PORT`. |
| `WORKSPACE_INVITATION_URL` | On `ATTRICAT_WEB_URL`, else local | API local development | Absolute web URL used for delivered existing-user workspace invitations. |
| `CLI_LOGIN_URL` | `/cli-login` on `ATTRICAT_WEB_URL`, else beside `WORKSPACE_INVITATION_URL` | API | The web page that approves `acli login`. See [Command-line login](authentication.md#command-line-login). |
| `WORKSPACE_ONBOARDING_URL` | On `ATTRICAT_WEB_URL`, else local | API local development | Absolute web URL used for delivered new-user onboarding links. |
| `MAILPIT_SMTP_PORT` | `1025` | Docker Compose | Worktree-specific host port mapped to Mailpit SMTP. |
| `MAILPIT_UI_PORT` | `8025` | Docker Compose | Worktree-specific host port for Mailpit's UI and REST API. |
| `JAEGER_OTLP_GRPC_PORT` | `4317` | Docker Compose | Worktree-specific host port for Jaeger's OTLP/gRPC receiver. |
| `JAEGER_UI_PORT` | `16686` | Docker Compose | Worktree-specific host port for Jaeger's trace UI. |
| `S3_ENDPOINT` | Required | API, file worker, migrate | Absolute HTTP(S) URL for the S3-compatible endpoint. Local development uses RustFS. |
| `S3_REGION` | Required | API, file worker, migrate | S3 signing region. |
| `S3_BUCKET` | Required | API, file worker, migrate | Existing bucket used for catalog objects. Local startup creates it. |
| `S3_ACCESS_KEY_ID` | Required | API, file worker, migrate | S3 access key ID. Its secret half is the `s3_secret_access_key` secret. |
| `S3_FORCE_PATH_STYLE` | `false` | API, file worker, migrate | Strict `true`/`false` setting for S3 path-style addressing. Set `true` for local RustFS. |
| `S3_UPLOAD_TIMEOUT_SECONDS` | `30` | API, file worker, migrate | Positive timeout for object uploads and deletes. A multipart upload applies it to each request: initiation, every part, and completion. |
| `S3_DOWNLOAD_TIMEOUT_SECONDS` | `30` | API, file worker, migrate | Positive timeout for object downloads and bucket readiness. |
| `FILE_UPLOAD_MAX_BYTES` | `52428800` | API | Positive request-level byte limit for each streamed upload. A file attribute may set a lower `max_bytes` policy. |
| `FILE_UPLOAD_MAX_FILES` | `10` | API | Positive request-level number of file parts. A `cardinality: one` attribute accepts exactly one. |
| `FILE_WORKER_ID` | Random process UUID | File worker | Stable identifier written with claimed jobs. |
| `FILE_WORKER_POLL_MILLISECONDS` | `500` | File worker | Delay before polling an empty durable-job queue again. A free slot is refilled as soon as a job finishes. Queue metrics are refreshed during idle polls. |
| `FILE_WORKER_CONCURRENCY` | `4` | File worker | Jobs one process runs at once, from 1 to 32. The worker's database pool holds two connections per job plus two. Each running image job keeps up to `FILE_WORKER_MAX_PIXELS` decoded pixels in memory, so size this to the host. Add processes to scale further; claims never contend. |
| `FILE_WORKER_OPERATIONS_BIND_ADDR` | `127.0.0.1:3001` | File worker | Private listener for `/health/live`, dependency-aware `/health/ready`, and `/metrics`. A non-loopback address requires the `file_worker_metrics_token` secret. |
| `FILE_WORKER_MAX_PIXELS` | `40000000` | File worker | Maximum decoded image pixels accepted for processing. |
| `FILE_WORKER_MAX_ATTEMPTS` | `5` | File worker | Attempts before a job becomes terminally failed. |
| `FILE_DELETE_GRACE_SECONDS` | `86400` | File worker | Delay between an unreferenced file being soft-deleted and its object purge. |
| `FILE_SCANNER` | `none` | API, file worker | Malware scanner new uploads wait for: `none` or `clamd`. Set the same value for both processes. See [Malware scanning](#malware-scanning). |
| `FILE_SCAN_CLAMD_ADDRESS` | Required with `clamd` | API, file worker | `host:port` of a ClamAV `clamd` daemon listening on TCP. |
| `FILE_SCAN_TIMEOUT_SECONDS` | `60` | API, file worker | Longest one scan may take, from 1 to 3600. A scan that takes longer waits and is tried again. |
| `CLAMD_PORT` | `3310` | Docker Compose | Worktree-specific host port of the local ClamAV daemon that `just clamav` starts. |
| `ATTRICAT_E2E_FIXTURE_EMAIL` | Unset | API test environments | Optional test fixture user email. It takes effect only when paired with the `e2e_fixture_password` secret; do not set either in production. |
| `RUSTFS_PORT` | `9000` | Docker Compose | Worktree-specific host port for the local RustFS S3 API. |
| `RUSTFS_CONSOLE_PORT` | `9001` | Docker Compose | Worktree-specific host port for the local RustFS console. |
| `REDIS_PORT` | `6379` | Docker Compose | Worktree-specific host port for the local Redis that `just dev` starts. The API uses it only with `CACHE_BACKEND=redis`. |


### Choosing the agent provider API

Keep the default, `chat_completions`, for providers and models that offer
Chat Completions with function tools, which most OpenAI-compatible providers
do. Set `LLM_API=responses` for a reasoning model that cannot turn reasoning
off and rejects function tools with Chat Completions; its provider must offer
the Responses API at `LLM_BASE_URL`. The choice is the deployment's, never
inferred from the model's name.

With the Responses API, requests stay stateless (`store: false`) and never
refer to an earlier response. When `LLM_REASONING_EFFORT` is set, Attricat
asks for the model's reasoning back encrypted; when the model reasons before
calling a tool, Attricat keeps that reasoning with the run's tool-call
message, as the provider returned it, and sends it back with the tool's result
in the next request. It is never shown to users or given to tools or
extensions, and conversation retention removes it with its message.

Both APIs bound what a reply may carry by what Attricat keeps of it: 32 KiB of
text, 32 tool calls of up to 16 KiB of arguments each, 64 KiB per streamed
event (larger for the Responses API's final event, which repeats the reply),
and 1 MiB of encrypted reasoning. A reply over one of these fails the run with
`provider_response_too_large`. A stream has no limit on its total size, since
most of it is per-token framing; `LLM_REQUEST_TIMEOUT_SECONDS` bounds how long
it may take.
## Secrets

Secrets are never read from environment variables, where they would show in
`docker inspect`, process listings and crash reports. Each is one file in
`ATTRICAT_SECRETS_DIR`, which is how Docker and Compose mount secrets
(`/run/secrets/<name>`). Trailing line breaks are not part of the value, and a
missing or empty file leaves an optional secret unset. A secret file that
exists but cannot be read stops startup.

| Secret file | Default | Used by | Purpose |
| --- | --- | --- | --- |
| `database_url` | Required | API, file worker, migrate | PostgreSQL connection string, including its password. |
| `s3_secret_access_key` | Required | API, file worker, migrate | S3 secret access key paired with `S3_ACCESS_KEY_ID`. Do not log or expose it. |
| `smtp_password` | Unset | API | SMTP password, paired with `SMTP_USERNAME`. |
| `llm_api_key` | Unset (agents unavailable) | API only | API key for the OpenAI-compatible agent provider. Never send, persist, or log it. |
| `redis_url` | Unset | API | Redis URL, required when `CACHE_BACKEND=redis`. It is a secret because it usually carries the Redis password. `redis://` and TLS `rediss://` (rustls, platform root certificates) are supported, as are the `valkey` schemes and the `-cluster` and `-sentinel` forms. |
| `extension_credential_key` | Unset | API | 32 random bytes, base64-encoded, that encrypt extension connection credentials (client secrets, refresh and access tokens, device codes) and extension secrets with AES-256-GCM. Without it extension connections and secrets cannot be created or used. Keep it stable: rotating it makes stored credentials and secrets unreadable, so operators must reconnect and set secrets again. `just setup` writes a local one. |
| `identity_provider_credential_key` | Unset | API | 32 random bytes, base64-encoded, that encrypt workspace identity provider client secrets. With `ATTRICAT_WEB_URL` it turns on provider sign-in; required with an explicit `OIDC_CALLBACK_URL`. Changing it makes stored secrets unreadable, so workspaces must enter them again. |
| `two_step_credential_key` | Unset | API | 32 random bytes, base64-encoded, that encrypt the TOTP secrets of [two-step login](authentication.md#two-step-login) with AES-256-GCM. Two-step login is unavailable without it (`503 two_step_unavailable`). Changing it makes stored secrets unreadable, so every user of two-step login must have it reset by the operator. `just setup` writes a local one. `deploy/compose.yml` does not mount it, so existing deployments need no new file. |
| `api_metrics_token` | Unset (`/metrics` closed) | API | Bearer token of the API's `/metrics`. Metrics cover every workspace, so sessions and personal tokens are refused. |
| `operator_api_token` | Unset (operator API off) | API | Bearer token, at least 32 bytes, of the [operator API](api.md#operator-api), which creates workspaces. Startup stops on a shorter value. Keep it out of `ATTRICAT_TOKEN`. |
| `bootstrap_owner_password` | Unset | API | Optional one-time local password for a newly bootstrapped owner. It is hashed before persistence and never updates an existing credential. Required by `ATTRICAT_SAMPLE_ACCOUNTS` and `ATTRICAT_DEMO_MODE`. |
| `e2e_fixture_password` | Unset | API test environments | Test fixture user password paired with `ATTRICAT_E2E_FIXTURE_EMAIL`; never provide it in production. |
| `file_worker_metrics_token` | Unset on loopback | File worker | Bearer token for `/metrics`; required at startup when the operations listener is not loopback. |

Startup refuses the environment variables that carried these secrets before
(`S3_SECRET_ACCESS_KEY`, `SMTP_PASSWORD`, `LLM_API_KEY`, `REDIS_URL`,
`ATTRICAT_BOOTSTRAP_OWNER_PASSWORD`, `ATTRICAT_E2E_FIXTURE_PASSWORD` and
`FILE_WORKER_METRICS_TOKEN`), so a credential is never silently ignored.
`DATABASE_URL` is the exception: SQLx tooling and tests still read it, so the
binaries ignore it. `just setup` moves any of them it finds in `.env` into
`.secrets`.

Locally, `just setup` writes `database_url`, `s3_secret_access_key`,
`redis_url` and `bootstrap_owner_password` (`test`). To enable agents, write
the provider key to `.secrets/llm_api_key`:

```sh
printf '%s\n' 'sk-…' > .secrets/llm_api_key
```

## Coordinator leadership

The rule-schedule, workflow-schedule and extension-intake coordinators each run
on one API replica at a time. Their sweeps are idempotent, so this saves work
rather than guarding correctness. The leader holds a PostgreSQL session
advisory lock on a dedicated connection opened outside the request, task and
maintenance pools; the lock is released when that connection closes, including
when the process dies.

- Each API process may hold up to three extra connections, one per coordinator
  it leads. Include them when sizing `max_connections`.
- A non-leader opens a short-lived connection every 5 seconds per coordinator
  to try the lock, so a replacement leader takes over within about 5 seconds.
  The leader checks its lock connection every 30 seconds.
- Session advisory locks need a session-pinned connection. Point
  `DATABASE_URL` at PostgreSQL directly or at a pooler in session mode;
  PgBouncer transaction pooling is not supported.

## Durable API task queue

The `tasks` table is the durable delivery envelope for the API-owned task queue. Its
initial closed registry is reserved for agent runs, domain-event deliveries, workflow
runs, rule runs, and blueprint migration batches. Task payloads are small reference
objects only; diagnostics intentionally exclude them. Agent runs, extension-event
deliveries, workflow runs, rule runs, and blueprint migration batches are all executed
by the supervised worker. On shutdown it stops claiming, lets registered handlers
heartbeat through the configured grace period, then allows unfinished leases to expire.
File processing is excluded and continues to use its separate file-worker configuration
and `file_processing_jobs` table.

## Data retention

The API's maintenance worker runs a bounded retention sweep every
`RETENTION_SWEEP_INTERVAL_SECONDS`. Each table family has a
`purge_<family>_batch` repository method in
`crates/repository/src/repository/retention.rs`. A batch is one transaction
that locks at most `RETENTION_BATCH_ROWS` expired rows with
`FOR UPDATE SKIP LOCKED`, deletes them and their dependent rows, and runs under
`SET LOCAL statement_timeout = '2s'` and `lock_timeout = '1s'`. The worker
runs one batch per family in turn until every family is drained or
`RETENTION_SWEEP_BUDGET_SECONDS` runs out, so one backlog cannot starve the
others. A failed batch is logged, and that family retries on the next tick.
Invalid values stop startup. Day counts must be positive integers.

| Setting | Default | Deletes |
| --- | --- | --- |
| `RETENTION_SWEEP_INTERVAL_SECONDS` | `60` | How often the sweep starts, 1 to 86400. |
| `RETENTION_SWEEP_BUDGET_SECONDS` | `10` | Longest one sweep runs, 1 to 3600, and at most the interval. |
| `RETENTION_BATCH_ROWS` | `1000` | Most rows one batch deletes per table, 1 to 10000. Every batch statement still has a 2-second timeout, so prefer a longer budget to much larger batches. |
| `ATTRIBUTE_VALUE_HISTORY_RETENTION_DAYS` | `90` | Archived attribute values. Current values are never touched. |
| `TASK_RETENTION_DAYS` | `7` | Succeeded and cancelled task envelopes, and dead letters a replay has superseded. Queued and leased envelopes, and each subject's latest dead letter, stay until their run is purged; event-delivery envelopes (every generation) go with their delivery. |
| `RULE_RUN_RECORD_RETENTION_DAYS` | `7` | Completed and cancelled record-scoped rule runs. |
| `RULE_RUN_RETENTION_DAYS` | `90` | Completed and cancelled full rule runs, and dead-lettered runs of either scope. Each rule version keeps its latest run and its latest completed full dry run (the enable gate). Findings keep their resolution; `resolved_by_run_id` becomes null. |
| `WORKFLOW_RUN_RETENTION_DAYS` | `90` | Terminal workflow runs, their action progress and envelopes. |
| `EXTENSION_OPERATION_RUN_RETENTION_DAYS` | `90` | Terminal extension operation runs whose outputs have already expired (`outputs_expired`), with their artifacts, HTTP transfers, staging and record links. Runs with an unfinished upload or output chunk wait. |
| `AGENT_RUN_EVENT_RETENTION_DAYS` | `90` | Stream events (`agent_run_events`) of finished agent runs. Runs, tool calls and messages stay with their conversation. |
| `FILE_PROCESSING_JOB_RETENTION_DAYS` | `30` | Completed and failed metadata jobs. Purge jobs stay: a completed one stops the file from being queued for purging again, and a failed one is evidence of a purge that cannot finish. |
| `SOLUTION_PACK_CHECK_RUN_RETENTION_DAYS` | `90` | Manual check runs and their results. Each application keeps its post-apply run and its latest run. |
| `DOMAIN_EVENT_RETENTION_DAYS` | `90` | Domain events that every consumer in the workspace has passed (`sequence <= min(watermark)`) and whose deliveries all completed, with those deliveries and their envelopes. Events with a pending, leased or dead-lettered delivery stay, so replay always works, and so does each workspace's newest event. Workflow runs keep their `trigger_event` copy; `trigger_event_id` becomes null. |
| `BROWSER_SESSION_RETENTION_DAYS` | `7` | Sessions that expired or were revoked (including rotated ones) this long ago. |
| `USER_ACTION_TOKEN_RETENTION_DAYS` | `7` | Verification, password-setup and password-reset tokens consumed, revoked or expired this long ago. |
| `WORKSPACE_INVITATION_RETENTION_DAYS` | `30` | Unaccepted invitations that expired or were revoked this long ago, with their onboarding rows. Accepted invitations stay. |
| (none) | | Login, password-reset and workspace-discovery rate-limit rows whose 15-minute window has ended. |
| (none) | | Extension handler outcomes (`extension_handler_outcomes`) last updated 30 days ago: rejected and exhausted ones, and those of a dead-lettered delivery. Outcomes of an open delivery stay, so a late retry never runs a completed handler again. An event's outcomes also go when the event is purged. |
| (none) | | Public extension file links (`extension_file_links`) that expired more than a day ago. |
| (none) | | Browser authorizations of extension connections (`extension_authorization_requests`) that expired without completing; the connection stays. |
| (none) | | Keyed extension export retry requests (`extension_export_retry_requests`) after 7 days. |
| (none) | | Payloads kept by extension webhook endpoints (`extension_webhook_receipts`) after 7 days. Their `webhook.received.v1` deliveries have settled or dead-lettered by then; a handler that reads one later gets `null`. |
| `WORKSPACE_EXPORT_RETENTION_DAYS` | `7` | Finished [workspace export](workspace-exports.md) archives, this many days after they were written, 1 to 90. The export stays listed as `expired`; unfinished uploads of failed exports are aborted on the same sweep. |
| `AUDIT_EVENT_RETENTION_DAYS` | Unset | Audit events and their value changes. Unset keeps them forever. |
| `READ_NOTIFICATION_RETENTION_DAYS` | Unset | Read notifications. Unread ones are never deleted. Unset keeps them forever. |

Some data is never swept: agent conversations with their messages,
attachments, runs and tool calls; record status transitions and approvals;
file-reference history; extension annotation revisions; blueprint migration
batches; connector job definitions; and lexicon entries, which have no
per-workspace limit. These are user content, control evidence or definitions.

Each workspace's event scan is bounded by its slowest consumer's watermark and
its newest event, so a lagging consumer only holds back its own workspace. A
consumer row that no longer runs (an extension runtime that was turned off, a
renamed handler) freezes that bound: delete its `event_consumers` row and
deliveries. The scan resumes where the previous batch stopped
(`domain_event_retention.scan_after_sequence`) and examines at most
`RETENTION_BATCH_ROWS` events per workspace, so events held by a dead letter
cost one pass per cycle. They stay until the delivery is replayed; alert on
dead letters. `domain_event_retention.purged_through_sequence` records the
highest purged sequence: an extension change-feed cursor issued before a purge
passed it is rejected as expired, and the extension must take a new snapshot.
A change-feed read without a cursor starts at the oldest retained event, and a
newly subscribed extension event type's historical-gap delivery sees only the
retained window.
A manual rule, workflow or extension run whose idempotency key was purged runs
again if a client reuses that key.

Each family reports `attricat_retention_rows_purged_total{family}`,
`attricat_retention_cleanup_total{family,outcome}` (`success`, `failed` or
`budget_exhausted`) and `attricat_retention_cleanup_duration_seconds{family}`.
Batch latency against large tables is recorded in
[`perf/retention.md`](../perf/retention.md).

## Agent provider

Agents are disabled when the `llm_api_key` secret is absent or blank; ordinary
catalog API startup continues. Provide the key only as that secret file, and the
base URL and model only in the API process environment, never in browser
configuration or source control. The provider is OpenAI Chat-Completions compatible. The API validates
the URL and bounded timeouts at startup, logs only whether agents are
available, and stores provider base URL/model snapshots—not credentials—in
durable agent records.

An enabled provider receives the conversation history and bounded catalogue
results needed to answer it, including attachments as described below. Choose a
provider and retention policy suitable for that data. Agent access requires the
`agents.run` permission. Read-only tools execute automatically; all writes
pause for a durable human approval. Approval is not a
permission bypass: the initiating user is re-authorized when an approved write
resumes. Restrict this permission to trusted operators and review each proposed
input and change summary.

### macOS LiteLLM loopback proxy

On macOS, local-network privacy or firewall policy can allow `curl` to reach a
LAN-hosted LiteLLM instance while denying the Rust API binary with `No route to
host`. This is a host networking issue, not an invalid `LLM_BASE_URL`. For
local development, route the API through the included Node-based loopback proxy
instead:

```sh
# .env
LLM_UPSTREAM_BASE_URL=http://192.168.1.100:4000/v1
LLM_LOOPBACK_PROXY_PORT=4010
LLM_BASE_URL=http://127.0.0.1:4010/v1

# In another terminal, alongside the development stack
set -a; source .env; set +a
node scripts/litellm-loopback-proxy.mjs
```

The proxy listens only on `127.0.0.1`, forwards streaming Chat Completions
requests unchanged to `LLM_UPSTREAM_BASE_URL`, and does not log provider
credentials or request bodies. Keep it running while the API is running. Fix
the host networking policy instead of using this development workaround in a
deployed environment.

### Attachment forwarding

Every provider request contains the complete stored conversation history, so an
attachment is considered again on every run and tool-call round while its
message remains in that history. For each conversation-message attachment, the
provider always receives a text record containing its display filename, MIME
type, and Attricat file ID. It does **not** receive the object-store key, a
signed download URL, checksum, or byte size.

The original file bytes are forwarded only when the attachment's MIME type
starts with `image/` and both its recorded size and bytes read from private
object storage are at most 5 MiB (5,242,880 bytes). Those bytes are sent as a
base64 `data:` image URL alongside the text record. PDF, Word (`.docx`) and
Excel (`.xlsx`) attachments are sent as their extracted text (see
[Document text](#document-text)) when it is at most 16,000 characters; a longer
document is sent as an outline of its pages or sheets, and the agent reads it
with `read_file`. Other non-image attachments, images over the limit, and
images that cannot be read are not sent as file content; they remain
represented by the filename, MIME type, and file ID (an unreadable eligible
image or document is additionally marked as unreadable in the text record).
The 5 MiB threshold is fixed, not configurable. A message accepts at most 16
attachments.

The provider can also request a workspace file through a read-only tool. A
successful `view_image` tool result sends an image display variant, or the
original if no display variant is available, only when it is at most 1 MiB;
otherwise it sends the tool result metadata without image bytes. A successful
`read_file` result sends a window of a UTF-8 text file (up to 1 MiB) or of a
document's extracted text: at most 40,000 characters and 64 KiB from the
requested character `offset`, optionally limited to one PDF page, page range or
Excel sheet (`section`). These tool results include the requested file ID,
filename, MIME type, and where the next window starts. Both tools read files
linked to records the user can read, and files the user attached to their own
conversation messages.

### Document text

The file worker extracts the text of every uploaded PDF, Word and Excel file
in a `text_extraction` job, separate from the file's metadata job, and stores it
as the file's `text` variant (JSON with one section per PDF page, Excel sheet,
or Word document body). `file_text_extractions` records the extractor version
that produced it, or why there is no text: `encrypted`, `no_text_layer`
(scanned PDFs; there is no OCR), `too_large`, `malformed`, `unsupported` or
`timed_out`. A file whose text cannot be extracted stays usable; a failed text
job never changes the file's status. Word headings, lists and tables become
Markdown; Excel rows become tab-separated values of the values Excel last
calculated, not formulas.

Extraction is bounded: 25 MiB source files, 64 MiB per unzipped Office part and
256 MiB per Office file, 2,000,000 characters of text, 10,000 rows and 200
columns per sheet, 2,000 PDF pages, and 60 seconds. Each reconciliation queues
text extraction for documents uploaded before it existed, or extracted by an
older extractor version, in batches; documents whose last text job failed, or
whose extraction timed out, are retried once job retention removes that job. Until the worker has run, the
agent and smart fill extract a document's text on demand without storing it.
When `read_file` targets a document whose stored extraction failed, it fails
with the tool error code `document_text_unavailable`.

Attricat retains conversation messages and their attachment records (file ID,
display filename, MIME type, byte size, and status) and keeps referenced file
objects according to the file-retention policy below. It does not retain raw
provider response bodies or provider credentials. The configured provider
receives the transmitted content; whether it logs, retains, or uses that data
is governed by that provider's account, API terms, and retention controls.

Agent safety limits are fixed in the API's shared agent configuration: a 32 KiB
user message, 512-byte conversation title and model name, 16 attachments per
message, 5 MiB inline image attachment, 64 KiB serialized tool result, eight
tool-call rounds per run, 64 KiB total provider response and undrained SSE
frame buffers, 32 KiB assistant text, 16 KiB tool arguments, and 32 provider
tool calls per response. The maximum provider request/run timeout remains one
hour. Provider failures, malformed responses, unknown tools, invalid tool arguments,
and tool-round exhaustion are recorded as failed durable runs; provider
response bodies and credentials are not retained. Schedules use six-field UTC cron expressions.
An occurrence that overlaps a queued, running, or approval-waiting run is
recorded as skipped rather than executed concurrently.

## Local mail and object storage

Mailpit is a local-development and E2E adapter only; it is not production mail
configuration. Source `.worktree` after `just dev`, open
`$MAILPIT_UI_URL` for manual inspection, and use its REST API
for E2E mailbox retrieval. Production SMTP requires `SMTP_TLS_MODE=starttls`
or `implicit`; `disabled` is restricted to an unauthenticated trusted local relay. Startup rejects credentials with `disabled` and also rejects a `SMTP_USERNAME` without the `smtp_password` secret, or the reverse. See
[Deployment](../apps/docs/src/content/docs/operate/deployment.md) for rollout, rotation, and recovery.

A failed durable job can be returned to the queue by an operator with
`cargo run -p api --bin file-worker -- --retry <job-uuid>`. The command resets
its attempt counter only when the job is terminally failed.

RustFS is a local-development S3-compatible adapter, replacing the deprecated
MinIO local stack. It is not a production provider selection: production uses
the same generic `S3_*` settings and `s3_secret_access_key` secret for its
chosen S3-compatible service. The
local bucket is initialized as `attricat-files`; open `$RUSTFS_UI_URL` after
sourcing `.worktree` to inspect it. Back up PostgreSQL file metadata
and the configured bucket together once file uploads are enabled.

## File storage operations

The API process streams multipart parts to private temporary files, verifies the
file signature and immutable blueprint policy, then streams the staged object to
S3. It does not return object-store URLs or accept object keys from clients.
The file worker reads originals for processing, writes generated variants, and
deletes objects. Authorized downloads through the API also read originals and
variants. Give API and worker credentials
only the minimum bucket permissions (`PutObject`, `GetObject`, `DeleteObject`,
`AbortMultipartUpload`, and `ListBucket`); keep the bucket private and
terminate TLS at the S3 endpoint. Files of 8 MiB or more upload as multipart
uploads, which are aborted when any part or the completion fails or times out,
or the upload is cancelled. The startup and readiness check lists at most one
key. The S3 client honours the standard `HTTP_PROXY`, `HTTPS_PROXY`,
`ALL_PROXY` and `NO_PROXY` environment variables (or their lowercase forms);
set `NO_PROXY` to the S3 host when a proxy is configured for other traffic but
must not carry object-store requests.

Uploaded files are retained while referenced. A record's value history doesn't
count as a reference: once a file leaves its last value it is purged like any
other, and `GET /records/{id}/changes` lists it in that change's
`deleted_file_ids`. Conversation uploads have a
15-minute pending-attachment window, so reconciliation does not delete them
between the upload response and message creation. Attaching a file clears that
window in the same transaction as its attachment record. Never-attached uploads
become ordinary unreferenced files after the window expires. Reconciliation then
marks them deleted and schedules their purge after `FILE_DELETE_GRACE_SECONDS`
(one day by default). This is a grace period, not a backup policy: restore a
file by recreating its reference before the purge is claimed. Back up and
restore the PostgreSQL database and the S3 bucket as one consistent unit.
Restoring only one can leave metadata without objects or orphaned objects; run
the worker afterwards to reconcile the restored state.

RustFS is the supported local and E2E S3-compatible adapter. It is deliberately
configured through the same S3 client and `S3_*` settings used in production, so
provider compatibility is exercised without making MinIO a development
requirement.

## Malware scanning

Uploads are not scanned for malware unless `FILE_SCANNER` names a scanner, so
an installation that sets nothing behaves as before. ClamAV's `clamd`, reached
over TCP, is the supported scanner. Set the scanner settings on the API and
the file worker alike: the API holds new uploads for the scan and the file
worker runs it.

With a scanner configured, every new file waits as `scanning` until the file
worker finds it clean. That covers uploads to records, files staged before a
record exists, conversation attachments, files chosen for extension actions,
avatars, files extensions attach to records, and solution-pack sample files.
While it waits, a file:

- cannot be downloaded, and agents and extensions cannot read it
  (`file_scan_pending`, 409);
- gets no thumbnails, display images or extracted text, which are made only
  after the scan;
- cannot be claimed by a record create, linked to another record, attached to
  a conversation message, or used as an extension action's input
  (`file_scan_pending`). An upload made directly to an existing record's file
  attribute is listed in that attribute at once, marked as being checked.

The web app shows such a file as being checked for malware, and a record
create waits for its staged files' scans before saving.

A clean file is processed like any upload. A file the scanner finds infected
becomes `infected`: its stored objects are deleted, it is never served (a
download or attachment attempt fails with `file_infected`, 422), and the web app
shows it with that error. The detection is recorded in the audit log as
`file.malware_detected`, with the scanner's signature name, the file's name,
type, size and SHA-256 digest, and its uploader when the upload was bound to
one. An infected file referenced by a record value stays listed there, so
people see why it is unavailable, until someone removes it; reconciliation
then reclaims it like any other unreferenced file.

Scanner outages never lose files. A scan whose scanner is unreachable or that
exceeds `FILE_SCAN_TIMEOUT_SECONDS` waits and is retried by the durable
`malware_scan` job, with a backoff starting at 5 seconds and doubling to at
most 5 minutes; outages do not use up `FILE_WORKER_MAX_ATTEMPTS`. Time spent
waiting does not shorten a staged or conversation upload's window to be
claimed: a clean scan restarts it. A file the scanner answers about but cannot
scan, for example one larger than clamd's `StreamMaxLength`, spends an attempt;
after the last one the job is failed and the file stays `scanning` (never
released unscanned) until an operator fixes the cause and runs
`file-worker --retry <job-uuid>`. Set clamd's `StreamMaxLength` to at least
`FILE_UPLOAD_MAX_BYTES`. A file worker without a scanner leaves scan jobs
waiting, so set `FILE_SCANNER` on the worker before the API.

Files stored before scanning was enabled are not scanned and stay available.
Turning scanning off again leaves files that are still `scanning` held until
a worker with a scanner checks them.

The file worker reports the scanner on its operations listener:

- `/health/ready` fails while the configured scanner does not answer a
  `PING`, and `attricat_file_scanner_ready` is `1` or `0` accordingly.
- `attricat_file_malware_scans_total{outcome}` counts scans by outcome:
  `clean`, `infected`, `unavailable`, `timed_out`, `refused` or
  `storage_error`.
- `attricat_file_malware_scan_duration_seconds` is a histogram of scan time.
- `attricat_file_malware_scan_pending` and
  `attricat_file_malware_scan_oldest_age_seconds` count the files waiting and
  how long the oldest has waited. Alert on the age: it grows during an outage.

To try scanning locally, run `just clamav`, which starts the `clamav` service
of `apps/api/compose.yml` on `$CLAMD_PORT`. Its first start downloads
signatures and takes a few minutes. Then add to `.env`:

```sh
FILE_SCANNER=clamd
FILE_SCAN_CLAMD_ADDRESS=127.0.0.1:$CLAMD_PORT  # the port from .worktree
```

and restart `just dev`. Uploading the harmless
[EICAR test file](https://www.eicar.org/download-anti-malware-testfile/) as a
`.txt` file shows the rejection.

## Request authorization

Most catalog API routes require either an active browser session or a personal
API token with the relevant permission. Public routes include the health probes,
authentication discovery/login, password reset, and onboarding completion;
private monitoring routes have their own access rules. The API checks the
credential's workspace and grants for each request; missing or invalid
credentials return `401`, while a valid identity without the required grant
returns `403`. Unsafe **cookie-authenticated** requests also require the
`X-Attricat-Csrf` synchronizer token.

Browser sessions are scoped to the workspace resolved from the submitted login
identifier. Clients do not provide a workspace UUID or tenancy header.

The CLI resolves its API URL in this order: `--server`, then
`ATTRICAT_API_URL` from the environment or worktree `.env`, then
`http://127.0.0.1:3000/api`. See [the CLI guide](cli.md#start-locally).

The API validates the seven `EVENT_DISPATCHER_*` settings above during startup;
zero, non-integer, out-of-range, or an unrepresentable
`EVENT_DISPATCHER_MAX_ATTEMPTS` stops startup. They tune the internal at-least-once event dispatcher only. See
[Domain eventing](eventing.md) for delivery, retry, and operator behavior.

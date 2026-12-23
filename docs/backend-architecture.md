# Backend crate architecture

The API is a composition application built from focused workspace crates. The split keeps changes to HTTP handlers, domain contracts, solution-pack planning, agent execution, persistence, object storage, workers, and the Wasmtime host in separate Cargo compilation units.

## Dependency direction

```text
apps/api → attricat-http → attricat-agent-runtime → attricat-workers
                    │                 │                   │
                    └→ attricat-extension-runtime ─────────┘
attricat-workers → attricat-repository → attricat-solution-pack
                       │                         │
                       ├→ attricat-storage         └→ attricat-extension-manifest
                       ├→ attricat-domain
                       ├→ attricat-events
                       ├→ attricat-extension-registry → attricat-extension-manifest
                       └→ attricat-cache ←── attricat-extension-runtime
```

Arrows point to dependencies and show key edges, not every edge; both runtime crates also depend directly on the repository and storage, and `apps/api` builds the configured cache.

`attricat-solution-pack` depends on extension manifest contracts, never the reverse. `attricat-storage` is an independent object-store port and S3 adapter. `attricat-cache` is a leaf: it knows nothing about the catalog, and the repository decides what is cached under which key (see [Caching](caching.md)). Both the agent runtime and the extension runtime depend on the generic task-handler contract in `attricat-workers`; workers depend on neither. This keeps the graph acyclic while allowing each runtime crate to provide its own task-handler adapter. HTTP depends on the agent runtime for provider-backed endpoints and configuration.

No library crate may depend on `api`. `apps/api` alone owns process startup, database migration embedding, concrete dependency construction, and the `api` and `file-worker` binary names.

## Ownership

| Crate | Responsibility | Heavy dependency isolated here |
| --- | --- | --- |
| `attricat-domain` | Domain DTOs, account value objects, agent/task contracts, and product safety limits | — |
| `attricat-events` | Versioned event envelopes, names, and validation | SQLx row decoding only |
| `attricat-extension-manifest` | Extension manifests, archive validation, and containment policy | archive codecs |
| `attricat-extension-registry` | Trusted registry index discovery and release resolution from GitHub | Reqwest |
| `attricat-solution-pack` | Solution-pack contracts, archive/sample-data validation, and pure planning | image/archive codecs |
| `attricat-repository` | SQLx repository, transactional application services, registry and installer coordination | SQLx/Reqwest |
| `attricat-storage` | Object-store interface, S3 adapter, storage configuration | rust-s3 |
| `attricat-cache` | Query cache (process-memory L1, optional Redis L2), shared rate limits, cache configuration | Moka/fred |
| `attricat-workers` | Task/event supervision and workflow/rule/file execution | image/EXIF clients |
| `attricat-agent-runtime` | Agent provider, tools, execution, and task handler | provider clients |
| `attricat-extension-runtime` | Wasmtime component host and WIT bindings | Wasmtime |
| `attricat-http` | Axum routes, authentication, transport limits, mail delivery, and request telemetry | Axum/OTLP/Lettre |
| `api` | Startup, migrations, dependency injection, compatibility re-exports | composition only |

The facade intentionally preserves historical paths such as `api::model`, `api::repository`, `api::solution_packs`, `api::agent_worker`, and `api::http`. New library code should import the owning crate directly. These re-exports can be removed only as a separately reviewed compatibility change.

## Repository scopes and maintenance

`AttricatRepository` carries a mandatory workspace scope. `SystemRepository`
(`AttricatRepository<SystemScope>`) exposes authentication, explicit-scope identity
operations, bootstrap, and process-level queue/maintenance operations, but cannot
call workspace data methods. Derive a workspace repository from the authenticated
workspace or claimed task before accessing catalog data. There is no fallback to
the bootstrap workspace.

Every statement on a table with a `workspace_id` column filters by it, or
names why it cannot in a `// no-workspace-filter: <reason>` comment; the
`workspace_sql_filters` test enforces this. See
[Workspace filters](database.md#workspace-filters).

`for_workspace` shares the bounded pool and performs no SQL. Provision default
contexts explicitly with `initialize_workspace`; startup repairs existing active
workspaces once, rather than attempting writes during every request. Transaction-owning
helpers must reuse the caller's connection instead of acquiring another pool slot.

Workers poll execution and lease renewal concurrently through
`attricat-workers`' `heartbeat::with_heartbeat`. Do not await database renewal
inside a selected timer branch: that stops polling the job, which may hold the
lock or pool connection renewal needs. Lease loss drops the execution future
before cleanup runs. This does not replace transactional task fencing at each
mutation's commit boundary.

History retention runs periodically in bounded transactions. File uploads commit
durable object-key intents before S3 writes and consume them in the same
transaction as file persistence. Unfinished intents become cleanup work after the
request deadline plus one hour. Cleanup claims fence late finalization, retry
failed S3 deletions, and survive cancellation and process restarts. Do not delete
objects on an ambiguous database-commit error.

## Authorization mutation locking

Role and membership mutations take the workspace's `FOR NO KEY UPDATE` lock
before locking roles, memberships or credentials. Invitation acceptance,
onboarding and browser-session renewal use the same outer lock. In particular,
renewal must acquire it before the old session row; otherwise a concurrent
revocation can miss the replacement inserted after its SQL statement snapshot.
Recheck management permission, ownership and
delegated permissions on the transaction's connection after acquiring the locks;
preflight checks alone cannot authorize a mutation after a concurrent role edit
or ownership transfer. Keep this ordering when adding authority-changing paths.
The workspace lock serializes these mutations without blocking unrelated
foreign-key checks.

## Stable assets

- SQL migrations remain under `apps/api/migrations`; `api::MIGRATOR` embeds that directory and SQLx CLI commands keep the same source path.
- The extension host WIT contract (`attricat:host`) is owned by `crates/extension-runtime/wit-host`; released snapshots in `crates/extension-runtime/wit-released` are frozen.
- HTTP routes, JSON representations, event contracts, CLI behavior, configuration names, and deployed binary names are compatibility boundaries.
- Database migrations remain declarative. Authorization, validation, transitions, audit, retention, and retries remain explicit Rust code and transactions.

## Named values

Never write a domain value as a bare literal in more than one place. Give it
one name and refer to that name everywhere:

- Closed sets (permission codes, attribute value types, run and installation
  states, resource kinds) are enums declared with `attricat_domain::code_enum!`,
  which provides `as_str`, `parse`, `TryFrom<String>`, serde and `codes()` for
  JSON Schema lists. Shared concepts live in `attricat_domain` (`permissions`,
  `value_type`, `states`, `attribute_options`). Decode database rows into them
  with `#[sqlx(try_from = "String")]`, scalar and tuple queries with
  `stored_code`, and `match` exhaustively instead of comparing strings.
- Single values (limits, sizes, durations, default codes, cache-control
  headers) are `const`s named for what they bound, next to related constants,
  with a doc comment when the reason is not obvious. Write durations in their
  unit (`Duration::from_secs`, `TimeDelta::hours`) rather than as computed
  seconds.
- HTTP status codes use `StatusCode` constants, not integers.

Literals are fine where they are the wire format itself: JSON keys, JSON
Schema keywords, SQL text, and a value used exactly once whose meaning is
plain from its surroundings.

## Error codes

Clients and agents act on an error's `code`, and the web app translates
errors by it, so a code is part of the API contract:

- Every failure a client can see has a code in `ErrorCode`
  (`crates/repository/src/repository/error_codes.rs`), including the HTTP
  layer's transport codes. After adding one, run `just contracts` to refresh
  `contracts/api-error-codes.json` and add its translation to both web
  locales.
- `message` is English for the CLI, agents and logs, and may change. Never
  localize it on the server.
- Anything a translation needs to name (an attribute, a limit, a resource)
  goes in `details` as structured fields, documented in [the API
  reference](api.md#errors), not only in `message`.
- Give a failure the web UI can trigger its own code. `invalid_input` is for
  malformed requests the UI already prevents.

## API description

`contracts/openapi.json` describes every route of the member and operator
APIs, and the docs site renders it as the operation reference. It is generated
from the routes themselves, so it changes with the code:

- Add a route with `.api_route(...)` in `crates/http/src/http/routes.rs` (or
  `operator.rs`). Its extractors describe the request and its return type the
  responses, so request, query, path-struct and response types derive
  `schemars::JsonSchema`.
- Return a type that states the response: `Json<T>` for `200`, `Created<T>`,
  `Accepted<T>` and axum's `NoContent` for `201`, `202` and `204`,
  `JsonResponse<T>` for JSON a handler assembles itself, `FileResponse` for
  other content, and `EventStream` for server-sent events. A bare
  `StatusCode`, a status tuple or a `Response` compiles but leaves the
  success response out of the description.
- Describe the route in `crates/http/src/http/openapi/operations/`, in the
  file of its area: a `## METHOD /path` heading, a one-line summary, and
  below it what a caller needs that the types do not say, such as the
  permission, limits and the error codes specific to the route. The file's
  `# ` heading and first paragraphs name and describe the area. This is the
  public reference; the docs site's API page keeps only what applies to
  every route. A route without an entry, or an entry without a route, fails
  `openapi_contract_is_current`.
- Operation identifiers, path-parameter names and the credential an
  operation takes are derived from the route in
  `crates/http/src/http/openapi/document.rs`.
- Run `just contracts` after changing a route, its description or a type it
  uses;
  `openapi_contract_is_current` fails while the file is stale.

## API conventions

Every route follows these, and `openapi_follows_the_conventions` fails for
one that does not:

- **Paths.** Plural, hyphenated nouns below `/api`, with no version segment;
  the API follows the product's version. A path ID is named after its
  resource (`{record_id}`, never `{id}`). A resource is addressed by ID at
  `/things/{thing_id}` and, where it also has a code, at
  `/things/by-code/{code}`. A resource is created under its parent and then
  addressed at the top level by its own ID, as operation runs are. An action
  that is not a plain create, update or delete is `POST .../{verb}`.
- **Versions.** A route's version travels in the `Attricat-Api-Version`
  request header, never in the path, so a URL stays the same for the life of
  the resource. A version is the date the change was made, as `YYYY-MM-DD`,
  and belongs to one route: changing one route does not move the others.
  Every route has a single version today, so no route reads the header yet
  and clients need not send it. Add it with the first breaking change to a
  released route: keep the old shape as the version a request without the
  header gets, so existing clients keep working, serve the new shape to
  requests that name the new date, and answer an unknown version with an
  `ErrorCode`. Describe the header in `REQUEST_HEADERS` with the accepted
  dates, and publish one API description per version rather than several
  shapes in one operation. A change that only adds an optional field, a
  route or an enum value a client may ignore needs no new version.
- **Statuses.** `200` with the resource; `201` with the created resource;
  `202` with the run to follow when the work continues in the background;
  `204` only when there is nothing to return. Failures use `ApiError` and an
  `ErrorCode`.
- **Lists.** A list is an object with `items`, never a bare array: return
  `List(rows)` from `crates/http/src/http/lists.rs`. A list that can grow
  without bound comes in pages: it takes `cursor` and, where the caller
  chooses the page size, `limit`, and answers `Page` with `next_cursor`,
  which is `null` on the last page. Use `Page::from_rows` for a list ordered
  by a key, and `OffsetQuery` with `offset_page` for one ordered by offset;
  the cursor hides which. A search that posts its criteria keeps its page in
  the body.
- **Bodies.** Request and response bodies are typed structs that derive
  `JsonSchema`, not `serde_json::Value`; the few bodies an extension defines
  are listed in `FREE_FORM`. Two types with the same name need
  `#[schemars(rename = "...")]`. A route that reads its body as bytes states
  its media types in `RAW_BODIES`.

## Blueprint migration policy

Every blueprint authoring option has a migration policy: what happens to
existing records when a new revision adds, removes, or changes it. Decide and
implement that policy as part of the feature, not afterwards. The policy is
enforced in three places, which must agree:

- the batch gate, `migration_compatibility` in
  `crates/repository/src/repository/migration_policy.rs` (called for every
  earlier published revision by `revision_migration_compatibility` in
  `blueprint_migration_batches.rs`), which decides whether a revision may be
  migrated automatically at all;
- the per-record preview, `preview_record_migration_against` in
  `crates/repository/src/repository/record_migration.rs`, which reports the
  issues that leave one record at `needs_input`; and
- value carry-over, `migration_contract_compatible` and
  `migration_value_compatible` in the same file, which decide whether a stored
  value moves to the target attribute.

Classify each change of a new option as one of:

- **No effect on stored data.** Options that only change presentation,
  reads, or later writes (labels, views, read fallbacks, write locks) never
  block migration. Adding, changing or clearing `color` on a blueprint,
  choice or status (including replacing legacy status `tone`) carries the
  stored code over unchanged. Ignore only presentation keys when comparing
  status options, not transitions, approvals or locks.
- **Widening.** The target accepts everything the source accepted, such as a
  new relationship target, `one` → `many`, a larger limit, or a removed
  requirement. Widening never blocks migration, and stored values carry over
  unchanged.
- **Narrowing.** The target may reject values the source accepted. Add a
  `BlueprintMigrationBlockerKind` so the gate refuses the batch, and report it
  per record with a named issue kind so records migrated one at a time say
  what needs input. The gate does not yet check stored data, so every
  narrowing blocks the batch even when no record violates it.
- **Incompatible.** The stored representation changes (for example a value type
  change that rewrites values). Block automatic migration.

The comparisons live in `crates/repository/src/repository/migration_policy.rs`.
Each blocker has a `BlueprintMigrationBlockerKind`, which
`GET /api/blueprints/{id}/versions/{version}/safe-migration-impact` returns in
`blockers`. The server is the only judge: the web app shows its blockers and
does not compare revisions itself. It accepts any blocker kind and shows a
generic reason for one it cannot translate, so a new kind needs only a
translation in both locales. A schema change the comparison does not
recognise as widening counts as narrowing.

Add tests for both the widening path and the narrowing path in
`apps/api/tests/blueprint_migration_batches.rs` or
`apps/api/tests/record_migrations.rs`.

## Compile-time measurement

Run the isolated benchmark without disturbing ordinary build artifacts:

```sh
scripts/benchmark-api-compile.sh all
```

The script sets a dedicated `CARGO_TARGET_DIR`, records a clean check, a warm check, then representative domain, repository, HTTP, and runtime edit/recheck timings. Use `cold` or `warm` to limit a run. Compare results on the same machine and toolchain; absolute clean-build time includes third-party dependencies and is less useful than incremental edit/recheck time.

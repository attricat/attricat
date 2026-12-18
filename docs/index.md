# Attricat Documentation

## Getting Started

1. Install a Docker-compatible runtime, Rust, Node.js 26 (the CI version),
   `pnpm` 11, `just`, `process-compose`, and `watchexec`.
2. Run `just setup` once. It installs frontend dependencies, creates `.env`
   from `.env.example`, and assigns persistent ports for this worktree.
3. Run `just dev`. It starts PostgreSQL, Mailpit, Jaeger, RustFS, and Redis, then
   watches the API, file worker, and web app.
4. Source `.worktree`, then open the worktree-specific `WEB_URL` and
   `JAEGER_UI_URL`. Jaeger shows local API and file-worker traces.

The API applies embedded SQLx migrations when it starts. To run them manually:

```sh
just migrate
```

Stop `just dev` with `Ctrl-C`. Its exit trap also runs `just down`, stopping
and removing the local containers.

See [Configuration](configuration.md) for connection, proxy, file-storage, and
API limits. See [Deployment](../apps/docs/src/content/docs/operate/deployment.md) for rollout and
recovery, and [Backup and restore](../apps/docs/src/content/docs/operate/backup.md). To run the optional production-compatibility test
against local RustFS, use the same `S3_*` settings as the API:

```sh
just dev # leave this running in another terminal to start RustFS
just test-s3-compat
```

Run `just setup` first. `test-s3-compat` uses that generated environment and
runs the ignored RustFS compatibility test.

## Learn The Model

- [Backend crate architecture](backend-architecture.md): compilation boundaries,
  dependency direction, ownership, and compatibility policy.
- [Blueprint authoring](blueprints.md): schema definitions, versions, contexts,
  views, and validation.
- [Status attributes](status-control.md): single-select display/editing, transition
  constraints, contextual inheritance, and stale-edit protection.
- [Database model](database.md): persisted model, value history, projections,
  contexts, and publication behavior.
- [Caching](caching.md): the query cache, workspace generations, the optional
  Redis tier, and the rules a new write path must follow.
- [Tags, labels, and classifications](classifications.md): model controlled
  vocabularies with records, relationships, contexts, and hierarchies.
- [Domain eventing](eventing.md): transactional outbox and delivery semantics.
- [Notifications](notifications.md): per-member workspace inboxes, the system
  events that notify people, and how to add a producer.
- [Workspace usage and limits](usage-limits.md): what counts as a record or
  stored byte, per-workspace limits, the grace period, and warnings.
- [Demo workspaces](demo-workspaces.md): the per-workspace demo switch, what
  it refuses, sample accounts and resetting a demo on a timer.
- [Workflows](workflows.md): versioned triggers and bounded record actions.
- [Rules](rules.md): blueprint checks and finding lifecycles.
- [Extensions](extensions.md): manifest, permissions, runtime, lifecycle and
  inbound webhook contracts; outbound webhook delivery is not implemented.
- [Authentication and identity adapters](authentication.md): local password
  management and the interface for external identity providers.
- [Field-level read restrictions](field-level-read-restrictions.md): audit of
  every read surface (attributes cannot be hidden today) and the design for
  restricted attributes.
- [JSON Schema validation](json-schema-validation.md): attribute and record
  validation contracts.

## Use Attricat

- [Install and operate solution packs](solution-packs.md): inspect existing archives,
  review plans, apply, verify, and recover. See [optional sample data](solution-pack-sample-data.md)
  for opt-in, automation warnings, retry, and cleanup limits.
- [Attricat CLI](cli.md): automation and command-line workflows.
- [API reference](api.md): HTTP routes and API behavior.
- [Workspace exports](workspace-exports.md): full archives of a workspace for
  owners and the operator, their format and retention.
- [Saved searches](saved-views.md): named views, share links, and access rules.
- [Relationship tree facets](search-facets.md): filter explorer results through
  a contextual hierarchy with roll-up counts.
- [Relationship-aware Explore search](relationship-aware-search.md): explicit
  graph traversal and structured query-language semantics.

## Customize The Web App

- [View configuration](views.md): declarative blueprint layouts.
- [Component authoring](component-authoring.md): registered web components.
- [Frontend conventions](frontend.md): contributor conventions and tests.
- [Performance validation](performance-validation.md): compile and Explorer workload measurements.
- [Database round trips](../perf/round-trips.md): per-operation round-trip baseline
  and how to measure it.

## Test The Web App

The Playwright suite provisions an isolated PostgreSQL container and launches
separate API and Vite processes on fresh ports; it never changes the development
database.

```sh
pnpm --dir apps/web exec playwright install chromium
pnpm --dir apps/web test:e2e
```

With Colima, ensure its Docker runtime is running. The test setup resolves the
active Docker context and disables Ryuk because Colima cannot mount its socket
into the cleanup sidecar.

## Release

- [Releasing](releasing.md): the product version, `just release`, and what a
  version tag publishes.

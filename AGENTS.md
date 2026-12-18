# Frontend

Follow [Frontend Conventions](docs/frontend.md) for `apps/web`.

## Attricat design system

The [design repository](https://github.com/attricat/design) defines Attricat's
visual identity. A pinned copy of its tokens and brand assets is stored in
[`apps/web/design/`](apps/web/design/) for reproducible builds;
see its README for the upstream revision. Before
creating or significantly modifying UI, consult the upstream `STYLE.md` and
MUI patterns. Do not introduce new colors, typography scales, spacing systems,
border-radius conventions or visual patterns unless there is a specific reason
to extend the design system. Check both light and dark modes.

# Solution-pack documentation boundary

Public documentation in this repository covers installing, operating and
undoing solution packs: the catalogue, inspection, planning, application,
checks, recovery, undo, and sample-data safety. Pack-authoring tutorials,
manifest/resource examples, packaging recipes, and pack-development design
notes live with the public packs in the MIT-licensed `attricat/solution-packs`
repository, not here or in either language of the public docs site; link to it
instead. Packs built for one customer live in the private
`attricat/solution-packs-custom` repository and are never published to the
registry. Generic Core blueprint/extension documentation and
runtime/conformance-test contracts remain in Core; do not remove validation or
tests to hide the format.

# No customer specifics

Never store anything specific to a customer in this repository: names,
domains, data, requirements, business rules, configuration, or notes about
their deployments. That includes code, tests, fixtures, docs, comments, commit
messages, and pull request descriptions. Core features stay generic; put
customer-specific blueprints, rules and configuration in solution packs or
extensions, and keep customer notes outside this repository.

# Operations specifics

This repository is public. Our own hosts, domains, IP addresses, alert
destinations, where credentials live, and the configuration of the servers we
run, including the central monitoring server, belong in the private
`attricat/ops` repository, checked out next to this one. Keep `deploy/`
generic, with placeholders such as `monitor.example.com`, and change what
those servers run from `attricat/ops`.

# Development

The app's development server is already running through Process Compose.

## Named values

Do not introduce magic values. Permission codes, value types, states, limits,
durations and status codes get one name (an enum or `const`) that every use
refers to; see [Named values](docs/backend-architecture.md#named-values) and
the TypeScript rule in [Frontend Conventions](docs/frontend.md#typescript).

## Error codes

Every client-visible failure has a code in the `ErrorCode` contract, with an
English `message` and structured `details`; the web app translates it by
code in both locales. See [Error codes](docs/backend-architecture.md#error-codes)
and [API errors](docs/frontend.md#api-errors).

## Worktree development server

Run `just setup` from the repository root before any other `just` recipe. It
creates `.env` and writes the assigned `POSTGRES_PORT`, `API_PORT`, `WEB_PORT`,
`DOCS_PORT` values to the ignored `.worktree` file. Then run `just dev` to
start the worktree-local stack. Source that file whenever a later verification
step needs the running services:

```sh
source .worktree
curl http://127.0.0.1:$API_PORT/health
open http://127.0.0.1:$WEB_PORT
open http://127.0.0.1:$DOCS_PORT
```

Do not assume the default Vite or API ports; parallel worktrees receive unique
ports. Use `just sql` to open `psql` inside the worktree's PostgreSQL container,
and `just down` to stop the worktree database.

Use SQLx for all migration operations. Create new migrations with
`sqlx migrate add --source apps/api/migrations <description>` instead of adding
migration files manually.

## Attricat inspection

To inspect catalog state, query the API through the CLI first:

```sh
cargo run -p acli -- <command>
# or, after building/installing it:
acli <command>
```

`acli` loads the worktree `.env` by default and uses its `ATTRICAT_API_URL`.
Supply `--token` or `ATTRICAT_TOKEN` when the requested endpoint needs a personal
API token. Use `just sql` only after the CLI cannot provide the required read or
when diagnosing the database implementation; do not bypass the API with SQL for
ordinary catalog inspection.

## Extension integration verification

When changing extension installation, runtime, artifact storage, event dispatch,
permissions, or client contributions, validate the host integration against the
sibling example extension when it is available at
`extensions/attricat-extension-example`, two levels above the main checkout and three above
a worktree. Build and
package it, side-load the generated archive into this worktree's running server,
grant its requested permissions, enable it, and exercise a real extension
event/action. Unit tests alone are not sufficient for these changes. See
[Extension integration testing](docs/extensions.md#local-extension-integration-testing).

## Extension host ABI evolution

The server extension ABI evolves additively. `crates/extension-runtime/wit-host/`
(`attricat:host@1.0.0` and later) is the only WIT package. When extending the ABI:

- Add new functions, interfaces, types or worlds to `wit-host`. Never remove,
  rename or change a released item, never add cases or fields to a released
  type, and never add exports to a released world.
- Never create a new `wit-*` directory, a parallel world family, or a
  `host_api` gate of the form "matches X but not X-1". Every release that
  accepts the supported ABI can use every feature.
- When releasing a version, bump the `wit-host` package and
  `SUPPORTED_HOST_API` together, then add the frozen copy at
  `wit-released/attricat-host-<version>.wit`. Do not edit existing snapshots.
  Publish the new snapshot verbatim to the SDK's `wit/` directory
  (`attricat/attricat-extension-sdk`), where extension authors get the WIT;
  its `pnpm check-wit` compares the two.
- `cargo test -p attricat-extension-runtime released_host_abis_are_preserved`
  must pass. Do not weaken that test to land a change; design an additive
  alternative instead.

See [Host ABI versions and evolution](docs/extensions.md#host-abi-versions-and-evolution).

Extension authoring guides live in the SDK's `docs/` directory, not in this
repository's docs site, which keeps only a short "Build an extension" page
linking to them. When a host contract an author relies on changes, update the
matching SDK guide as well.

## Blueprint migration policy

When adding or changing a blueprint authoring option (attribute options,
`record_schema`, views, relationships, files, generated values, or anything
else a revision can change), plan what happens to existing records in the
same change. Classify each way the option can change as no effect on stored
data, widening, narrowing, or incompatible; keep the batch gate, the
per-record migration preview, and value carry-over consistent with that
classification; and test it. Widening and changes that do not affect stored
data must not block automatic migration. See
[Blueprint migration policy](docs/backend-architecture.md#blueprint-migration-policy).

## Database policy

SQL migrations are declarative only. They may define tables, columns, indexes,
foreign keys, `NOT NULL`, `UNIQUE`, and `CHECK` constraints, plus required types
and extensions. Never add SQL functions, procedures, triggers, views, RLS
policies, or `DO` blocks. Business authorization, validation, state transitions,
audit behavior, rate limiting, and retention live in Rust repository/application
code and use explicit transactions.

Blueprint-declared uniqueness (`[[unique_keys]]`) is enforced by the generic
`record_unique_key_values` table and its `UNIQUE` constraint, which repository
transactions keep current. Do not add per-blueprint indexes over attribute
values; see [Structural constraints](docs/database.md#structural-constraints).

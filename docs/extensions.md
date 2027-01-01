# Extensions: host contracts

This document is the implementation contract for Attricat's extension host:
what the host guarantees, where it enforces each rule, and which behavior is
deliberately deferred. It is written for people changing Core. Extension
authors should read the guides in the
[`attricat-extension-sdk`](https://github.com/attricat/attricat-extension-sdk)
repository (`docs/`), which describe the same contracts from the author's side;
the public docs site keeps only a short **Build an extension** page that links
to them. Keep the SDK guides in step when a contract changes.

Extension v1 separates a package's **manifest syntax** (`manifest_version: 1`),
its SemVer **release** (`version`), and the SemVer range for callable Attricat
host functions (`attricat.host_api`). Event, capability, configuration, and UI
contribution versions are independent contracts. A host never coerces or
downgrades any of these contracts.

| Area | Code |
|---|---|
| Manifest parsing, capability catalogue, `SUPPORTED_HOST_API` | `crates/extension-manifest` |
| Host ABI (WIT) and released snapshots | `crates/extension-runtime/wit-host/`, `crates/extension-runtime/wit-released/` |
| Wasmtime host, `api.call` dispatch, event and operation invocation | `crates/extension-runtime/src/extension_runtime.rs`, `crates/extension-runtime/src/extension_runtime/` |
| Persistence (installations, storage, operations, mappings, connections, annotations) | `crates/repository/src/repository/extension_*.rs`, `crates/repository/src/repository/extensions.rs` |
| HTTP management and broker routes | `crates/http/src/http/extensions.rs`, `crates/http/src/http/extensions/`, `extension_exports.rs`, `extension_runs.rs`, `extension_registries.rs` |
| Web host: frames, broker, outlets, management pages | `apps/web/src/features/extensions/` (frame bootstrap in `frameDocument.ts`, broker in `extensionBroker.ts`) |
| Native UI: sandbox frame, Worker hosts, receiver, UI kit adapters, attribute editors, gallery | `apps/web/src/features/extensions/native/` |
| UI kit definition and generator (contract, host validators) | `scripts/ui-kit/`, `contracts/ui-kit-v1.schema.json`, `contracts/ui-kit-released/` |
| Native UI SDK (`@attricat/ui-kit`, `@attricat/extension`, Vite preset, test harness) | the separate `attricat-extension-sdk` repository |
| `acli extension new` and `acli extension dev` | `apps/cli/src/commands/extension/scaffold.rs`, `dev.rs` |
| Test components packaged by the Rust suites | `crates/*-test-component` |
| Integration suites | `apps/api/tests/extension*.rs` |

## Distribution: registries and side-loading

Extension registries and extension repositories are separate external inputs.
Every workspace has the built-in Attricat GitHub registry plus zero or more
workspace-managed GitHub `owner/repository` registries. Each registry exposes a
raw root `registry.json` with `registry_version: 2` and an `extensions` list;
each entry supplies a stable `id`, `name`, `description`, optional `icon`, a
GitHub extension `repository`, and the reviewed `versions`. `icon` is the path
of an `.svg` or `.png` file of at most 64 KiB in that extension repository, such
as `assets/icon-48.svg`; the marketplace shows it from the repository's default
branch and falls back to the generic extension icon. Sources may be submitted as
`github:owner/repository`, `owner/repository`, or the canonical GitHub URL.
Attricat canonicalizes them and rejects non-GitHub origins, credentials,
query/fragment suffixes, and ambiguous paths.

Discovery loads trusted registry indexes only; an index is the sole authority
for which extension repositories and versions Attricat may resolve. The v2 index
shape is:

```json
{
  "registry_version": 2,
  "extensions": [{
    "id": "acme.example",
    "name": "Acme Example",
    "description": "Example extension",
    "icon": "icon.svg",
    "repository": "acme/attricat-extension",
    "versions": [{
      "version": "1.2.0",
      "host_api": "^1.1",
      "sha256": "98e1d47b1c191e15b6b7101b22aa28784f2cf1981a77f85cd94b0d34953a2f93"
    }]
  }]
}
```

Opening a listed entry loads that extension repository's README and non-draft,
non-prerelease GitHub Releases, returning its `.tar.zst` assets only when their
download path belongs to that exact extension repository. Attricat stores no
global copy of indexes, READMEs, releases, or archives.

`versions` is the review gate. Each item names a reviewed `version`, the
`host_api` range of that release, and the lowercase hexadecimal `sha256` of its
`.tar.zst` archive, and an entry must list at least one. Attricat offers and
installs only releases whose tag (with an optional `v` prefix) names a listed
version, refuses an archive whose digest differs from the pin or whose manifest
declares a different version than its tag, and applies the same rules to
solution-pack installs. The pin takes the place of the digest GitHub reports,
which would follow an asset replaced after review. A release withdrawn from the
list or given a new pin stops being installable by a solution-pack plan reviewed
earlier, but existing installations are left alone. Side-loading
is not gated by a registry. An invalid entry rejects its whole index.

`GET /extension-registries/updates` compares installations with these indexes
without calling GitHub's release API. It reports the highest listed version whose
`host_api` accepts this host, when that is newer than the installed version.
Side-loaded installations never report updates.

A user with `extensions.manage` may alternatively install a local archive from
**Extensions → Upload archive** (`/manage/extensions/sideload`). The archive is
sent by Attricat's web client to `POST /extensions/sideload` as an
`application/zstd` request body and must be a `.tar.zst` extension package no
larger than 32 MiB. The server enforces the request media type and validates
the archive contents. Side-loaded
packages are treated as untrusted input: they receive the same compressed and
unpacked size limits, safe entry-path checks, strict `manifest.json`
validation, artifact staging, disabled initial state, lifecycle records, and
audit events as registry installs. Their recorded source is `sideload`; the raw
archive is never retained. Users must review configuration and explicitly grant
required permissions before enabling a side-loaded extension. A second upload
of an installed ID fails with `extension_already_installed`; `POST
/extensions/{id}/upgrade-archive` replaces it with a newer version under the same
rules as a registry upgrade, and its source stays `sideload`.

Registry installs validate the selected `.tar.zst` archive with bounded
decompression and entry-path checks, then read and validate `manifest.json`
before uploading declared extracted artifacts to Attricat S3 storage. Artifact
integrity verification is deliberately deferred: selected release archives are
trusted registry inputs in v1. Attricat retains only that installed release's
immutable manifest and source identity alongside its workspace-owned
installation; raw archives are not retained.

Registry source APIs expose `GET/POST /extension-registries`,
`DELETE /extension-registries/{registry_id}`, `GET /extension-registries/discover`, and
`GET /extension-registries/extensions/{owner}/{repository}`. The final endpoint
rejects a repository unless the current trusted index lists it, then returns its
README and release assets. `extensions.read` authorizes discovery while
`extensions.manage` authorizes source changes and `POST /extensions/sideload`;
the built-in official source cannot be removed. The deployment may set
`EXTENSION_OFFICIAL_REGISTRY` to a validated GitHub owner/repository instead of
the default `attricat/attricat-extensions`.

## Manifest

A manifest is strict JSON. Unknown fields at every v1 manifest object are
invalid. It requires a positive supported `manifest_version`, `name`, SemVer
`version`, `description`, a non-empty `icons` object, `attricat.id`,
`attricat.host_api`, and at least one artifact. `attricat.id`, artifact,
dependency, permission-rule, handler, and contribution identifiers are stable
ASCII IDs (`A-Z`, `a-z`, `0-9`, `.`, `_`, `-`). Artifact paths are relative and
may not contain traversal segments. Attricat safely unpacks the selected trusted
`.tar.zst` archive and writes only declared artifacts to Attricat S3 storage.

`attricat.host_api` and dependency ranges use SemVer ranges. A package is
accepted only when the host API range matches the host's version, every
declared artifact is present in the archive, configuration and dependencies
validate, and every required capability is known and grantable.

Artifacts have one of three kinds, and the kind decides who draws a client
contribution:

| Kind | What it is | Drawn by |
|---|---|---|
| `server_wasm` | The WASM component of the server runtime | — |
| `client_frame` | An ES module exporting `mount(root, attricat)` | the extension, in a sandboxed frame (**Frame UI**) |
| `client_native` | A classic Worker script built with the SDK | Attricat, from UI kit elements (**Native UI**) |

`client_frame` was called `client_component` before native UI; the old name is
no longer accepted. A `client_native` artifact must declare `ui_kit`, a SemVer
range of UI kit versions (`SUPPORTED_UI_KIT_VERSIONS`); `ui_kit` is rejected on
every other kind, and a release may have at most one `client_native` artifact
(one Worker per extension). Its archive must also hold the SDK's build record
`<path>.build.json` (`{"ui_kit": "1.0.0"}`, the UI kit version the bundle was
built against): installation fails unless that version is in the artifact's
range and no newer than the version the host negotiates. A native bundle may
be at most `MAX_NATIVE_ARTIFACT_BYTES` (1 MiB).

## Capabilities and egress

The v1 capability catalogue is: `attricat.read`, `attricat.write`,
`events.subscribe`, `events.emit`, `storage.extension`, `artifacts.read`,
`artifacts.write`, `configuration.read`,
`configuration.write`, `secrets.read`, `logging.write`, `client.commands`,
`client.navigation`, `client.notification`, `client.events`, `client.refresh`,
`client.files.upload`, `client.blueprint_configuration`, `client.record_tab`,
`client.record_field_notes`, `client.record_action`, `client.explorer_row_action`,
`client.explorer_table_cell`, `client.blueprint_detail_panel`, `client.explorer_action`,
`client.explorer_bulk_action`, `client.record_header_action`,
`client.blueprint_panel`, `client.blueprint_publish_check`,
`client.audit_event_panel`, `client.data_health_card`, `client.action_dialog`,
`client.operations.start`, `client.operations.read`,
`client.operations.cancel`, `attricat.annotations.write`, and
`network.request`. Host ABI 1.1 adds `exports.mappings`,
`connections.use`, `attricat.files.read`, `attricat.files.public_links` and
`client.export_mapping` (see [Export platform](#export-platform-attricathost-11)),
native UI adds `client.attribute_editor` (see [Attribute editors](#attribute-editors)),
host ABI 1.2 adds `webhooks.receive` (see
[Inbound webhooks](#inbound-webhooks-attricathost-12)), record forms add
`client.form_assist` (see [Form assists](#form-assists)), and the workspace
agent adds `agent.actions` (see
[Actions the agent runs](#actions-the-agent-runs)), host ABI 1.5 adds
`client.records.pick` (see `attricat.records.pick` under
[Client API](#client-api)), and host ABI 1.6 adds `client.blueprints.pick`
(see `attricat.blueprints.pick` there).

Required `permissions` and `host_permissions` must be granted before an
extension can be enabled. Optional variants are independently grantable and
never become implicitly enabled. `network.request` authorizes only the
operation class: each outbound request must additionally be matched to a
granted host-permission rule. Attricat capabilities remain separate from egress.

A host-permission rule has a stable ID, one or more URL patterns, explicit
methods, and non-zero request/response byte limits and timeout. Patterns
allow only `https`, an exact host or leftmost `*.` subdomain wildcard,
an optional exact numeric port, and a path prefix ending in `/*`. They reject
queries, fragments, userinfo, wildcard schemes/hosts, IPv6 literals, arbitrary
ports, localhost, and loopback/private/link-local/unspecified IP destinations.
Redirects are never followed.

Since host API 1.7 a rule may reach two kinds of destination that an
administrator approves for one installation, as an exact `host:port`:

- **Private destinations.** `private_destinations: true` lets the rule's
  destination resolve to a private address: RFC 1918, shared address space
  (`100.64.0.0/10`), IPv6 unique local or loopback. Link-local (and with it
  cloud metadata endpoints), multicast, broadcast, unspecified and reserved
  addresses stay unreachable. Its patterns must name one exact host and port
  (no wildcard), which may then be `localhost` or a private IPv4 literal.
  Every resolved address must still be public or one of those private ones;
  the connection stays pinned to them, TLS is verified, and redirects are
  refused. Certificates of private services may come from the deployment's
  `EXTENSION_PRIVATE_EGRESS_CA_FILE`, which is trusted only for connections
  to private addresses.
- **Configured hosts.** `host_from: "<field>"` with `paths: ["/prefix/*", …]`
  replaces `matches`: the rule's HTTPS origin is the configuration field
  `<field>`, which the configuration schema must declare as a string, and
  requests reach only `paths` there. The value is an origin
  (`https://host[:port]`, no path, query or credentials). Any public host is
  allowed; `localhost` and private addresses only when the rule also has
  `private_destinations`.

Such a rule is granted with the destination it reaches now:
`POST /extensions/{id}/grants` with `{grant_kind: "host_permission",
grant_id, destination: "host:port"}`, refused with
`422 extension_destination_mismatch` (whose `details.destination` names the
expected one) otherwise. The broker checks the approval on every call, against
the destination the rule and the current configuration resolve to. Changing a
configured host therefore withdraws it at once: the installation stays
enabled, but requests through that rule are refused as not granted until the
new host is approved, and a disabled installation cannot be enabled
(`409 extension_destination_unapproved`) while a required rule's approval is
stale. Revoking the grant removes the approval. The management API returns
each grant's approved `destination` and, under `destinations`, every such rule
with its current destination and whether it is approved; the web app shows
them on the **Permissions** tab, where each is approved on its own (never by
**Grant all**). Approving and revoking write a lifecycle record whose
diagnostics carry `destination`, `private` and `configured`, beside the
generic audit event. A solution pack never approves one: it leaves the
extension disabled for an administrator. A rule may also declare `allow_query` (requests
through `network.request.v2` and transfer v2 may carry query strings),
`response_headers` (extra response headers v2 returns) and a `rate_limit`
budget; see [Export platform](#export-platform-attricathost-11).
WASM components receive no ambient sockets. The mediated HTTPS API described
below enforces the host policy at each call.

## Lifecycle and persistence

Discovery and validation are operations, not states. Installation persists a
workspace-scoped installation in `disabled`; the only durable states are
`disabled`, `enabled`, and `quarantined`. Attricat retains immutable snapshots
only for releases that have been installed, not every release discoverable from
an external GitHub registry. Enablement requires valid configuration, enabled
compatible dependencies without cycles, and every required capability and
host-permission grant. Quarantine may occur from any installed state; direct
re-enablement revalidates the installed release and its configuration before
handlers resume. Upgrade snapshots a newly selected installed release and keeps
what still applies (`upgrade_extension`): grants the release still declares,
except a host permission whose rule changed (with its approved destination,
which an unchanged rule keeps); configuration that validates
against the new schema; scoped configuration of the same version; and schedules
whose operation, input and configuration snapshot still fit. A formerly enabled
installation stays enabled unless a required grant is missing, its configuration
no longer fits, or its dependencies or consumed contracts changed. It cancels
unfinished runs of the prior release, since they can never resume and would
otherwise count as overlap. Removal
deletes current state, including the extension's connections and their
credentials, host-permission budgets, handler outcomes, webhook endpoints and
kept webhook payloads, but retains
installed-release and append-only lifecycle history and export mappings.

Each lifecycle mutation uses an explicit Rust/SQLx transaction to write the
current state, an append-only lifecycle record, and the existing generic audit
event. Safe source, manifest/release identity, prior/new state, actor,
request/correlation IDs, and bounded diagnostic codes may be recorded; secrets,
credentials, raw packages, and payload bodies may not. SQL migrations remain
declarative and contain no behavior.

### Default extensions

The API gives every workspace the extensions in `DEFAULT_EXTENSIONS`
(`crates/repository/src/default_extensions.rs`), currently the CSV import and
export (`attricat-connector-csv`). A worker looks for workspaces that have not
had one yet every 30 seconds, installs the newest release in the listed version
range from `EXTENSION_OFFICIAL_REGISTRY`, grants what it requires and enables it.
The code lists every permission such a release may require; a release that
requires another one is not installed, so an extension cannot widen its own
access by publishing.

Each workspace gets an extension once, recorded in
`workspace_default_extensions`. Afterwards it belongs to the workspace's
administrators, and a disabled or removed one is not brought back. An older
release that is enabled is upgraded and granted what the new release needs; one
that is disabled is left alone. A workspace whose
[allowlist](#extension-allowlist) excludes the extension gets it only once the
operator allows it. Set `INSTALL_DEFAULT_EXTENSIONS=false` to install nothing, for
example in a deployment that cannot reach GitHub. An unavailable registry is
logged and tried again after 15 minutes.

### Extension allowlist

A deployment operator can give a workspace an extension allowlist through the
[operator API](api.md#workspace-controls). Without one, which is the default
and how self-hosted installations run, nothing changes. With one, the
workspace may install, side-load, upgrade and enable only the extension IDs it
names; every other request is refused with `403 extension_not_allowed` before
any artifact is staged, and the install, upgrade and enable transactions check
the list again under a key-share lock on the workspace row, so a concurrent
change cannot slip past.

The allowlist is one more containment gate, next to `EXTENSIONS_MODE`,
`EXTENSION_DENYLIST` and the workspace extensions mode. Every runtime query
that checks the workspace gate also checks the list (the
`workspace_admits_installation!` SQL condition in the repository), so an
installed extension taken off the list stops at once: no runtime descriptors
or client contributions, server operations, schedules, inbound webhooks,
event handlers, form assists, field notes, host calls or storage. Changing the
list advances the workspace's extensions generation, so cached descriptors
follow it. The installation keeps its state, grants, configuration, secrets
and storage; putting it back on the list restores it as it was. Removing it is
still allowed. Solution-pack checks that need the extension enabled report
`policy_incompatible`.

Administrators with `extensions.manage` read the list at
`GET /workspace/extension-allowlist`. The web app shows it above the extension
pages and marks installed extensions it leaves out as **Not allowed**.

Attricat provides management APIs and web UI for registry sources, discovery,
installation, configuration, grants, lifecycle actions, and client runtime
descriptors. Server WASM execution, client components, storage, commands, mediated
extension-owned event publication, mediated network/secrets APIs and inbound
webhooks ([Inbound webhooks](#inbound-webhooks-attricathost-12)) are
implemented. Attricat does not send outbound webhooks.

## Host ABI versions and evolution

The host ABI is the single WIT package `attricat:host` at
`crates/extension-runtime/wit-host/attricat-extension.wit`, currently
`attricat:host@1.9.0` (`SUPPORTED_HOST_API` in `crates/extension-manifest`). A
release's `attricat.host_api` range must accept that version, for example
`">=1.0.0, <2.0.0"`, `"^1.0"`, `"^1.1"`, `"^1.2"`, `"^1.3"`, `"^1.4"`, `"^1.5"`, `"^1.6"`, `"^1.7"`, `"^1.8"` or `"^1.9"`.
1.5 adds the client method `records.pick` and 1.6 the client methods
`blueprints.get` and `blueprints.pick`; both leave the WIT unchanged. 1.7
adds `transfer.exchange-v1` and `artifacts.publish-input` (see
[Exchanges and published inputs](#exchanges-and-published-inputs)) and the
host-permission fields `private_destinations`, `host_from` and `paths` (see
[Capabilities and egress](#capabilities-and-egress)). 1.8 adds the
`deployment` interface and its client counterpart `attricat.deployment`. A release whose range accepts it may use every
server and client feature in one component: event handlers, client commands,
typed reads and writes, scoped configuration, scheduled, connector and
interactive operations, artifacts, transfer, connector jobs, inbound webhooks,
every UI outlet, and host-rendered actions. There are no per-feature
`host_api` gates.

The package defines the interfaces `api`, `handler`, `artifacts`,
`attricat-data`, `attricat` (connector calls), `transfer`, `selection` and
`operations`, and since
1.1 `clock`, `outcomes`, `event-handler`, `command-handler` and
`deferrable-operations`, since 1.2 `webhook-receiver`, since 1.3
`commands`, since 1.4 `viewer`, since 1.8 `deployment`, and since 1.9 `blueprint-records`. The `imports` world
imports every host interface. A component targets the combined
`attricat-extension` world (exports `handler` and `operations`), the narrower
`handler-extension` or `operation-extension` world, the 1.1
`outcome-extension` world (exports `event-handler`, `command-handler` and
`deferrable-operations`; see
[Export platform](#export-platform-attricathost-11)), or the 1.2
`webhook-extension` world (the `outcome-extension` exports plus
`webhook-receiver`; see
[Inbound webhooks](#inbound-webhooks-attricathost-12)), or the 1.3
`command-extension` world (the `webhook-extension` exports with `commands` in
place of `command-handler`). When a component exports a 1.1 interface the host
calls it instead of its 1.0 predecessor, and it calls a 1.3 `commands` export
instead of either command export. A `commands` handler receives the invoking
person's `locale` (empty when unknown). Any command export can also call the
1.4 `viewer` import: `locale()` returns `{ language, format-locale,
time-zone }` for the person who invoked the command (the interface language,
the BCP 47 locale whose conventions format numbers, and the IANA zone
instants are shown in; a member is empty when unknown), and `none` in an
event, an operation batch or a webhook. The web app sends them with each
command as `locale`, `format_locale` and `time_zone`. A `commands` handler may return `rejected { code,
message }`: `POST /extensions/{id}/{contribution}/command` then answers
`422 extension_command_rejected` with `details { extension_id,
rejection_code, reason }`, and the web app's action toast shows `reason` as
written. A rejection never quarantines; a `fault` stays a generic `503`. The host
links every import for every invocation and loads only the export it needs. Run-bound
interfaces (`artifacts`, `attricat-data`, `attricat`, `transfer`, `selection`)
return an error outside an operation run. Direct catalog access through `api`
(`read`, `write`, and the `attricat.read.v1`/`attricat.command.v1` calls) returns
an error inside one, so operations, including interactive runs confined to
their selection, reach catalog data only through their run-scoped interfaces.
Other `api` calls (configuration, secrets, storage, events, network, logging)
work in both, still checked against capabilities at each call. A webhook's
`receive` reaches only configuration, secrets, storage reads, logging and the
clock and the deployment; see [Receiving a request](#receiving-a-request).

The 1.8 `deployment` import works in every invocation and needs no capability:
`web-url()` returns the origin people open the web app at, without a trailing
slash, or `none` while [`ATTRICAT_WEB_URL`](configuration.md) is unset. A
record's page is `<web-url>/records/<record-id>`. Extensions print that address
in QR codes and documents, so keep the route stable and redirect it if it ever
moves.

### Host ABI evolution

The package evolves additively: every later 1.x release must be a strict
superset of the previous one. These rules apply to every change to `wit-host/`
and to the code that binds it:

1. **Additive only.** A new minor may add functions, interfaces, types, world
   imports and worlds. It must never remove, rename or change the signature of
   anything released. It must never add a case or field to a released variant,
   enum, flags or record, because an older guest cannot decode it. Introduce a
   new type and a new function instead.
2. **Released worlds keep their exports.** Adding an export to a released world
   would make components built for it invalid. Add a new world instead.
3. **One package, one binding.** Do not add another `wit-*` directory or a new
   parallel world family. Bump the `wit-host` package version and
   `SUPPORTED_HOST_API` together, and copy the released file to
   `wit-released/attricat-host-<version>.wit`. Snapshots are never edited.
   Then publish the snapshot verbatim to the `wit/` directory of the
   [attricat-extension-sdk](https://github.com/attricat/attricat-extension-sdk) repository, which is where extension authors get the WIT,
   under the SDK's MIT license; `pnpm check-wit` there compares its copies
   with `wit-released/`. Never publish `wit-host/`: it may hold additions
   that are not released yet.
4. **Behavior is versioned with the ABI.** A released function keeps its
   semantics. Stricter behavior needs a new function or an opt-in field on a
   new type.
5. **No mutually exclusive ranges.** Never gate a feature on a `host_api` range
   of the form "matches X but not X-1". Every release that accepts the
   supported ABI can use every feature.

`released_host_abis_are_preserved` (in
`crates/extension-runtime/src/extension_runtime/abi_evolution_tests.rs`)
enforces rules 1–3 against every snapshot in `wit-released/`. wasmtime resolves
imports and exports with semver-compatible names, so a component built for an
earlier 1.x instantiates unchanged against a host that binds a later 1.x
package.

## Server WASM runtime

A `server_wasm` artifact is a WebAssembly **component** using the checked-in
`attricat:host` WIT package at `crates/extension-runtime/wit-host/attricat-extension.wit`.
Components receive no WASI context, filesystem, environment, socket, or
pre-opened descriptor; wall-clock time is available only through the 1.1
`clock` interface. Their only imports are the host interfaces described in
[Host ABI versions and evolution](#host-abi-versions-and-evolution); event
handlers use `api.call` and `api.log` for JSON requests.

A server manifest may declare `server.event_handlers`. Each handler has a
stable ID, the v1 `handle-event` component export, and one or more exact
versioned domain event types. It requires the required `events.subscribe` capability and a
`server_wasm` artifact. The durable event dispatcher treats its initial list
as a hint and immediately re-reads a locked snapshot of enabled state, exact
installed release, configuration, and required grants before each invocation.
Deliveries are at-least-once, may be reordered, and handlers must therefore be
idempotent. Component traps, fuel or
memory exhaustion, timeouts, and returned handler failures of a 1.0 `handler`
are traced, metered, and quarantine the installation. The delivery's retry then
finds no enabled handler and ends, so the event isn't redelivered after the
extension is enabled again. A 1.1 `event-handler` distinguishes record rejections,
temporary failures and faults instead; see
[Handler outcomes](#handler-and-batch-outcomes).

The manifest's `handler` selector reaches the component only for commands
(`command-request.handler`) and operations (`operation-request.operation-id`).
The WIT `event` carries no selector, so every declared event handler
subscribed to a type invokes `handle-event` with the same event; outcomes and
export leases are nevertheless tracked per handler ID.

`api.log` requires `logging.write`, accepts the levels `trace`, `debug`,
`info`, `warn` and `error`, and emits one `tracing` record tagged with the
extension ID; nothing is persisted for operators. Command failures do not
quarantine: the broker answers `503 extension command failed` without the
component's message, and validates successful responses against
`response_schema`.

The component host ABI uses bounded JSON strings (64 KiB from a component,
1 MiB from the host) and bounded log messages (16 KiB). Every operation is capability checked at the point of call.
`configuration.get.v1` is available to components with
`configuration.read`. `storage.get.v1`, `storage.set.v1` (also accepted as
`storage.put.v1`), `storage.delete.v1`, and `storage.list.v1` are available to
components with `storage.extension`. From the browser, reading storage needs
`records.read` and changing it needs `records.write` across the workspace,
because server components act on what they find there. The JSON
`attricat.read.v1` surface additionally provides bounded `page`, `changes`,
single-attribute `lookup`, `movements`, `incoming`, single-record `record`
(the `api.read` response, for operation runs that cannot call `api.read`) and
code-to-ID `blueprint` and `context` requests; `page` cursors pin a database-clock snapshot
and `changes` cursors pin a domain-event sequence high-water mark. Cursors are
opaque and filter/workspace-bound. A `lookup` resolves exactly like an upsert's
business key (below): a single-attribute unique key on a string attribute uses
its normalized index
across every revision of the blueprint family, and a value that matches more
than one record fails with `lookup matched multiple records` rather than
returning an arbitrary match. `movements` returns a record's
[movement history](movements.md#movement-history) after a sequence, 1 to
`MAX_MOVEMENT_LEDGER_PAGE` entries. `incoming` pages the live records whose
named relationship fields link to a record, such as an order's lines, exactly
like `POST /records/{id}/incoming-relationships` (1 to
`MAX_EXTENSION_ATTRICAT_PAGE_SIZE` a page). `attricat.command.v1` accepts a bounded,
idempotent batch of typed `create`, `update`, `relationships`, or `upsert`
intents. Each intent runs the ordinary record create or update path (validation,
checks, audit, publication reconciliation and its domain event). An upsert
serializes its declared blueprint/attribute business key, creates only when it
is absent, and rejects an ambiguous match. When the lookup attribute alone is a
declared unique key on a string attribute, the lookup uses that key's normalized index across every
revision of the blueprint family; otherwise it matches the exact text among
records of the requested revision. An upsert's declared relationship sets
apply whether it updates a match or creates; on create they are written as the
new record's relationship values. `update` and `upsert` intents clear scalar
values through `remove_values` (the record update's selectors), since `null`
fails the type check; an upsert that creates ignores them. The field is left
out of the intent's input hash when empty, so intents recorded before it
existed still replay as `already_applied`.
`events.emit.v1`
is implemented only for a manifest-declared, per-contract event export as
described in [Inter-extension events](#inter-extension-events).

### Mediated secrets and HTTPS

Each secret belongs to one extension installation. Operators with
`extensions.manage` set, replace and delete them at
`/extensions/{extension_id}/secrets[/{name}]` (also to list: even names are
management data). Values are write-only; `GET` returns the release's declared
secrets merged with the set ones, by name only, with `declared`, `title`,
`description`, `required`, `set` and timestamps. A component with
`secrets.read` may call `secrets.get.v1` with `{"name":"destination-token"}`
and receives `{"value":"..."}` only in that component invocation, and only for
a secret set for its own extension; another extension's secret of the same
name is unavailable, exactly like a missing one. There is no component list
API, and values are never copied into manifests, configuration, operation
snapshots, audit records, logs, traces, or errors.

Values are stored only in `extension_secrets.value_ciphertext`, as AES-256-GCM
ciphertext under the `extension_credential_key` secret, with the associated
data `attricat.extension_secret:{workspace_id}:{extension_id}:{name}`, so a
ciphertext moved to another row does not open. Without the key, setting or
reading a secret fails with `service_unavailable`. Removing the extension
deletes its secrets with its other per-installation state.

A manifest may declare `server.secrets`: at most 32 entries of `{name, title,
description?, required?}` (requires `secrets.read`). Declarations only inform
management, which lists them and warns about required ones that are not set;
a component may still read undeclared names, such as one secret per webhook
endpoint.

A component with `network.request` calls `network.request.v1` with
`host_permission_id`, `method`, `url`, optional UTF-8 `body`, optional safe
`headers`, and optional `secret_headers` entries (`secret`, `header`, optional
`prefix`). The host rechecks the exact enabled release, configuration,
capabilities, grants, and matching host-permission rule on every call. It only
allows query-free HTTPS, validates every DNS answer as public (or, for an
approved private rule, as an approvable private address) before connecting,
pins the connection to those checked addresses, verifies TLS, disables
redirects, streams bounded request/response bodies, applies each rule's timeout
and byte limits, and admits each request against its rule's request budget
(see [Request budgets](#per-rule-request-budgets)); rules without a declared
budget share 60 requests per minute per release. Budgets are counted per API
process; with `CACHE_BACKEND=redis` they are shared across replicas.
Only status and selected safe response headers are returned; response bytes are
base64 encoded.

The broker never automatically retries. A transport failure or timeout before a
response is an **uncertain external outcome** because the peer might have
received the request; callers may retry only when they supply a stable
idempotency key/header whose semantics the destination documents. A timeout
after a response has begun is equally uncertain and is never retried. Durable
operations retain their #253 batch key across a pre-checkpoint replay; a
destination extension must map that stable key to its destination idempotency
key when it performs side effects. `network.request.v1` never grants ambient
sockets.

### Typed catalog access, scoped configuration and commands

The `api` interface in `crates/extension-runtime/wit-host/attricat-extension.wit`
has typed `read`, `write`, `scoped-configuration-get`, and
`scoped-configuration-set` functions. Dynamic attribute and configuration
values are JSON strings bounded to 64 KiB; identifiers, scope kinds, response
shapes, and write selectors are typed WIT records and variants. Components have
no WASI, network, filesystem, database, browser credential, or ambient host
access.

Server components granted `attricat.read` can request a record, direct current
values, or resolved values for a supplied record/context pair. Every typed read
response includes the workspace-owned record, its pinned `BlueprintWithAttributes`
metadata, direct values, and resolved values when requested. Resolved reads use
Attricat's existing context/fallback path rather than a copy in the extension.
`attricat.write` permits only validated scalar writes with an explicit context
ID; ordinary attribute/type/schema validation, audit records, and the domain-event
outbox remain in force. Creates receive [generated values](blueprints.md#generated-values)
like any other create, so an extension does not need to number records from
`record.created.v1`; a write to a generated attribute fails with
`generated_attribute_readonly`. A write made while handling an event inherits the
triggering write's user and token audit attribution, keeps that event's
correlation ID, uses its ID as causation, and is published with `source_kind:
plugin` and `source_name: extension:<extension-id>`. The handler then receives
the event its own write caused.

The 1.0 WIT `event` record carries no source and cannot gain fields. The 1.1
`event-handler` `delivery` record carries the event's `source-kind` and
`source-name`, so a 1.1 handler skips deliveries named
`extension:<its-id>`. A 1.0 `handler` cannot recognize its own writes and must
converge instead: compare the current value and skip a write that would not
change it (the reference example does this).

A handler's write reaches record pages that are open at the time, so a value
an extension calculates after a user's save shows up without a reload or a
client-side contribution. The page follows the record's
[change stream](api.md#record-change-streams) and reads it again when it
moves on. Fields the user has not changed show the new value at once; a field
the user changed too is kept and offered as a conflict. A save the user makes
before the page has the handler's write is resent on the latest values when
the handler only wrote other fields.

This mediation is required: an extension host API must never issue attricat-table
SQL or implement its own validation, projection, audit, or event logic. Every
extension-initiated catalog mutation must use `AttricatMutationService` and its
repository-backed transaction so validation, audit evidence, initiating-actor propagation, and
the transactional outbox cannot be bypassed.

A manifest may declare `scoped_configuration` with an object schema, positive
version, and `blueprint` and/or `attribute` scopes. It requires
`configuration.write`. Attricat persists these values separately from blueprint
schemas and verifies the workspace-owned blueprint revision and attribute on
every get/set. Both attribute-scoped and blueprint-scoped values are
operational. Values are inaccessible after disable, quarantine or grant changes,
and follow an upgrade only when `scoped_configuration.version` is unchanged.

A server manifest may declare bounded `server.commands` (stable ID, handler,
object request/response schemas, and byte limits). They require
`client.commands`. The only browser path is the opaque-frame MessageChannel
`attricat.command`; Attricat validates the command and caller session, then
rechecks contribution, enabled state, exact release, configuration, and grants.
No extension receives browser cookies, routes, or arbitrary fetch access.

## Inter-extension events

The generic Host API v1 call surface provides asynchronous, durable,
extension-owned events as the first inter-extension primitive. It does **not** provide service calls, shared
extension storage, direct networking, browser frame messaging, DOM access,
credentials, or ambient state.

A manifest declares stable exports and compatible consumption ranges:

```json
{
  "permissions": ["events.emit"],
  "event_contracts": {
    "exports": [{
      "id": "inventory.changed",
      "version": "1.0.0",
      "event_type": "plugin.acme.inventory.inventory_changed.v1",
      "schema": {"type": "object", "required": ["sku"]},
      "max_payload_bytes": 4096
    }],
    "consumes": []
  }
}
```

Each export has an independent SemVer version, provider-owned
`plugin.<extension-id>.*.vN` type, object JSON schema, and 1--64 KiB payload
bound. A consumer declares `events.subscribe` and a consumption item with
`provider`, `contract`, and a SemVer `version` range. Enabling a consumer
requires its provider to be installed, enabled, and contract-compatible.
Disabling, removing, or upgrading a provider is rejected when it would break
an enabled consumer.

Capabilities are not global permission. Operators must grant `events.emit` and
an `event_publish` grant for every export; consumers require `events.subscribe`
and an `event_subscribe` grant named `<provider-id>:<contract-id>`. The host
rechecks installation state, exact release, grants, schema, and byte limits on
each publish and delivery. Upgrades clear these grants.

A server component calls `api.call("events.emit.v1", json)` with:

```json
{"contract_id":"inventory.changed","aggregate_kind":"inventory_item","aggregate_id":"<uuid>","payload":{"sku":"ABC-1"}}
```

The host derives type, source, correlation ID, and causation ID; extensions
cannot forge them. Events use the existing transactional outbox and
at-least-once dispatcher. They can be reordered or retried, so handlers must
be idempotent. A faulted component is quarantined, which ends its delivery. Consumers only receive declared provider
contracts; core Attricat event subscriptions are unchanged. A handler that
writes in response to an event should skip its own source (1.1) or converge
(1.0); see
[Typed catalog access](#typed-catalog-access-scoped-configuration-and-commands).

Request/response calls, cancellation, and shared state are deliberately out of
scope for this contract and require a separately versioned design.

## Durable server operations

A release may declare `server.operations`. Its WIT records (`operation-request` and `batch-result`) are the typed, versioned operation ABI; operation IDs, run IDs, batch keys, checkpoint, progress, and completion state are not overloaded into an unversioned host call.
Each operation has a stable ID, component handler selector, object request schema,
and 64 KiB-or-smaller request/checkpoint limits. The `operations` interface in
`crates/extension-runtime/wit-host/attricat-extension.wit` receives a request
containing the run ID, handler selector, configuration snapshot, input,
checkpoint, and durable batch key. The host calls `prepare`, `start`,
`process-batch`, `checkpoint`, `finish`, and cooperative `cancel`. The batch
key is scoped to the run: `<run_id>:<batch_number>`. Every run records the
host ABI version it started under.

Attricat creates one durable run per workspace, pinned installed release, operation,
and idempotency key. The task queue leases the run with a fresh token; every
checkpoint is committed with that same token, so a stale worker cannot advance
progress after a lease expiry. The batch key changes only after a checkpoint
commits. Consequently a crash before checkpoint replays the same batch key, and
a crash after a component's domain commit but before checkpoint is safe only when
the component treats that key as idempotent. Restarts reclaim the pending run
from its last committed checkpoint. Runs never switch to upgraded code: disable,
quarantine and grant loss pause a release-pinned run until that exact release is
authorized again, and an upgrade cancels it. A leased run the upgrade cancels ends
at its next lease, without a cancellation delivered, because no code remains to
receive one. Cancelling queued work is terminal immediately;
cancelling leased work invokes cooperative cancellation at the next batch.

`POST /extensions/{extension_id}/operations` starts a run, while operators can
list `GET /extension-operation-runs`, cancel a run, or replay only a dead-lettered
run through its corresponding `cancel` and `replay` endpoints. Operations
import host-managed `artifacts` resources. Releases need explicit
`artifacts.read` and/or `artifacts.write` grants. Components open only run-bound
approved inputs, read or write at most 64 KiB per call, and exchange opaque
resource handles rather than object keys. An operation caller attaches a ready
workspace file by sending `source_reference: {"input_file_id":"<uuid>"}` to
the existing operation creation endpoint; Attricat locks and snapshots its
metadata/key transactionally with the run. The component opens that attached
input as `open-input("source")`, never by a file ID or object key. Output content is staged locally under
the bounded artifact/run/workspace quotas, committed only after its SHA-256
matches the supplied checksum, and then becomes immutable. Completed output is
available only to an authorized workspace operator at
`GET /extension-operation-runs/{run_id}/artifacts/{artifact_id}/download`; failed,
aborted, and abandoned temporary output is not downloadable and is cleaned up. Configuration,
input, source/destination references, and checkpoints are never returned by the
management API or written to audit metadata. Configuration and diagnostics are
redacted before management-visible persistence; secret-, credential-, password-,
token-, key-, and authorization-named fields are replaced with `[redacted]`.

### Connector catalog calls

In addition to artifacts, operations import `attricat-data.read` and
`attricat-data.batch`. Both take/return the same JSON
shapes as `attricat.read.v1` and `attricat.command.v1` respectively. Calls are
limited to 64 KiB of request JSON and 1 MiB of result JSON; page size is at most
100 and batches at most 100 intents. The host refreshes the release and grant before each call, requires
`attricat.read` or `attricat.write`, and uses the workspace-scoped repository.
Batch requests must carry the current operation request's `batch-key`; that
key is scoped to the run ID and batch number. Intent keys and input hashes are
persisted transactionally with Attricat mutation, audit and outbox, so a replay
of an already applied intent returns `already_applied` without duplicating it.
Callers must keep intent keys stable across retries. The `attricat` interface
also provides connector-shaped `schema`, `page` (1–16 rows), and `upsert-batch`
operations. The upsert body carries `run_id`, the current `batch_key`, blueprint
and context IDs, and up to 100 keyed rows with scalar attribute-code values.
The host rejects mismatched business key values, rechecks grants and invokes
Attricat's validated, audited, idempotent mutation service. Page cursors are
workspace- and filter-bound and include a database-clock high-water mark;
attribute values use retained history to return their as-of values across
batches. Cursors expire after 30 days (before history retention expires).
This is **not** a long-lived MVCC database snapshot: concurrent transactions
committing after the first page and blueprint migrations/publication changes
can affect record membership. For an immutable externally delivered export,
freeze the source or coordinate updates for the duration of the run.

`artifacts.append-output(name, media-type, batch-key, bytes)` accepts 1–65536
bytes per batch and stores an immutable, SHA-256-checked object segment under
the current run and batch key. Replaying the same bytes is a no-op; a changed
payload is rejected. From host ABI 1.9 one batch may append up to 64 segments to an
output: the first under the batch key, and the following ones under the batch key
with `/1` to `/63` added, in order. `finalize-output(name)` assembles bounded segments into a
checksummed, immutable S3-backed output. The host retains segments across
worker restarts and enforces 1 GiB per output, 2 GiB per run and 8 GiB per
workspace. A finalized output is not downloadable until its run completes.
Completed output is retained for 30 days; staging for completed runs is swept
after one hour, cancelled runs after one hour, dead-letter runs after 30 days.
Object deletion is retried from durable tombstones. A dead-letter run cannot be
replayed after its output has expired.

`transfer.fetch-input` accepts bounded JSON control fields
`{host_permission_id,url,transfer_key,offset,max_bytes,etag?,secret_headers?}`;
it fetches one HTTPS byte range (up to 16 MiB) into a run-bound input artifact
and returns its opaque `artifact_id`, ETag, offset and length. Open the ID with
`artifacts.open-input`. Offsets beyond zero require an ETag; the server must
honor the Range and return the same identity. Replaying a transfer key returns
the existing artifact only when the request digest matches. Large sources are
processed as multiple ranges/checkpoints without placing file bytes in JSON.
`transfer.deliver-output` accepts `host_permission_id`, `url`, `method` (PUT or
POST), `artifact_id`, `delivery_key` and optional named `secret_headers`; it
streams a completed output with a stable `Idempotency-Key` header. An uncertain
attempt is recorded **before** network I/O: a timeout, redirect or crash must
not trigger an automatic resend. The response distinguishes `succeeded`,
`failed` with an HTTP status, and `uncertain`. Operators can inspect the
redacted delivery history at `GET /extension-operation-runs/{run_id}/deliveries`
(each entry's `kind` is `delivery` or, for `exchange-v1`, `exchange`, whose
`state` follows its status).
POST is rejected unless the
permission declares `idempotent_delivery: true`; only declare it for a target
that documents support for that idempotency key. Both calls need
`network.request`, a granted host permission with nonzero `max_transfer_bytes`
(maximum 1 GiB), HTTPS, public DNS/IPs (or approved private ones), and no
redirects, proxies, URL query,
URL credentials or ambient sockets. Grants and secrets are resolved anew per
call. The legacy `network.request.v1` remains capped at 1 MiB and is not a
file-transfer API.

`POST /extensions/{extension_id}/operation-schedules` creates a pinned interval
schedule with `operation_id`, bounded validated `input`, optional
`source_reference: {"input_file_id":"<uuid>"}`, empty `destination_reference`,
and `interval_seconds` (60–2592000). `GET /extension-operation-schedules`
lists schedule IDs/status without returning inputs/configuration. `PATCH
/extension-operation-schedules/{schedule_id}` accepts `{enabled,interval_seconds}`.
Each due tick enqueues an occurrence-specific idempotent run through the normal
task queue. Missed intervals and overlaps are skipped; disabled, quarantined
or grant-revoked releases pause occurrence creation, as does a schedule an upgrade
could not move to the new release. Schedules retain
the release and validated input/configuration snapshot, not credentials, URLs
or request bodies. Schedule input whose keys look like credentials (`token`,
`secret`, `password`, …) is refused; the configuration snapshot is only
bounded, since credentials belong in extension secrets and a setting such as
`token_secret` merely names one. Output, progress, status and errors use the existing
workspace-scoped run and artifact endpoints.

### Blueprint connector jobs

Blueprint connector jobs are declared **in the record blueprint YAML**, not
configured through a separate write API. For example (alongside the regular
`format_version`, `code`, `name`, `kind`, views and attributes):

```yaml
connector_jobs:
  - code: csv_export
    direction: export
    extension_id: attricat-connector-csv
    operation_id: export
    interval_seconds: 3600
    input:
      profile:
        version: 1
        blueprint_id: '00000000-0000-4000-8000-000000000001'
        blueprint_version: 1
        context_id: '00000000-0000-4000-8000-000000000001'
        columns:
          - {header: ID, attribute: external_id, kind: string}

  - code: csv_import
    direction: import
    extension_id: attricat-connector-csv
    operation_id: import
    context: en_GB  # workspace context code
    input_file_id: '<ready workspace file UUID>'  # optional if using HTTPS transfer
    input:
      profile:
        version: 1
        blueprint_id: '00000000-0000-4000-8000-000000000001'
        blueprint_version: 1
        context_id: '00000000-0000-4000-8000-000000000001'
        business_key: external_id
        columns:
          - {header: ID, attribute: external_id, kind: string}
```

Connector jobs are validated against the enabled extension, its declared
operation/schema, input file and import context **at blueprint publication**.
An invalid connector rejects publication atomically. Publishing a new revision
reconciles jobs by stable `code`; removed jobs become disabled while their run
history remains available. Set `enabled: false` in the YAML to pause a job.
For the packaged CSV connector, supply its `profile` and columns in `input`;
Attricat overwrites the profile's blueprint ID, version and context on each
run. Export declarations have no channel field: they cover all enabled
publication channels. Interval jobs accept 60–2592000 seconds. An occurrence
that cannot start, such as while its extension is disabled, is skipped: the job
tries again at its next interval.

```http
GET /blueprints/{blueprint_id}/connector-jobs
POST /blueprint-connector-jobs/{job_id}/run
{"idempotency_key":"manual-2026-01-01"}
```

These management routes require `extensions.manage` in the workspace. Inputs
are stored for execution but omitted from the job list. Imports can instead
use a separately granted HTTPS transfer capability.

A manual run returns `run_ids`. Each enabled publication channel in the
workspace gets **one run** for the selected blueprint at its latest published
revision, using that channel as the value-resolution context. The host enqueues
all runs via the existing durable extension-operation background task queue;
interval jobs use the existing operation coordinator to produce the same runs,
skipping overlap. For imports there is one run for the configured context.
The host stores job, blueprint/version, context and channel on each run (the
job/channel IDs appear in the run list), and
rejects connector `schema`, `page` and `upsert-batch` calls outside the
run-bound scope. Scoped runs cannot use the generic catalog read/batch API to
bypass that filter. Export pages include only records **currently published**
for the run's enabled channel. A disabled channel or withdrawn publication is
excluded from subsequent pages; data already delivered externally cannot be
recalled. Retried manual keys return the same run IDs. Run status and artifacts
remain available via `/extension-operation-runs`.

The host enforces page filters from run metadata; the `attricat` interface
signature carries no filter. Existing unscoped operations
and schedules remain available separately. An export job may also declare a
change `trigger` and a destination `connection`, and can be resynced; see
[Connector jobs for exports](#connector-jobs-for-exports).

## Actions and interactive operations

An extension adds commands to Attricat's menus and toolbars as **actions**: a
title and what choosing it invokes. The host renders every action itself, as a
menu item or button, so an action runs no extension code and costs nothing
until it is chosen. Choosing one either calls one of the extension's server
commands or opens one of its dialogs, a single sandboxed frame. An extension
can let a signed-in user process one record from its preview or Explorer row,
or up to 50 selected Explorer records, as a durable background run started
from such a dialog. Core provides the action surfaces, authorization, the run,
its artifacts, and annotations; templates, rendering, result reports and
document history stay in the extension.

### Declaring actions

```json
{"id": "check", "version": 1, "kind": "action", "outlet": "record_header_action",
 "view": "detail", "title": "Check formulas", "icon": "check",
 "invoke": {"command": "check-formulas"},
 "translations": {"pl": {"title": "Sprawdź formuły"}}}
{"id": "generate", "version": 1, "kind": "action", "outlet": "explorer_bulk_action",
 "view": "table", "title": "Generate documents…", "invoke": {"dialog": "documents"}}
{"id": "recalculate-now", "version": 1, "kind": "action", "outlet": "explorer_bulk_action",
 "view": "table", "title": "Recalculate now", "icon": "calculator",
 "invoke": {"operation": {"id": "recalculate", "input": {"mode": "write"}}},
 "when": {"requires_write": true, "max_records": 50},
 "confirm": {"message": "Write recalculated values to the selected records?"}}
{"id": "documents", "version": 1, "kind": "dialog", "artifact": "dialog",
 "outlet": "action_dialog", "title": "Generate documents"}
```

An action has `version` 1, a `title` of at most 64 characters, one action
outlet (`record_action`, `record_header_action`, `explorer_row_action`,
`explorer_action`, `explorer_bulk_action`, or `record_attribute_action`, which
only [field-note](#field-notes) badges reach) and exactly one `invoke`. It
declares no `artifact` or `route`; an extension may place several actions in
the same outlet and declare several dialogs. End a title with `…` when the
action opens a dialog. Every outlet except `record_attribute_action` also
needs the blueprint `view` it belongs to; see
[Where record and Explorer contributions appear](#where-record-and-explorer-contributions-appear).

| `invoke` | Needs | Effect |
| --- | --- | --- |
| `{"command": "<id>"}` | `client.commands` and a `server.commands` entry | Calls the command with the [action context](#action-context); the command endpoint refuses any other command for this action. |
| `{"dialog": "<id>"}` | `client.action_dialog` and a `dialog` contribution | Opens that dialog with the action context. |
| `{"operation": {"id", "input"}}` | `client.operations.start` and an interactive operation | Starts the operation for the action's records with the manifest's `input`, validated against the operation's `request_schema`. The run start endpoint accepts exactly that operation and input from this action. At `explorer_action`, which names no records, only a [blueprint or search operation](#blueprint-scoped-runs-and-file-input). |

Optional fields:

- `when` narrows where the host offers the action, on top of the blueprint
  views that list it; every condition holds for every record. `blueprints` lists blueprint codes; `min_records` and
  `max_records` (at most 50) bound the record count; `has_tags` and
  `missing_tags` name system tags; `requires_write` offers it only to users who
  may change the records. A condition a surface cannot judge, such as tags it
  does not know, does not hide the action, but the host also enforces
  `requires_write`: the action's command and operation runs refuse records the
  user may not write. An `explorer_action` names no records, so it cannot
  declare `requires_write`.
- `confirm` (`message` of at most 280 characters, optional `destructive`) shows
  a host confirmation before the action runs.
- `icon` names one of the host's icons: `alert`, `calculator`, `check`, `clock`,
  `download`, `file`, `info`, `link`, `refresh`, `search`, `send`, `settings`,
  `sparkles`, `tag`, `wand`.
- `translations` maps language codes (`pl`, `pt-BR`) to `{"title"}`; the host
  shows the viewer's language, then its base language, then `title`. Any
  contribution with a title may declare them.

The host also lists the actions the current page offers in its command palette
(Ctrl/⌘+K), with the same conditions and states as the page's menus and
buttons.

### Where record and Explorer contributions appear

A generic extension cannot know which blueprints a workspace uses: solution
packs apply them under any prefix, and configuration chooses them. So a record
or Explorer contribution declares the blueprint view it belongs to, and
appears only on blueprints whose view lists it, the way a table column already
names an extension cell.

| `view` | Outlets |
| --- | --- |
| `detail` | `record_action`, `record_header_action`, `record_tab`, `record_form` (form assists: the form edits the record the detail view shows) |
| `table` | `explorer_row_action`, `explorer_bulk_action`, `explorer_action` |

Manifest validation refuses a contribution at one of these outlets without
`view` or with the other view, and `view` at any other outlet.

An `explorer_action` or `explorer_bulk_action` that suits any blueprint, such as
an import or export, may set `"placement": "every_blueprint"` next to
`"view": "table"`. It then appears on every blueprint without being listed,
after the listed actions; a view may still list it to choose its position. Its
`when` conditions and the user's permissions apply as usual. Manifest validation
refuses `placement` anywhere else.

Navigation,
routes, panels, publish checks, export mapping, audit and data-health panels,
field-note actions (`record_attribute_action`), cells and attribute editors
are unchanged: they are shared by every blueprint or already named explicitly.

A record blueprint's `views.detail` and `views.table` may list `extensions`:
at most 32 distinct `<extension-id>/<contribution-id>` entries, in display
order. A view that only places extensions needs no layout or columns; the page
keeps its default fields and the Explorer its default columns:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/recalculate, acme.invoicing/issue-invoice, acme.stock/history]
  table:
    type: table
    extensions: [acme.stock/recalculate-selected]
```

- Only listed contributions that target that view appear there, in list
  order. The order also decides which record actions show before **More**
  and the order of record tabs and form assists. `when` still applies on top
  (`requires_write`, `max_records`, tags, `when.blueprints`).
- An entry naming an extension or contribution that is not installed or not
  enabled is ignored, so a blueprint or solution pack may list an extension
  installed later or separately. An entry whose contribution exists but
  targets another view, or declares no view, is accepted, and the definition
  editor and solution-pack plans warn about it. Saving checks an enabled form
  assist's watched and proposed fields against the blueprint.
- The lists are part of the blueprint revision: publishing a revision changes
  them, and records keep what their own revision lists until they are
  migrated. Solution packs declare them in blueprint YAML; IDs are global, so
  entries are not rewritten.
- `GET /extensions/runtime?blueprint_id=&blueprint_version=` returns only the
  placed contributions of that published revision, with `display_order` from
  the list; every surface (record buttons, the **Actions** menu, tabs, form
  assists, the Explorer row menu, bulk menu and toolbar, and the command
  palette) reads it. Without a revision the runtime lists every contribution,
  for the native runtime.
- The host enforces the lists like `requires_write`: an action's command and
  an operation started from an action or from the dialog an action opens are
  refused (`forbidden`) unless every record's blueprint revision, and the
  revision the request names, lists the contribution in its view. A dialog
  runs where one of the actions that open it may. A form assist the revision
  does not list is not found. Commands a tab or dialog frame calls itself
  carry no record context and are not checked this way.
- The workspace extension layout no longer arranges these outlets; it refuses
  them and drops stored entries for them.

Installed releases that predate `view` declare none at these outlets, so they
appear on no blueprint until a release that declares it is installed.

### Action context

The host builds the context an action passes on from its own state; nothing
comes from extension code:

```json
{
  "context_version": 1,
  "action_id": "generate",
  "outlet": "explorer_bulk_action",
  "blueprint_id": "<uuid>",
  "blueprint_version": 3,
  "context_id": "<uuid or null>",
  "record_ids": ["<uuid>", "<uuid>"],
  "locale": "pl"
}
```

Record-page and row actions use a one-item `record_ids`; `explorer_action` is
revision-wide and sends none. A badge's action adds the field's
`attribute_code`. `context_id` is the effective value-resolution context of the
surface (the preview's selected context or the Explorer context), or `null`
for the workspace default. `locale` is the viewer's language. Selections
contain only saved records from one blueprint revision in display order; the
host never widens them to hidden rows or to all matching results. Generation
reads saved data only: when a selected record has unsaved editor changes in the
tab, the host-owned dialog says so and offers the editor.

A command receives this object as its payload; declare it in the command's
`request_schema`. While it runs the host shows a progress notification. It then
reads these optional fields of the response and ignores the rest:

| Field | Effect |
| --- | --- |
| `notification` | `{"message", "severity"}` shown as a host notification (`success`, `info`, `warning` or `error`). |
| `refresh` | `true` reloads the host's views of the action's records and the Explorer's results. |
| `navigate` | `{"record_id"}` opens a record; `{"route"}` opens one of the extension's own `route` contributions. |
| `download` | `{"run_id", "artifact_id"}` downloads an output of one of the user's own runs of this extension. |
| `open_dialog` | A dialog of the extension, opened with the same context. |

A failed command shows a host error naming the action. An operation action
shows that its run started and, when the run ends, reports its outcome and
reloads the records it ran on; runs a dialog starts do the same. A dialog
receives the context as `attricat.context`; its frame may start interactive
runs for those records and close itself with `attricat.dialog.close()`.

### Actions the agent runs

A release granted `agent.actions` lets the workspace [agent](api.md#agents)
run its command and operation actions. The capability adds no contribution:
the agent reaches the actions the extension already places on record pages and
in the Explorer, for the user it works for and after that user's approval.
Declare it under `optional_permissions` so that a workspace can withdraw the
agent without disabling the extension.

The agent's `list_extension_actions` tool takes 1-50 records the initiating
user can read, all of one blueprint revision, and returns the actions the app
would offer for them:

- the action's outlet is `record_action`, `record_header_action` or
  `explorer_row_action` and there is one record, or it is
  `explorer_bulk_action`;
- a view of the records' blueprint revision lists it, or it is placed on every
  blueprint;
- its `when` holds for every record. The host knows each record's blueprint,
  system tags and whether the user may change it, so here every condition is
  judged.

Toolbar actions (`explorer_action`), actions that run a search operation, and
field-note badge actions
(`record_attribute_action`) are never offered: the first names no records, the
second runs on what a person searched for, and the third needs the badge's field. A dialog action and an operation action
that `accepts` a file are listed as not runnable, so the agent can tell the
user where to find them. Field-note action states are not consulted.

`run_extension_action` is a change the user approves. The approval names the
action's title, the extension and the records, and quotes the action's
`confirm.message`. Approved, the host checks all of the above again, and
that the installed release and the records' blueprint revision are still the
ones proposed, then:

- for `{"command": "<id>"}`, calls the command with the
  [action context](#action-context) of the action's own outlet, with `locale`
  set to the conversation's language. The initiating user needs a
  workspace-wide `records.write` grant, as the command endpoint requires. Of
  the response the agent receives `notification` (its message cut to 500
  characters) and `navigate.record_id`; `refresh`, `download`, `open_dialog`
  and a `navigate.route` drive the app's views and are ignored. A rejection
  reaches the agent with its code and reason, with secrets removed.
- for `{"operation": {"id", "input"}}`, starts the interactive run with the
  manifest's `input`, exactly as the action would. The run belongs to the
  initiating user, appears under **Profile → Extension runs**, and the agent
  reads its status, progress and output names with `get_extension_action_run`.

Writes a command makes are audited as `attricat.agent.run_extension_action`
with the agent run, tool call and approver, and published with the extension
as event source. Auto-approval never covers an extension action.

### Field notes

An extension describes records' fields and files with **field notes**, which
the host renders beside them on record pages and as badges in the Explorer's
cells; no extension code runs beside a field. The manifest names one source:

```json
"record_field_notes": {"version": 1, "source": {"command": "describe-fields"}}
"record_field_notes": {"version": 1, "source": {"client": "notes-handler"}}
```

The release needs `client.record_field_notes`. A **command** source (which,
like every command, needs `client.commands`) is called by the host with a
batch of up to 25 records:
`{"records": [{"record_id", "blueprint_id", "blueprint_version"}], "context_id",
"locale"}`. The context is always concrete, the workspace default when the
page names none. Declare that shape in the command's `request_schema`. Both
sources answer with the
[`extension-field-notes-v1`](../contracts/extension-field-notes-v1.schema.json)
contract:

```json
{
  "records": {
    "<record uuid>": {
      "attributes": {
        "price_gross": {
          "badge": {"label": "Computed", "tone": "info", "icon": "calculator",
                    "tooltip": "price_net * 1.23", "action": "recalculate-field"},
          "note": "price_gross = price_net * 1.23 · Feeds price_deposit"
        }
      },
      "files": {"<file uuid>": {"note": "Last document: summary template, separate PDF."}},
      "actions": {"recalculate-record": {"disabled": "Formulas are invalid"}}
    }
  },
  "cacheable": false
}
```

On a record page the host renders a badge as a chip and the note as caption
text in one row below the field, and a file's note below the file. In the
Explorer it adds the badges after the cell's value, with the note in the
badge's tooltip. Text is never markup. A badge's `tone` is `neutral` (the
default), `info`, `success`, `warning` or `error`; its tooltip also names the
extension. `badge.action` names one of the extension's actions at the
`record_attribute_action` outlet, which appear in no menu: choosing the badge
runs that action with the field's `attribute_code` added to its
[action context](#action-context). `actions` gives the state of the
extension's actions for that record: `{"disabled": "<reason>"}` shows one
disabled with its reason, `{"hidden": true}` leaves it out; actions not named
are available.

`POST /records/extension-field-notes` with
`{"record_ids", "context_id", "locale"}` (up to 100 records) asks every enabled
command source in parallel and answers
`{"records": {"<id>": [{"extension_id", "extension_name", "attributes",
"files", "actions"}]}, "incomplete": false, "client_sources": [...]}`. Only
records the caller may read are answered. Each answer must match the command's
`response_schema` and the contract; the host keeps notes only for the records'
attributes (including attached reusable attributes) and current files, and
states and badge actions only for actions the extension declares. A provider
that fails or breaks the contract is left out and logged. One that has not
answered after two seconds, typically while its component compiles on first
use, is also left out, but keeps running so the next request finds it ready;
`incomplete` is then `true` and the web app asks again shortly. The host reuses
an answer for 30 seconds, or for an hour when the extension marks it
`cacheable`, while the record, its annotations, the context and the language
are unchanged.

A **client** source names a `client_frame` artifact that the web app runs
headless, in one sandboxed frame per release started on first use. The module
exports `handle(request, attricat)`, which receives
`{"record_ids", "context_id", "locale"}` and returns the same contract. Its
only host call is `attricat.request(path)`, which needs `attricat.read`; it
cannot run commands, use storage or render anything. The web app checks the
answer against the contract's limits and keeps it only for records the server
confirmed the viewer can read; an answer later than two seconds is asked for
again.

### Form assists

A **form assist** watches fields of an open record form and proposes values
for other fields, for rules too rich for a blueprint's
[`default_from`](blueprints.md), such as customer-specific prices, discounts or
unit conversions. It is a `form_assist` contribution at the `record_form`
outlet; the host draws nothing for it, so it has no artifact or title:

```json
{
  "id": "customer_price",
  "version": 1,
  "kind": "form_assist",
  "outlet": "record_form",
  "view": "detail",
  "form_assist": {
    "command": "propose-price",
    "watch": ["item", "quantity", "customer"],
    "proposes": ["unit_price_net", "discount_percent"]
  }
}
```

The release needs `client.form_assist` and, for the command,
`client.commands` and a `server_wasm` artifact. `watch` and `proposes` each name
1 to 16 attribute codes, and `when` may only narrow the assist by
`blueprints`. A blueprint runs the assist by listing it in its detail view,
like any [detail contribution](#where-record-and-explorer-contributions-appear):

```yaml
views:
  detail:
    type: stack
    extensions: [acme.pricing/customer_price]
```

When the assist's release is enabled, saving (including
`POST /blueprints/validate` and solution-pack application) checks that each
watched code is a scalar or relationship field of the blueprint and each
proposed code an editable scalar (not a relationship or file, `readonly`,
`generated`, a balance or set by a movement). An entry for an assist that is
not enabled is kept and ignored until it is.

While a new record is entered, in the record form or a new row of an editable
incoming relationship table, a change the user makes to a watched field calls
the assist once the user pauses (400 ms). The web app lists a revision's
assists with `GET /records/form-assists?blueprint_id=&blueprint_version=`,
which answers `{"assists": [{"extension_id", "extension_name", "id", "version",
"watch", "proposes"}]}` for the assists of enabled releases granted
`client.form_assist`, and calls one with `POST /records/form-assist`:

```json
{
  "extension_id": "acme.pricing", "id": "customer_price",
  "blueprint_id": "<uuid>", "blueprint_version": 3,
  "record_id": null, "context_id": null,
  "values": {"quantity": 3},
  "relationships": {"item": ["<record uuid>"]},
  "edited": ["discount_percent"]
}
```

`values` and `relationships` may only name the assist's watched and proposed
fields, of the matching kind (otherwise `422 invalid_input`), with at most 100
targets per relationship. The command receives a strict context with every
watched and proposed field, `null` when empty, and only targets the caller can
read, each with its blueprint code:

```json
{
  "version": 1,
  "assist": "customer_price",
  "blueprint": {"code": "order_line", "id": "<uuid>", "version": 3},
  "record_id": null,
  "context_id": "<uuid>",
  "values": {
    "item": [{"record_id": "<uuid>", "blueprint_code": "product"}],
    "quantity": 3,
    "customer": null,
    "unit_price_net": null,
    "discount_percent": 5
  },
  "edited": ["discount_percent"]
}
```

`context_id` is always concrete, the default context when the form names none;
`edited` lists the proposed fields the user has edited. The command may read
the catalog with the extension's own grants (`attricat.read`). Declare the
context's shape in its `request_schema`. It answers with the
[`extension-form-assist-v1`](../contracts/extension-form-assist-v1.schema.json)
contract:

```json
{
  "proposals": [
    {"attribute_code": "unit_price_net", "value": 12.4,
     "note": "Contract price for ACME"}
  ]
}
```

The answer must match the command's `response_schema` and the contract (at
most 16 proposals, notes up to 140 characters of plain text). The host keeps
the first proposal per field for declared, unedited `proposes` fields whose
attribute accepts the value by its type and `value_schema`, in the stored form,
and drops the rest. It answers `{"outcome": "answered", "proposals": [...]}`;
an assist that fails or breaks the contract answers `"failed"` with no
proposals, and one that has not answered after three seconds (typically while
its component first compiles) `"timed_out"`, while it keeps running so a later
call finds it ready. A disabled extension or a revoked grant makes the assist
disappear from the list and its calls `404 not_found`.

The form applies each proposal as an unsaved change, only when the user has not
edited that field, and shows the note under the field (or "Suggested by
<extension>"). An answer to watched values that changed meanwhile is discarded,
and a failure, timeout or unavailable assist leaves the form as it is; a
blueprint never depends on an extension being healthy. Nothing is saved until
the user submits the form. Changes the form makes itself (defaults and
proposals) do not call assists.

`default_from` applies first: choosing a target fills defaulted fields at once,
and an assist proposal may then replace a value that only came from
`default_from`, never the other way round. On save the server applies
`default_from` only to fields the request leaves empty, so a kept proposal
wins. Assists run only in the record form: the API, imports, workflows and
other extensions never call them, and the server does not enforce their
proposals. Extensions that need a rule on every write keep using event
handlers.

### Interactive operations

A `server.operations` entry exposes itself to these actions with:

```json
{"id": "generate", "handler": "generate", "request_schema": {"type": "object"}, "interactive": {"version": 1, "max_selection": 50}}
```

`max_selection` is 1–50. The release needs `client.operations.start`. The run
reads its selection through the `selection` interface of
`crates/extension-runtime/wit-host/attricat-extension.wit` and can write
annotations with the `annotate` catalog intent.

Starting a run (through `attricat.operations.start` or
`POST /extensions/{extension_id}/{contribution_id}/operations`) checks the
enabled exact release, the contribution's capability, the declared operation,
its request schema and byte limit, and that the caller can read every selected
record. One unreadable or mismatched record rejects the whole selection. The
host then freezes, in one transaction, the initiating user (and token, if any),
release, operation, validated input, configuration snapshot, effective context,
contribution, and ordered membership. A context cannot be deleted while a
pending or running run reads from it. Idempotency keys are scoped to the user;
an identical retry returns the same run and a changed request with the same key
is rejected.

Inside the run:

- `selection.describe()` returns the count, blueprint revision, and context.
- `selection.page(cursor, limit)` returns 1–10 members with saved values
  resolved in the run's context, the caller's own annotations
  (`{tags, metadata, revision}`), `blueprint_id`, `blueprint_version`,
  `updated_at`, and the page's `read_at`. Pages stay under the 64 KiB host
  bound; a member that alone would exceed it is returned as `too_large`.
  Members the initiator can no longer read are `unavailable`; deleted members
  are `deleted`. Membership and access are separate: frozen membership never
  grants access.
- `attricat-data.read` answers `record` for a record linked from the
  selection (a member, a live record whose relationship value targets a
  member, or a live record reached from those through at most
  `MAX_SELECTION_LINK_HOPS` = 3 relationship values; incoming links are
  followed only into the selection; past `MAX_SELECTION_LINK_ANCHORS` =
  10,000 values pointing at the selection, only members, and each
  invocation remembers the records it found linked), `incoming` from a member with the items
  the initiator cannot read left out, and the `blueprint`/`context` code
  lookups. Each record read also needs the initiator's current
  `records.read`. Other reads and the connector `attricat` interface calls
  are rejected.
  `attricat-data.batch` accepts only `update`, `relationships`, and `annotate`
  intents for members of the selection, and checks the initiator's current
  grants for each intent (`records.write` for values, `records.read` for
  annotations, and `records.read` on every record a relationship links to,
  selected or not). Writes are audited as `attricat.extensions.operations.write`
  with the initiator as actor and the extension as event source.
- Before every batch the host checks that the initiator is still an active
  workspace member (and that a token-started run's token is still live). If
  not, the run fails closed with `initiator_access_revoked` instead of
  continuing under the installer's grants. An operator can replay the
  dead-lettered run after access is restored, unless its selection context
  has since been deleted (`409`); start a new run instead. A cancellation requested
  before access was lost is still delivered to the extension's `cancel`
  export, whose host calls are checked against the initiator's current
  access; the run then ends `cancelled`, or fails closed if `cancel` fails.

Disable, quarantine, grant loss, and upgrade pause interactive runs exactly as
they pause other release-pinned runs. Existing administrative operations,
schedules, and connector jobs keep their separate contracts.

### Blueprint-scoped runs and file input

An operation declared with `interactive: {"version": 1, "scope": "blueprint"}` runs
for one blueprint revision with no selection. `selection_scope` stores this on the
run rather than inferring it from having no members, so a run that loses members
can never widen. Starting one needs a workspace-wide `records.write` grant.
`check_batch_scope` confines its batches to `create` and `upsert` intents of that
revision, without system tags or metadata; `apply_extension_attricat_create` then
checks the initiator's live grants for the new ID (only a workspace grant covers an
ID that does not exist) and read access to link targets. Record reads stay refused,
and `attricat.schema` works only for the run's own revision. A toolbar
(`explorer_action`) operation action must start a blueprint or search operation; a
blueprint operation starts nowhere else.

An operation action's `accepts` lists media types, and needs `client.files.upload`
and `artifacts.read`. The host picks the file and posts it to
`/extensions/{id}/{contribution_id}/input-uploads`, which detects the type from the
content (`detect_input_mime`; text is named by its extension, because browsers
disagree on what they declare) and stores it bound to the caller and the extension,
`ready` at once with no processing jobs, since nothing displays or searches it. A
dialog that declares `accepts` asks for the file itself with
[`attricat.files.pick`](#client-api) and passes its ID to `operations.start`. A run
does not use the file up, so one upload can serve a check and then an import. Only
that user can pass it as `input_file_id` for that extension within
`EXTENSION_INPUT_UPLOAD_LIFETIME_SECONDS`. The file lifecycle then keeps the object
while a pending run's input artifact needs it.

`artifacts.read-range(handle, offset, max-bytes)` (host ABI 1.9) reads up to 4 MiB
of an input from any offset, so a batch continues where the last one stopped.
`artifacts.read` only moves forward from the start, at most 64 KiB at a time.

#### Importing records in bulk (attricat:host 1.9)

`blueprint-records` gives a blueprint run what an import needs beyond `create` and
`upsert` intents. It is linked everywhere but answers only in a blueprint run (and,
for `describe` and `page`, a [search run](#exporting-a-whole-search-attricathost-19)),
acts as the run's initiator with their current access, and needs `attricat.read`
(`describe`, `resolve`, `page`) or `attricat.write` (`write`).

- `describe()` returns the run's revision as an import sees it: the attributes a
  client may write (no files, owned records, generated values or balances) with
  their names in every workspace language, choices, whether contexts can hold
  their own values and how links can be named; the context codes; and the
  blueprint's unique keys.
- `resolve({attribute_code, match, texts})` finds the records up to 500 texts name
  in a relationship attribute, by `label` or by the target's `key`. Texts compare
  as case-insensitive unique keys do. Records the initiator cannot read are left
  out, so a text can match none, one or several. A label lookup reads every target's
  label, so it is refused past 50,000 target records; use keys there, and resolve
  each distinct text once.
- `write({batch_key, dry_run, update_key, rows})` creates or updates 1-50 records,
  with at most 1,000 values and 1 MiB of JSON, in one transaction through the record batch path, so
  rows get the validation, rules and limits of any other write. `update_key` names
  a unique key of any number of attributes; a row whose key matches a record updates
  it. A row's `values` and `links` name attributes and contexts by code.

`write` answers one outcome per row, in order: `status` (`applied`,
`already_applied`, `validated` or `rejected`), `effect` (`create` or `update`),
`record_id`, and for a rejection an `error` with the `code`, `message` and `details`
of an API error. A rejected row is undone alone. `batch_key` must be the current
batch's; an applied row is remembered under it and its `key`, so a replayed batch
reports it as `already_applied`, and the same key with other input fails the call.
A dry run rolls back, so it cannot see rows of other calls: an extension checks for
values repeated within its input itself.

#### Exporting a whole search (attricat:host 1.9)

An operation declared with `interactive: {"version": 1, "scope": "search"}` runs on
everything a record search finds, up to 50,000 records. Only `explorer_action` and
`explorer_bulk_action` actions may start one, and it declares no `max_selection`.
The start request sends `selection.search`, a `POST /records/search` body, with no
`record_ids`. The server runs that search as the caller and freezes the record IDs
in the search's order; more than the limit is refused with
`422 extension_run_search_too_large`. The records' values are not frozen.

A search run only reads: every write is refused, and `selection.page` does not
answer. `blueprint-records.describe()` adds `record_count` and `used_contexts`, the
contexts that hold their own values, by attribute. `page({cursor, limit})` returns
up to 200 records with each context's own values and links by name; it may return
fewer to stay within 1 MiB, so follow `next_cursor` until it is null.

Records the initiator cannot read are left out when the run starts and again as each
page is read; `skipped` counts those a page lost, and linked records they cannot
read are not named. Unlike a selection run, a finished search run stays readable
and downloadable by its initiator until its outputs expire, even if they lose
access to some of its records.

### Runs, results, and retention

Users follow their runs under **Profile → Extension runs**
(`/profile/extension-runs`) and through `GET /extension-runs`. Execution
status (`queued`, `running`, `cancelling`, `cancelled`, `completed`, `failed`)
is separate from the extension's domain outcome: a completed run can report
per-record failures. Extensions report progress as a bounded object; the host
displays the optional fields `completed`, `total`,
`outcome: {succeeded, failed, skipped}`, and `results`, the per-record list
whose failed entries it shows with their messages. A fatal runtime failure quarantines
the extension and pauses the run, which stays pending until the extension is
enabled again or the run is cancelled.

Runs started in a tab are polled only while active and announced with a
notification that links to the run, so users can close the dialog or leave the
page. The tab keeps the runs it watches in `sessionStorage`, so a reload still
announces them. A failed run's notification quotes its message; a completed
run that reports failed records gets a warning with the count and the first
failed record's message. Only the initiator and `extensions.manage` operators can see a run.
Operators can read, cancel, or download any run, except with `?scope=own` on
`GET /extension-runs/{run_id}`, its `cancel` and artifact `download` routes,
which limits every caller to runs they started. Run responses include
`initiated_by_me`. The initiator can always
cancel their own run (cancelling reveals nothing about the selection), but can
read or download a selection run only while they can still read every selected record:
because a combined artifact may contain any member, losing access to one
member denies every download of that run. Outputs are downloadable only after the run
completes and for 30 days; history keeps the run but marks outputs expired.
Finalized outputs carry the extension's output name as the download filename.

## Extension-owned record annotations

With the `attricat.annotations.write` capability an extension can patch its own
annotation namespace on a record: tags named `<extension-id>:<tag>` and the
object at `system_metadata[<extension-id>]`. Callers supply only local names; the
host derives the namespace from the extension's provenance, so one extension can
never write another's. The intent is available from operation batches and
from any `attricat.command.v1` batch (for example a client command) when the
capability is granted; an annotation-only batch does not need `attricat.write`.

```json
{"kind": "annotate", "intent_key": "doc-<run>-<record>", "record_id": "<uuid>",
 "add_tags": ["document-generated"], "remove_tags": [],
 "set_metadata": {"last_document": {"template_version": 2}}, "remove_metadata": [],
 "expected_revision": null}
```

Patches are bounded (1–32 operations, local names of 1–64 ASCII letters,
digits, `.`, `_`, `-`), unambiguous (a tag or key appears once), and applied
under the record row lock against current state, so concurrent writers of
other namespaces never lose changes. Setting a key replaces its whole value.
`expected_revision` makes a write conditional; a retried intent key is
recognized as `already_applied` before the revision is compared. Applied
outcomes include `annotation_revision`. Each change is audited and emits
`record.annotations_changed.v1`; it does not change the record's `updated_at`,
so an extension's own bookkeeping never makes its output look stale. A tag
change runs the record's checks and on-save enforcing rules when any of them
uses `has_tag` or `missing_tag` on the record, and is rejected like any other
write that would violate them. Do not
store signed URLs or secret inputs in annotations, and do not treat a tag as
proof that a download is available: resolve that through the run and artifact
APIs.

A namespace is claimed on the extension's first annotation write. If records
already carry data under that name, the write is rejected until an operator
adopts it with `POST /extensions/{extension_id}/annotation-namespace`
(inventory with `GET`); adoption never renames or deletes existing values. The
names `attricat`, `attricat.sample`, `catalog`, `core`, and `system` cannot be
claimed. Claims are kept across disable, upgrade, and removal, and annotations
are preserved. Generic writes (record create and `PUT`, duplicate, workflow
annotation actions, and legacy extension `create`/`upsert` fields) cannot
change a claimed namespace. Operators repair or clean up a namespace on one
record with `POST
/extensions/{extension_id}/annotation-namespace/records/{record_id}`.

## Export platform (attricat:host 1.1)

Host ABI 1.1 adds what marketplace and storefront exporters (Amazon SP-API,
Shopify Admin GraphQL, Allegro REST) need without ambient network, file
system or credential access. The integrations themselves live in their own
repositories. The reference extension, `attricat-extension-example`, contains
a test exporter for all three, a local mock of their APIs and an end-to-end
script; see [Testing exports locally](#testing-exports-locally).

### Handler and batch outcomes

A component built for the `outcome-extension` world exports `event-handler`,
whose `handle-event(event, delivery)` returns `result<_, failure>`, and
`deferrable-operations`, whose `process-batch` returns
`result<batch-outcome, failure>`. `failure` (interface `outcomes`) is one of:

| Case | Event handler | Operation batch |
|---|---|---|
| `rejected { code, message, record-id?, connection? }` | Recorded, never retried; the delivery completes, and other records the handler leased become `retrying` with error `handler_rejected` | A rejection that names a record, from an extension with `exports.mappings`, settles that record and replays the batch after a second, so the component finds the record settled and moves on. A newly settled record is progress and is not counted; a repeated rejection, or one of a record another worker holds, counts toward the 100 waits in a row below; a record another worker holds is replayed once that worker's lease ends. A rejection that cannot be recorded (for example for an unknown connection, or of a record outside the run's scope), and any other rejection, dead-letters the run with code `rejected`, without retries; the run's `last_error_message` keeps the rejection's code as `{"rejection_code": "…"}`, with the message's fields when the message is a JSON object |
| `retry { message, after-ms? }` | Retried for this handler only, after `after-ms` or a backoff (5 s doubling to 1 h), up to 10 attempts, then recorded as `exhausted`; records the handler still leases become `retrying` with error `retries_exhausted` and their leases end | The batch is retried with the same batch key after the delay. With `after-ms` it waits like a deferral, without spending the task's failure budget, up to 100 times in a row before a completed batch; past that, and without `after-ms`, it is a failure within that budget. A replayed dead-lettered run starts with fresh failure and deferral budgets |
| `fault(message)` | Quarantines the installation; records the handler leased become `retrying` with error `handler_fault` | Fails the run and quarantines the installation |

Traps, fuel or memory exhaustion, timeouts and invalid batch results are
faults. An error returned by a 1.1 lifecycle export (`prepare`, `start`,
`checkpoint`, `finish` or `cancel`) fails the run without quarantine. A
rejection that
names a record from an extension with `exports.mappings` also sets that
record's [export status](#per-record-export-status) to `rejected` with the code
and message. When the rejecting run or handler delivery holds the record's
lease, the rejection settles the revision it leased and ends that lease; while
another one holds it, that push settles the record instead. A rejection of a
revision older than the mapping's is ignored. A connector run's rejection
without a `connection` belongs to the run's connection; any other rejection
without one belongs to the extension's default destination. A handler's
rejection of a record other than the event's is settled at that record's
revision when the event happened. Handler outcomes are stored per
event and handler in `extension_handler_attempts`: handlers that already
completed are not invoked again when another handler of the same event is
retried. Rejected and exhausted outcomes stay visible for 30 days
(`GET /extensions/{extension_id}/export-status` lists them as
`handler_failures`); the domain-event retention sweep deletes an event's
outcomes with the event, so a `DOMAIN_EVENT_RETENTION_DAYS` below 30 shortens
that. `delivery` carries the event's `sequence`, the record's
`record-revision` for record content events, the `attempt` number, and the
event's `source-kind` and `source-name`.

A 1.0 component keeps its released behavior: any `handle-event` error
quarantines it. A run whose release loses its authorization during a batch
(disabled, quarantined, grant revoked) pauses instead of failing, like a run
that finds it unauthorized before the batch.

`batch-outcome` adds `resume-after-ms` to the 1.0 batch result: the host
commits the checkpoint, releases the run's lease and re-queues it after the
delay (at most 24 hours), instead of at once. Use it to wait for an Amazon
feed, to poll Allegro offer commands or to back off after a throttle. The run
list shows `resume_at` while it waits.

`clock.now()` returns UTC wall-clock time for token expiry, poll scheduling and
feed timestamps.

### Record revisions and the mapping store

Every record has a `content_revision`: the sequence of the latest domain
event that changed its values, relationships, publication or lifecycle
(`record.created`, `updated`, `deleted`, `migrated`, `published`,
`unpublished`, `attribute_value.changed`, `restored`, `relationship.changed`).
It is read from the event outbox, so it is monotonic per record and writing
an event never locks the record row. Annotation changes do not advance it, so an exporter's
own bookkeeping never makes its output look stale. Publication events count
only for the channel being read: connector page rows count those of the run's
channel, and reads without a channel (typed `api.read` records) count none, so
publishing to another channel never makes an export look stale. Typed
`api.read` records, connector page v2 rows and `event-handler` deliveries
carry it; a delivery's revision is the event's own sequence.

The host keeps a mapping per installation, connection and record in
`extension_export_mappings`: the external ID (indexed), named external IDs,
the last pushed content hash and record revision, a status, the last error and
timestamps. It is sized for full catalogs (a 100,000-record test keeps every
mapping with index-backed lookups) and is workspace-scoped. Rows are deleted
with their record or connection; a soft-deleted record keeps its row so the
exporter can withdraw the item. Components with `exports.mappings` use these
`api.call` operations from handlers and runs alike:

| Operation | Request | Result |
|---|---|---|
| `mappings.get.v1` | `{connection?, record_id}` or `{connection?, external_id}` | `{mapping}` or `{mapping: null}` |
| `mappings.list.v1` | `{connection?, status?, after?, limit?}` (1–100) | `{mappings, next}` |
| `mappings.begin.v1` | `{connection?, record_id, record_revision, lease_ms?, force?}` | `{outcome: "proceed", lease_token, mapping}`, `{outcome: "stale", mapping}` or `{outcome: "busy", lease_until}` |
| `mappings.commit.v1` | `{connection?, record_id, lease_token?, status, record_revision?, external_id?, external_ids?, content_hash?, error?}` | `{mapping}` |
| `mappings.release.v1` | `{connection?, record_id, lease_token}` | `{released}` |
| `mappings.delete.v1` | `{connection?, record_id}` | `{deleted}` |

Inside an operation run, `begin`, `commit`, `release` and `delete` accept only
records in the run's scope: records of a connector run's blueprint (including
deleted, unpublished and older-version records it withdraws), or an
interactive run's selected records. A connector run writes only its own
connection's mappings, and a run confined to selected records only theirs;
a connector run of a connection also sends only that connection's token, and
one of the default destination sends no connection token.

`begin` is the guard against reordered and duplicated work. It answers
`stale` for a revision older than the mapping's, whatever its status, since
the commit would be refused after the push, and for a deleted record, whose
mapping accepts only a `withdrawn` commit. At the mapping's own revision it
answers `stale` when the mapping is settled (`synced` or `rejected`; a
`withdrawn` record published again unchanged is pushed again), unless an operator requested a retry or `force` is set. Otherwise it leases the record for `lease_ms` (default 2 minutes, at most
15) so an event handler and a connector job never push the same record at the
same time. A retried delivery or batch takes its own earlier lease back, keeping its
token, so an earlier attempt still pushing can commit. A
leased `commit` without `record_revision` is for the leased revision. `commit` records the result and releases the lease; without a lease
token it fails while another worker holds a live lease, and a result for an
older revision than the mapping's is refused, so a late push never replaces a
newer outcome. A result recorded without a lease leaves an operator's pending
retry standing, since its attempt may have begun before the retry, and a
rejection the mapping already records changes nothing. `delete` is refused
while another worker holds a live lease (pass `lease_token` for your own). A refused commit still ends its own lease. A component that
fails a batch should
release the leases it holds. Statuses are `pending`, `synced`, `rejected`,
`retrying`, `uncertain` and `withdrawn`.

Large destination reference data (taxonomies, product-type definitions,
category parameter caches) belongs in extension storage, whose quota is
65,536 keys and 256 MiB per installation (64 KiB per value).

### Per-record export status

The mapping status is the per-record, per-destination export status. The web
app shows it:

- on the record page, in an **Exports** tab with the status, external ID,
  destination error, last sync, a **Preview** of the destination payload and
  **Retry**; a warning chip in the record header opens it when an export was
  rejected, is uncertain or is retrying;
- in the Explorer, as an **Export status** filter;
- on Data Health, as an **Exports** card with counts per extension;
- on the extension's management page, as per-connection status counts, the
  records in a chosen status with retry, and failed handler deliveries.

Counts and the management page leave out deleted records except as
`withdrawn`, so every other status they show is one an operator can retry.
Statuses of a removed extension or a deleted connection are kept, so a
re-created connection keeps its external IDs, but are neither shown nor
selected by a status retry or resync.
The `mappings.list.v1` host call still lists every mapping.

`POST /extensions/{extension_id}/export-status/retry` with
`{connection?, record_ids?, status?, run?}` sets the selected mappings (up to
1,000, by IDs or by status; a status matching more is refused, not cut) to
`pending`, records the retry request (only for an installed extension granted
`exports.mappings`, any other is not found, and only while it is enabled) (records selected by ID alone that were
never exported get a pending mapping when the extension exports their
blueprint to that connection by a job, or handles `export.retry_requested.v1`
itself; deleted records and withdrawn mappings are never selected, and a
retry by status `withdrawn` is refused: publishing the record again exports
it), emits
`export.retry_requested.v1` for each record to that extension only, and is
audited. With `run: true` it also starts a [resync](#connector-jobs-for-exports)
of just those records on each of the extension's export jobs that target the
connection, so a record is retried without rerunning a whole job. An optional
`idempotency_key` (1-40 ASCII bytes) makes the request idempotent: sent again
as it was (even concurrently), it finds the records it retried without
retrying them again (keys are remembered for a week), and resyncs them under the same run keys, so a
job that already started returns its run and one that could not start then
starts now. The status
page and the retry name records across the workspace, so besides
`extensions.read` or `extensions.manage` they need a workspace-wide
`records.read` grant.

### Connector page v2 and withdrawals

`attricat.page-v2({cursor, limit, expand?})` (1–16 rows) reads the run's
host-selected blueprint, context and channel. Each row has `record_id`,
`content_revision`, `blueprint_version`, `updated_at`, and:

- `values`: scalar values resolved through the context's fallback chain, so
  values inherited from parent contexts are included (as of the page snapshot);
- `relationships`: relationship targets by attribute code;
- `files`: file references (`file_id`, `filename`, `mime_type`, `byte_size`,
  `sha256`) by attribute code, usable with `open-record-file` and
  `files.link.v1`;
- `related`: for up to four relationship codes named in `expand`, the targets'
  resolved values, relationships, files, revision and whether each is
  published in the channel, for variants and parent/child listings.

With `expand`, a row's `content_revision` is the newest revision of the record
and the records it embeds, so editing a variant makes its parent's row newer
than the revision last committed for it.

`attricat.withdrawn(cursor, limit)` (1–100) lists records of the job's
blueprint that were unpublished from the run's channel (and are still
unpublished), in event order. A run confined to selected records gets each
selected record's latest withdrawal instead, paged by record with `more`; its
cursor keeps the channel's position, so it never hides other records'
withdrawals from later runs, and another run starts its selection again.
Deleting a record is reported with reason `deleted` to every channel it was
ever published to, also when an edit had already withdrawn its approval; a
record never published in the channel is never reported. Without a channel every
unpublication and deletion is listed. Items come as `{record_id, reason,
cause, record_revision, occurred_at}`, with a `next_cursor` bound to the blueprint and
channel and `more`. An empty cursor starts at the oldest change. Persist the
cursor (for example in extension storage, per job and channel) to continue
where the last run stopped. The feed ends at the committed end of the event
log, and waits up to ten seconds for event writes in progress. Behind a
longer write a page has no records but `more: true` and the same cursor, so
the component calls again rather than take it for the end. `history_purged` is
true when [retention](configuration.md) deleted events after the cursor's
position. The sweep keeps the latest expired withdrawal per record and
channel, including its cause and original revision. The feed merges those
with live events in sequence order. Process them like any other page; this is
not a complete event history. Events already purged before recovery was
installed cannot be reconstructed. If that gap matters, reconcile the
destination before saving the last page's cursor: a later run is not told
again. A first run, from an empty cursor, reports the purge too. Change-triggered
jobs skip a tick instead when a write holds that boundary for more than two
seconds.

`reason` is `unpublished` or `deleted`. `cause` is the
[`record.unpublished.v1` reason](eventing.md) behind it: `manual`,
`record_changed`, `checks_failed`, `context_changed` or `record_deleted`, or
`null` when the event recorded none. By default every edit of a published
record withdraws its approval, so an exporter that removes every reported item
takes a live listing down for a corrected typo. Exporters should remove items
for `manual`, `checks_failed`, `record_deleted` and any cause they do not know,
and for `record_changed` and `context_changed` leave the last approved version
live and the mapping as it is: publishing the record again pushes the new
version. Someone can still unpublish such a record or delete it, and either is
reported with its own cause.

`api.call("connector.scope.v1", "{}")` returns the run's job, blueprint,
revision, context, channel, connection and mode, or `null` outside connector
runs. Scoped connector runs may now use `attricat-data.batch` for
annotation-only batches on records of the job's blueprint (and of its
selection, when the run has one), to record external
IDs or sync state where checks and the Explorer can see them; value writes stay
unavailable to export runs.

### Brokered requests: network.request.v2

`network.request.v2` takes the v1 fields plus:

- query strings, when the matching rule declares `allow_query: true` (for
  example `?marketplaceIds=` or presigned URLs). Query values never appear in
  logs, traces, metrics, errors or the persisted delivery history;
- `body_base64` for binary bodies (instead of `body`);
- `secret_body: {format: "form" | "json", fields: [{field, secret}]}`, which
  substitutes the extension's secrets into a form or JSON body (a JSON `field` is a
  top-level key or a JSON pointer), so the component never sees, for example,
  an LWA client secret;
- `connection`, which injects the [connection's](#credential-connections) access
  token as the kind's token header (`Authorization: Bearer` by default), only
  into requests matched by one of the kind's `api_host_permissions`.

The rule's `response_headers` list extra response headers to return beyond
`content-type`, `etag` and `retry-after` (for example `location`,
`x-amzn-ratelimit-limit` or request IDs); `set-cookie` and authentication
headers can never be listed. The result is `{outcome: "response", status,
headers, body_base64}`, `{outcome: "rate_limited", retry_after_ms}` when the
rule's budget is spent, `{outcome: "unreachable"}` when the connection or
TLS handshake failed (nothing was sent, so it may be sent again),
`{outcome: "uncertain"}` after any other transport failure,
a timeout or a response larger than the rule's `max_response_bytes` or too large
to return in base64 within the 1 MiB answer (the request may have been applied), or `{outcome: "connection_unavailable", message}` when a token could
not be refreshed for a temporary reason. Redirects are never followed; v2
returns a 3xx response as it is, so a component may request its `Location`
through a granted rule (Allegro answers finished offer commands with
`303 See Other`). A 401 response discards the connection's cached token.

### Per-rule request budgets

A host-permission rule may declare `rate_limit: {requests, per_seconds,
burst?}`: a token bucket refilling `requests` tokens every `per_seconds`,
holding up to `burst` (default `requests`). Every request matched by the rule,
including transfers, takes a token; v1 calls fail with `network request rate
limit exceeded` and v2 calls return `rate_limited` with the wait. Operators may
lower a budget, never raise it, with `PUT
/extensions/{extension_id}/host-permission-budgets/{host_permission_id}`
`{requests, per_seconds}` (and reset it with `DELETE`); `GET
/extensions/{extension_id}/host-permission-budgets` lists declared and lowered
budgets. Buckets are per workspace, extension and rule, and shared across
replicas with `CACHE_BACKEND=redis`. Each process caches a lowered budget for
10 seconds; the replica that serves the change applies it at once. Rules without a budget keep the shared
60 requests per minute per release; v2 calls throttled by it report the
whole minute as the wait.

### Transfers, record files and public links

`transfer.fetch-input-v2` and `transfer.deliver-output-v2` take the v1 fields
plus `headers` (caller-controlled signed headers, for example the exact
`Content-Type` a presigned URL was signed for) and `connection`, and accept
query strings on rules with `allow_query` (S3 and GCS presigned URLs). A v2
delivery sends `Idempotency-Key` only when `idempotency_key` is given; PUT to
a presigned URL is idempotent by itself. `multipart: {fields: [{name, value}],
file_field, filename?}` posts a `multipart/form-data` form with the artifact
as its file part, for Shopify's form-style staged uploads. A POST still needs
`idempotent_delivery: true` on its rule. A v2 delivery may upload a completed
input artifact of the run as well as an output. Like `network.request.v2`, the
v2 transfers answer a spent request budget with
`{outcome: "rate_limited", retry_after_ms}` and an unavailable token endpoint
with `{outcome: "connection_unavailable"}` instead of an error, and charge the
budget for a transfer that passes its checks: caller headers, multipart forms
and secret header names are checked first, and the budget is charged before
DNS is resolved, so failing lookups are throttled too. A v2 delivery whose
connection failed answers `{outcome: "unreachable"}` and forgets its key, so
it may be sent again. A 401 from the destination discards
the connection's cached token and is not recorded against the delivery key,
so the same key is sent again with a fresh token. A connection-authorized v2
fetch answers a 401 with `{outcome: "failed", status: 401}` after discarding
the token, so the component can retry.

`transfer.open-record-file({record_id, file_id, variant?})` copies a file a
live record references (up to 16 MiB) into a run-bound input artifact for a
direct binary upload. Records of a run that share a file reuse its
artifact. It needs `attricat.read`, `attricat.files.read` and
`artifacts.read`; connector runs are confined to the records they serve and
the live records those link to (which page-v2 expands), and interactive runs
to their selection.

`files.attach.v1` (`{record_id, attribute_code, context_id?, artifact_id,
filename}`) stores a completed artifact of the run (up to 16 MiB) as a
new workspace file and writes it to a file attribute through the same seam as
an upload: the type is detected from the bytes and checked against the
attribute's file policy, cardinality one replaces and many appends, and the
change is audited and emitted. `artifact_id` names a completed input artifact,
such as one `transfer.fetch-input` or `open-record-file` filled, or an output
the run produced: the ID `artifacts.finalize-output(name)` returns. Inputs and
outputs share one ID space, so the request carries no direction. An artifact
of another run, release, extension or workspace is refused like an unknown ID,
and one that is not complete (an output still being assembled, an aborted
one) is refused too. The file is a copy with its own storage object, so it
outlives the run's output, which expires after 30 days. A file already on the
attribute with the same SHA-256 and name is returned with `replayed: true`
instead. It is run-only
(an `api.call` the unified host routes to the run, so the WIT is unchanged),
needs `attricat.write` and `artifacts.read`, and writes a selection run's
members only, as the initiator with `records.write`; connector and blueprint
runs are refused, other runs write as the extension. The object key is
covered by a file upload intent before the bytes are written.

`files.link.v1` (`{file_id, record_id, expires_in_seconds}`, 60 s to 7 days)
issues a public, unguessable link to a record's file for destinations that
fetch media themselves, as Amazon and Allegro do, hours after a listing is
submitted. It needs `attricat.files.public_links`, `attricat.files.read` and
`attricat.read`, and the
deployment's `EXTENSION_PUBLIC_FILE_BASE_URL`. Inside an operation run it
links only records in the run's scope, as `open-record-file` does. Only the
token's SHA-256 is stored. `GET /api/public/extension-files/{token}` serves the file without a
session while the link is unexpired, the extension is enabled with all three
grants it was issued under, and the record the link was issued for still references the file.
Deleting the record or replacing the file stops the link at once; disabling,
quarantining or removing the extension, an upgrade that leaves it disabled or
without one of the grants, or revoking one of the
three grants, revokes its links for good.

### Exchanges and published inputs

`transfer.exchange-v1` (1.7) sends a completed artifact of the run and keeps
the answer, for HTTP services that respond to a POST with the result itself
(a render service answering with the PDF, for example). It takes the
`deliver-output-v2` fields, with `exchange_key` in place of `delivery_key`:
`{host_permission_id, url, method, artifact_id, exchange_key,
secret_headers?, headers?, idempotency_key?, multipart?, connection?}`. It
needs `network.request` and `artifacts.read`, a granted rule with nonzero
`max_transfer_bytes` (and `idempotent_delivery` for POST), and the same
HTTPS, DNS, TLS and redirect rules as every transfer. Every exchange sends
`Idempotency-Key`: `idempotency_key` when given, otherwise
`<run_id>:<exchange_key>`.

The exchange is recorded under its key **before** any network I/O, and the
host never sends it again on its own. The response body, whatever the
status, is streamed into a run-bound input artifact of up to the rule's
`max_transfer_bytes` (at most 1 GiB, within the run's and workspace's artifact
quotas), and the call returns `{outcome: "response", status, headers,
artifact_id, length, replayed}`: `headers` are the rule's safe response headers
(`content-type`, `etag`, `retry-after` and its `response_headers`) and
`artifact_id` is `null` for an empty body. Other outcomes:

- `{outcome: "uncertain"}` after a transport failure or timeout, including
  one after the response began, and for a redirect; the request may have
  applied.
- `{outcome: "uncertain", reason: "response_too_large", status}` when the
  body is larger than `max_transfer_bytes` (announced or as it streams); the
  request applied, but nothing of the body is kept.
- `{outcome: "unreachable"}` when the connection failed (nothing was sent,
  so the key is forgotten and the exchange may be sent again), and
  `{outcome: "failed", status: 401}` when a connection's token was refused,
  as for a v2 delivery.
- `{outcome: "rate_limited", retry_after_ms}` and
  `{outcome: "connection_unavailable", message}`, as for v2 transfers.

Calling again with the same key and the same request returns the recorded
result with `replayed: true` (the same artifact for a response) without
sending anything; the same key with another request is an error. Exchanges
appear in the run's delivery history with `kind: "exchange"`.

`artifacts.publish-input(artifact-id, name)` (1.7) makes a completed input the
host wrote for the run (a transfer's or exchange's response, an opened record
file) the run output `name`, without its bytes passing through the
component, and returns the output's artifact ID. It needs `artifacts.read`
and `artifacts.write`. The output shares the input's stored object, which
expires with the run, and counts against the per-output, per-run and
per-workspace artifact quotas like any output. Publishing the same input
under the same name again returns the same output; a name already used by
another output, or by `append-output`, is refused, and `append-output` to a
published name is refused too. An input attached when the run was created
(`open-input("source")`) is already a workspace file and cannot be
published. `files.attach.v1` already accepts a completed input of the run,
such as an exchange's response, up to its 16 MiB limit.

### Credential connections

A manifest declares connection kinds under `server.connections`:

```json
{
  "id": "amazon",
  "title": "Amazon seller account",
  "grant_types": ["refresh_token"],
  "host_permission": "amazon-lwa",
  "api_host_permissions": ["amazon-sp"],
  "token_header": {"name": "x-amz-access-token"},
  "client_authentication": "body",
  "parameters_schema": {"type": "object", "required": ["seller_id"]}
}
```

Operators create named connections of a kind (several per installation, such
as several Shopify shops or Amazon EU and US accounts) with
`POST /extensions/{extension_id}/connections` (`connection`, `kind`,
`display_name`, `grant_type`, `token_url`, `device_authorization_url?`,
`client_id`, `scope?`, `parameters?`, `client_secret?`, `refresh_token?`), or
in the extension's **Connections** section. Token and device endpoints must
match the kind's `host_permission`. The host stores client secrets, refresh
tokens, access tokens and device codes only as AES-256-GCM ciphertext bound to
their row and field, under the `extension_credential_key` secret; without it
connections cannot be created. The management API, logs, traces, audit
records and errors never contain them, and components only learn a
connection's non-secret description (`connections.get.v1`,
`connections.list.v1`, requiring `connections.use`).

The host runs the grants itself: `client_credentials` (Shopify), `refresh_token`
(Amazon LWA, Allegro), the device authorization grant (Allegro;
`POST .../connections/{connection}/device-authorization` starts it and shows
the user code, `.../device-authorization/poll` completes it) and the
authorization-code grant, by browser or by hand (see
[Browser authorization](#browser-authorization)). Token and device
endpoint requests count against the kind's host-permission budget. A device
authorization whose user code or verification link is unusable (too long, or
not http(s)) is refused. Starting device
authorization while a refresh or poll of the connection is under way is
refused with `409`. Starting device
authorization again on an active connection keeps it working on its current
tokens until the new code is approved; an expired or refused code then only
ends that authorization. `client_authentication`
selects `client_secret_post` (`body`) or HTTP Basic (`basic`). A token is
refreshed 60 seconds before it expires (half its lifetime before, for a token
issued for less than two minutes). One worker claims the refresh and re-checks
the token after claiming it; the others wait for its token without holding a
database connection, so a rotating refresh token (Allegro) is never used
twice. A rejected grant marks the connection `failed` for an
operator; temporary failures keep it usable. Changing the token URL, scope or
credentials discards the cached access token, and gives a `failed` connection
another try. A refresh under way keeps its claim through such a change, and
a refresh token it receives is kept unless the operator replaced the refresh
token meanwhile. Moving the token or device endpoint to another origin needs the
client secret entered again and drops the stored tokens, so the connection
waits for a new authorization unless a refresh token comes with the change. `POST .../test` obtains a token.
Deleting a connection deletes its credentials but keeps its mappings, so a
connection re-created under the same name keeps the destination's external IDs.

#### Browser authorization

An authorization-code connection may store the provider's
`authorization_url` (plain HTTPS; only the operator's browser visits it, so
it needs no host permission). With `EXTENSION_OAUTH_CALLBACK_URL` configured,
`POST .../connections/{connection}/authorization` (`extensions.manage`, from
a browser session only; a token-authenticated call is refused) creates a
256-bit `state` and an RFC 7636 code verifier, stores the state's SHA-256
(unique), the verifier as ciphertext bound to the row and the session
binding (`authorization_session_binding`: SHA-256 over a domain prefix and
the session digest, so the stored value is not a session lookup key), with a
ten-minute expiry, and returns the provider URL with `response_type=code`,
`client_id`, `redirect_uri`, `state`, the S256 `code_challenge` and `scope`.
Starting again replaces the pending request; an active connection keeps its
tokens meanwhile. Any credential, endpoint or scope change discards it.
The maintenance worker's retention sweep
(`purge_extension_authorization_requests_batch`) clears requests that expired
without completing.

`GET /api/public/extension-oauth/callback` is a public route
(`is_public_route`), so it authenticates the browser itself. It resolves the
state digest across workspaces in system scope
(`resolve_extension_authorization_state`), then reads the session cookie
(`session_cookie_digest`) and requires `validate_browser_session` to accept
it for that workspace and the session's user to still hold
`extensions.manage`; otherwise it changes nothing. The provider's top-level
redirect carries the cookie because it is `SameSite=Lax`, but only to the
cookie's host, so `EXTENSION_OAUTH_CALLBACK_URL` must be on the host
browsers sign in through; elsewhere every callback is `signed_out`. It then takes the
request at most once and only for the matching session binding
(`take_extension_authorization_request` matches both and clears it in the
same statement, so a replayed redirect finds nothing and a leaked `state`
used from another browser neither completes nor uses up the operator's
request), and exchanges the code
through the same claimed token request as a pasted code, with the verifier
and the configured redirect URI. Provider errors, an exchange failure or a
disabled extension are stored as the connection's `last_error` (provider
error codes only when short and plain); an active connection stays active.
The callback always answers `303` with `Cache-Control: no-store` and
`Referrer-Policy: no-referrer`, to
`EXTENSION_OAUTH_RETURN_URL` + `<extension-id>?connection=…&authorization=connected|failed`,
or `?authorization=expired` (state unknown, used, expired or another
session's) or `?authorization=signed_out` (no valid session for the
workspace, or no longer allowed to manage extensions). No detail goes in the
URL. Connection responses carry `redirect_uri` for authorization-code
connections so operators can register it.

Without the callback configured, operators still exchange a code by hand with
`POST .../authorization-code` `{code, redirect_uri, code_verifier?}`.

### Connector jobs for exports

An export job may name the `connection` it pushes to, the publication
channel it exports as `context`, and a change `trigger`. Without `context` a
job runs once per enabled channel; because export mappings hold one status
per record and connection, a job of an extension with `exports.mappings` is
refused when several channels are enabled and it names none.

```yaml
connector_jobs:
  - code: shopify
    direction: export
    extension_id: acme.shopify
    operation_id: export
    connection: shop-eu
    trigger:
      events: [record.published.v1, record.unpublished.v1]
      debounce_seconds: 30
    input: {}
```

A record is exported once it is published, and an edit withdraws its approval,
so a trigger needs `record.published.v1` to export edits when they are
approved, and `record.unpublished.v1` to withdraw unpublished and deleted
records. Add `record.updated.v1`, `attribute_value.changed.v1` and
`relationship.changed.v1` when the blueprint keeps publications after trusted
edits (`retain_on_edit_roles`) or the rows embed related records.

A trigger starts a run once the newest matching event of the blueprint's
records is `debounce_seconds` old, or once the oldest pending change is ten
debounces old, so steady edits cannot starve it. Jobs with pending changes are
checked longest-waiting first. A run that cannot be queued keeps the watermark
and the job waits five minutes before it tries again, so failing jobs cannot
hold up others. A trigger that was disabled or removed and is published again
starts at the end of the event log. The run is confined to the changed records
(up to 10,000; more changes run the whole job) and the trigger's watermark
moves past them, so a burst of edits causes one run. A matching event of a
record that a live record of the blueprint links to through a relationship
counts as a change of the linking record, because `page-v2` can embed it. A
`page-v2` row's `content_revision` is the newest of its own and its expanded
records', including linked records since deleted. Runs record their mode:
`incremental`, `triggered` or `resync`.

`POST /blueprint-connector-jobs/{job_id}/resync` `{idempotency_key, record_ids? |
status?}` is the backfill action: it re-exports every published record of the
job, or only the given records or the records with an export status on the
job's connection. In a resync run `begin` leases records settled before the
run started; exporters skip records whose stored content hash is unchanged
and push the rest. A record the run settles itself, for example by rejecting
it, stays settled, so a replayed batch moves on, and a resync leaves nothing
behind for later runs. The idempotency key covers the request's selection, so reusing a
key with other `record_ids` or another `status` starts another resync.

Event handlers can be debounced too: `debounce_ms` (and optional
`max_wait_ms`, default ten times the debounce) on an event handler delays a
record's events until the record has been quiet that long and skips events a
newer event of the same record supersedes, unless the event has waited its
longest while the record keeps changing. Once the newest event has itself been
quiet for the debounce, it supersedes every older event however long they
waited, so a backlog never pushes stale revisions. A superseded delivery ends the export leases its earlier attempts
took, so the newer event's delivery is not held off. A retry request concerns one connection: only a later retry
request of the same extension and connection supersedes it, and it
supersedes no other event.

### Preview, reconciliation and drift

`server.exports` declares an extension's destinations: `{id, title,
connection?, preview_command?, resync_operation?, reconcile_operation?}`.
`POST /extensions/{extension_id}/exports/{export_id}/preview`
`{record_id, connection?}` invokes the preview command with that payload and
returns its response, conventionally `{payload, issues}`: the destination
payload and what the destination would reject (for example missing
product-type attributes), without pushing. The command reads with the
extension's own access, so the preview needs `records.write` like any other
command plus `records.read` across the whole workspace, and `connection` must be a connection of the export's kind.

Amazon and Allegro have no idempotency keys. After an `uncertain` result,
commit the mapping as `uncertain`; before pushing that record again, look it up
on the destination by SKU or external ID (`GET /listings/.../{sku}`,
`GET /sale/offers?external.id=`), record what it found, and only then
create or update. `mappings.get.v1` by `external_id` supports the reverse
lookup. A drift check is an operation (`reconcile_operation`) that pages the
destination, compares it with `mappings.list.v1` and records differences:
items edited or deleted on the destination, listings unknown to Attricat, and
mappings pointing at missing items.

### Decisions

- **Channels and marketplaces.** A connector job still runs once per enabled
  publication channel, with values resolved in that channel's context. A
  destination account is a connection: one channel can feed several
  connections (one job each), and one connection can carry several
  marketplaces of an account (for example Amazon marketplace IDs as connection
  parameters, chosen per row by the exporter). Mappings are per connection.
- **Price, currency, units and stock.** Exporters push what the catalog holds.
  Price and stock that live in an ERP or vary per channel are synced on their
  own fast path, by a separate job (or a change-triggered job on the
  attributes that hold them), not merged into the content export. Currency is
  a connection parameter or catalog value, never an exporter default.
- **Mapping configuration at destination scale.** Attribute-to-product-type
  and value mappings live in extension storage (one key per destination
  category) and are edited in the `export_mapping` panel outlet, which the
  extension's management page mounts once per export destination with
  `{context_version: 1, export_id}` (requires `client.export_mapping`).
  Scoped configuration remains for small per-blueprint settings.
- **Webhook ingress** (inbound order and stock events) is part of host ABI
  1.2; see [Inbound webhooks](#inbound-webhooks-attricathost-12). OAuth
  callbacks are implemented; see
  [Browser authorization](#browser-authorization).

## Inbound webhooks (attricat:host 1.2)

Host ABI 1.2 lets an extension receive webhooks from external systems, such as
a marketplace's order notifications. The sender calls a public endpoint; the
extension's component checks the request and answers it while the sender
waits, and may keep a payload. A kept payload is stored, and later delivered
to the extension's own event handlers, where the real work happens.

### Declaring webhooks

```json
{
  "attricat": { "id": "acme.orders", "host_api": "^1.2" },
  "permissions": ["webhooks.receive", "secrets.read", "events.subscribe"],
  "server": {
    "webhooks": [
      { "id": "orders", "title": "Order notifications", "max_body_bytes": 131072 }
    ],
    "event_handlers": [
      { "id": "orders", "event_types": ["webhook.received.v1"], "handler": "handle-event" }
    ]
  }
}
```

`server.webhooks` lists at most 16 webhooks, each with a unique `id`, a
`title` and `max_body_bytes`: the largest request body the host accepts and
the largest payload the component may keep, 64 KiB by default and at most
512 KiB. Declaring a webhook requires the `webhooks.receive` capability (as a
required or optional permission) and a `server_wasm` artifact built for the
`webhook-extension` world. The host only answers an endpoint while the
installation is enabled with `webhooks.receive` granted.

### Endpoints

A webhook does nothing until an operator creates an endpoint for it: a named
public URL. The endpoint name (1-128 letters, digits, `.`, `_` or `-`, unique
within the extension) is passed to the component, so one webhook can serve
several sending accounts, each with a secret of its own. An installation has
at most 64 endpoints.

| Action | API (`/api`) | CLI | Permission |
|---|---|---|---|
| List | `GET /extensions/{extension_id}/webhook-endpoints` | `acli extension webhook list <extension_id>` | `extensions.read` |
| Create | `POST /extensions/{extension_id}/webhook-endpoints` `{webhook, endpoint}` | `acli extension webhook create <extension_id> --webhook <id> --endpoint <name>` | `extensions.manage` |
| Rotate | `POST /extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate` | `acli extension webhook rotate <extension_id> <endpoint>` | `extensions.manage` |
| Delete | `DELETE /extensions/{extension_id}/webhook-endpoints/{endpoint}` | `acli extension webhook delete <extension_id> <endpoint>` | `extensions.manage` |

The installed extension's page in the web app has a Webhooks section with the
same actions. Create and rotate return the endpoint with its `path`
(`/api/public/extension-webhooks/<token>`) and, when the deployment sets
[`EXTENSION_WEBHOOK_BASE_URL`](configuration.md), its full `url`. The token is
256 random bits; only its SHA-256 is stored, so the URL is shown once. Rotating
replaces it, and the previous URL stops working at once. Deleting an endpoint
stops its URL; payloads it already kept are still delivered. A taken endpoint
name is `409 code_taken` with resource `webhook_endpoint`. Endpoint changes are
audited like other extension management. Removing the extension deletes its
endpoints and kept payloads.

### Receiving a request

`GET` and `POST` to `/api/public/extension-webhooks/{token}` need no session.
Before the component runs, the host answers itself:

| Condition | Response |
|---|---|
| Unknown token | `404 not_found` |
| More than 600 requests in a minute to this endpoint (per API process, or across replicas with `CACHE_BACKEND=redis`) | `429 rate_limited` |
| Installation not enabled or quarantined, `webhooks.receive` not granted, or the installed release no longer declares the webhook | `503 service_unavailable` |
| Body larger than the webhook's `max_body_bytes` | `413 payload_too_large` |

Otherwise the host calls the component's `webhook-receiver.receive` with a
`webhook-request`: the manifest `webhook` ID, the operator's `endpoint` name,
the `method`, the raw `query` string without `?`, the `headers` with lower-case
names, and the raw `body` bytes. `cookie`, `authorization` and
`proxy-authorization` headers, and headers whose values are not UTF-8, are
withheld. The component returns a `webhook-outcome`: the `reply` the sender
receives (`status`, `headers`, `body`) and an optional `keep`
(`payload`, `dedupe-key`).

`receive` runs under tighter limits than other invocations: 5 seconds,
including the wait for an invocation slot, and a reduced fuel budget. It may
use only `configuration.get.v1`, `secrets.get.v1`, `storage.get.v1`,
`storage.list.v1`, scoped configuration reads, `api.log` and `clock`, each
still checked against the release's capabilities. Catalog reads and writes,
storage writes, `events.emit.v1`, network requests, run-bound interfaces and
`webhooks.receipt.get.v1` return an error. An error, trap, timeout, exhausted
fuel or invalid outcome is answered with `500 internal_error` and logged, and
never quarantines the installation, since anyone who knows the URL can send a
request.

The host checks the outcome before sending it:

- `status` is between 200 and 599.
- At most 16 headers, each a valid header name and value of at most 8 KiB. The
  host refuses `connection`, `content-length`, `transfer-encoding`,
  `set-cookie`, `cache-control`, `referrer-policy`, `x-content-type-options`,
  `strict-transport-security` and `content-security-policy`.
- The reply `body` is UTF-8 text of at most 64 KiB.
- A kept `payload` is UTF-8 text of at most the webhook's `max_body_bytes`;
  encode a binary body (for example as base64) if you need to keep it. A
  `dedupe-key` has 1 to 256 bytes.

The reply is sent as the component returned it, with `Cache-Control: no-store`
and `X-Content-Type-Options: nosniff`, and `Content-Type: text/plain;
charset=utf-8` unless the component set one. Some senders verify an endpoint
with a `GET` handshake that expects a challenge echoed back; answer it from
`receive` like any other request.

### Security model

The host authenticates nothing beyond the URL token. The component decides
whether a request is genuine, usually by checking the sender's signature over
the raw body with a secret it reads through `secrets.get.v1`. Answer an
unsigned or wrongly signed request with a 4xx and keep nothing. Replay
protection is the component's too: reject a request whose signed timestamp is
too old, where the sender signs one, and give each kept payload the sender's
delivery ID as `dedupe-key`.

Do the real work later, in an event handler. `receive` cannot touch the
catalog or the network, and a sender gives up after a few seconds anyway.

### Kept payloads and delivery

When the outcome keeps a payload, the host stores it as a receipt and enqueues
`webhook.received.v1` in one transaction, before it sends the reply. If that
transaction fails, the sender gets a 5xx and can retry, so an acknowledged
payload is never lost. The event's payload is
`{extension_id, webhook, endpoint, receipt_id, dedupe_key, received_at}`; it
has aggregate kind `webhook_receipt`, source kind `system` and source name
`webhook`, and only the extension it names receives it, like
`export.retry_requested.v1`.

An endpoint keeps only the first payload of each `dedupe-key`. A repeat is not
stored and not delivered again, but the sender still gets the component's
reply, so a sender that retries an acknowledged delivery sees it acknowledged
again. Without a dedupe key every kept payload is stored.

The extension handles the event with an ordinary `server.event_handlers`
entry that subscribes to `webhook.received.v1`. Delivery is at-least-once with
retries, the 1.1 [typed outcomes](#handler-and-batch-outcomes) and dead
letters, as for any other event. The handler reads the payload with
`webhooks.receipt.get.v1` `{receipt_id}` (requires `webhooks.receive`), which
returns `{id, webhook, endpoint, dedupe_key, payload, received_at}`, or `null`
once retention has removed it. Make the handler idempotent: a redelivered
event, or a sender that resends a delivery under a new ID, must not create an
order twice. Upsert by the sender's own ID (`attricat.command.v1` `upsert`) or
remember processed IDs in extension storage.

Receipts are kept for 7 days and then removed by the
`extension_webhook_receipts` retention sweep (see
[Data retention](configuration.md)).

### Troubleshooting

- The endpoint list shows each endpoint's `last_request_at` and
  `last_reply_status`, whether the host or the component answered, except
  for requests refused by the rate limit.
- `attricat_extension_webhook_requests_total{outcome}` counts requests by
  `unknown_endpoint`, `unavailable`, `too_large`, `rate_limited`, `failed`
  (the component failed), `answered` (nothing kept), `kept` and `duplicate`.
- A `failed` request is logged with the extension, webhook, endpoint and
  error.
- A handler that keeps failing on `webhook.received.v1` dead-letters like any
  other delivery; `acli event dead-letters` lists it for replay.

`crates/webhook-test-component` is a complete example: it checks a signature,
answers a `GET` challenge, keeps payloads by delivery ID and stores them from
its event handler. `apps/api/tests/extension_webhooks.rs` exercises it end to
end.

## Client extension runtime (v1)

Enabled `client_frame` and `client_native` artifacts can expose a strict `ui`
contribution (see [Native UI](#native-ui) for what changes when the artifact
is native):

```json
{
  "id": "inventory",
  "version": 1,
  "kind": "tab",
  "artifact": "client",
  "outlet": "record_tab",
  "view": "detail",
  "title": "Stock",
  "icon": "tag",
  "when": {"blueprints": ["product"]}
}
```

A contribution is either `route` (which requires a non-empty `title`),
`navigation` (which requires a non-empty `title` and targets one of that
extension's `route` contribution IDs), `embedded`, host-rendered `action`,
`dialog`, record `tab`, or explicit read-only `panel`. `action` is required for the action
outlets (`record_action`, `record_header_action`, `explorer_row_action`,
`explorer_action`, `explorer_bulk_action`) and is described in
[Actions](#actions-and-interactive-operations); `panel` is required for
`blueprint_detail_panel` (and requires `client.blueprint_detail_panel`).
`embedded` contributions use `navigation`
or `blueprint_attribute_configuration`; `tab` is required for `record_tab`
(and requires `client.record_tab`); the
additional mediated placement capabilities reserve their matching fixed outlets
for their explicit host-owned action or panel layouts. Routes are always
namespaced at `/extensions/:extensionId/:contributionId`; manifests cannot
provide a path, selector, or host component. Each extension can use a frame
outlet once, but may add several actions and dialogs, up to two record
tabs, and any number of native contributions, and all
contribution/artifact IDs remain stable across releases. Multiple enabled
extensions may contribute to a surface. The host orders them deterministically
by `extension_id`, then contribution `id`. Record and Explorer contributions
follow the order their blueprint view lists them in
([placement](#where-record-and-explorer-contributions-appear)); for the
shared outlets a workspace administrator may set an outlet layout through
`PUT /workspace/extension-layout`. Layouts use
`{"version":1,"outlets":{"blueprint_panel":{"order":["acme.inventory:stock"],"hidden":[]},"navigation":{"order":["acme.app:entry"],"hidden":[],"promoted":["acme.app:entry"]}}}`
and refuse the outlets blueprint views place.
Keys are stable `<extension-id>:<contribution-id>` values; unavailable keys are
retained for restoration. Navigation contributions are kept in a host-owned
extension group unless an administrator lists their key in `promoted`; built-in
navigation is never addressable by the layout. The runtime descriptor contains
the host-computed `display_order` and navigation grouping, so clients never
implement precedence themselves. Record action bars render one host-selected
primary action and up to three secondary actions; remaining extension actions
are placed in a host-owned overflow popover. Each mounted panel surface has an
explicit host policy and shows at most three contributions before the host-owned
content overflow popover; extension frames never determine capacity.

### Route contributions as extension applications

A `route` contribution is a dedicated host page and may mount an application-
sized extension UI. Once mounted in its iframe, the artifact may render multiple
screens and manage transitions between them with its own client-side router
(for example, an in-memory router). This supports workflows such as a
multi-step import wizard, a domain-specific workbench with a list and detail
screens, or an extension settings/dashboard experience.

This is an internal routing tree, not a host routing tree: the browser's
host-owned URL remains
`/extensions/:extensionId/:contributionId`, and an extension cannot claim
subpaths, add host route definitions, replace Attricat page chrome, or access
Attricat's router. A route contribution must provide its own UI, localized text,
and accessible labels inside the frame; Attricat owns the surrounding page,
loading/error treatment, and navigation outside it.

Today, such an application can use the granted mediated client APIs described
below: read the limited Attricat resources through `attricat.request`, invoke its
declared server commands through `attricat.command`, persist its own
extension-owned state through `attricat.storage`, show host notifications, and
navigate the user to an Attricat record. It still has no generic browser fetch,
host DOM access, browser credentials, arbitrary URL navigation, or
inter-extension RPC. Required capabilities and the corresponding server command
or artifact declarations remain necessary for each operation.

### Fixed contribution outlets

The remaining contribution outlets are small, host-owned insertion points rather
than independently routed pages. An enabled contribution gets its own sandboxed
frame at the documented placement; it cannot select a DOM node, change the
surrounding layout, or assume a particular ordering relative to other enabled
extensions. Use them for focused controls, summaries, configuration, and
contextual actions—not an application-wide navigation tree.

- **`navigation`** is a host-owned side-navigation link to one of the same
  extension's declared `route` contributions. It has no artifact or outlet:

  ```json
  {
    "id": "formula-workbench-nav",
    "version": 1,
    "kind": "navigation",
    "route": "formula-workbench",
    "title": "Formula workbench"
  }
  ```

  Attricat validates that `route` identifies a route contribution in the same
  installed release, then generates `/extensions/:extensionId/:contributionId`.
  Extensions cannot provide a path, host route, icon, or ordering. Workspace
  layout still controls hiding, ordering, and promotion of this entry.
- **`navigation`** (`embedded`) remains available for a sandboxed compact
  iframe contribution, such as a button or status indicator in Attricat's side
  navigation.
- **`record_tab`** (`tab`, requiring `client.record_tab`) adds a tab to the
  record page after its built-in tabs; the tab's panel is the extension's
  frame. Use it for a record-specific view: stock, pricing, diagnostics, or a
  focused workflow. The host renders the `title` (1-24 characters, as is every
  translation) and optional host `icon`; `when` may only list `blueprints`,
  matched against the record's blueprint code. An extension may declare up to
  two tabs. A tab declares `"view": "detail"` and appears, in list order, on
  blueprints whose `views.detail.extensions` lists it, as a subtab of the
  record page's one host-owned extensions tab. The blueprint's
  `views.detail.record_tabs` may open the page on a tab (`default`), putting
  the extensions tab first, and hide the Data tab (`data: hidden`), so the
  tab becomes the record's main view and editor; see
  [Views](views.md). A frame mounts when its tab is
  first opened and stays mounted, like the built-in tabs, while the record is
  open. Its strict v1 context is `{ "context_version": 1, "record_id",
  "context_id"?, "blueprint_id", "blueprint_version" }`. The open tab is kept in
  the record address as `?tab=<extension-id>:<contribution-id>`; an unavailable
  tab shows the record's default tab instead.
- **`blueprint_attribute_configuration`** (`embedded`, requiring
  `client.blueprint_configuration`) is rendered for an attribute in the
  blueprint editor. Use it to configure extension-owned behavior for that
  blueprint/attribute; scoped configuration is separately declared and requires
  `configuration.write`.
- **`record_action`** (`action`, requiring `client.record_action`) is a row
  of host-rendered buttons below a record's fields; the first four show and the
  rest wait behind a **More extension actions** menu. Each acts on that record
  in the selected context. See [Actions](#actions-and-interactive-operations)
  for every action outlet.
- **`explorer_row_action`** (`action`, requiring
  `client.explorer_row_action`) adds items to an Explorer row's actions menu,
  acting on that one record.
- **`record_header_action`** (`action`, requiring
  `client.record_header_action`) adds items to the record page's **Actions**
  menu, acting on that record.
- **`explorer_table_cell`** (`cell`, requiring `client.explorer_table_cell`)
  is declarative: a table column names the cell, and the host draws the value
  with the cell's `display` and the column's `props`. A column has only the ID
  to go on, so `validate_cell_namespace` requires `<extension-id>.<name>`, with
  no dots in the name and outside the built-in `attricat.` prefix. No frame mounts, so a
  viewport of cells costs nothing extra. The blueprint compiler checks the
  column's value type and props against the enabled release's declaration;
  an unavailable cell shows the value as usual.
- **`blueprint_detail_panel`** (`panel`, requiring
  `client.blueprint_detail_panel`) is a read-only region on a blueprint detail
  page. Its strict context is `blueprint_id`, `blueprint_version`, and
  `context_version: 1`, making it suitable for blueprint-level status,
  validation results, or documentation.

- **`blueprint_panel`** (`panel`, requiring `client.blueprint_panel`) is a
  read-only panel in the blueprint page summary, outside the revision metadata
  tab. Its strict v1 context contains `context_version: 1`, `blueprint_id`,
  and `blueprint_version`. Unlike `blueprint_detail_panel`, it stays visible
  when switching between detail tabs.

- **`audit_event_panel`** (`panel`, requiring `client.audit_event_panel`)
  appears only inside an opened audit-event detail drawer. Its strict v1
  context is `{ "context_version": 1, "event_id" }`; audit metadata, actor
  details, and target values are never passed to the frame. The panel is
  read-only and cannot invoke extension commands.

- **`explorer_action`** (`action`, requiring `client.explorer_action`) adds
  items to the Explorer page's **Actions** menu when it shows one blueprint,
  including one without records. Its context names the revision and no records;
  it does not expose search filters, selections, or record rows.

- **`explorer_bulk_action`** (`action`, requiring
  `client.explorer_bulk_action`) adds items to the selection's **Actions** menu
  only while 1–50 loaded records are selected and all belong to the displayed
  blueprint revision. Its context names the selected `record_ids` in display
  order and contains no row values or search filters. Selection is a UI hint,
  not an authorization grant: commands and runs still check server-side
  permissions.

- **`action_dialog`** (`dialog`, requiring `client.action_dialog`) is a
  host-managed dialog opened only by the same extension's actions that name it
  in `invoke.dialog`; an extension may declare several. It requires a `title`,
  which the host renders. Its context is the opening action's
  [action context](#action-context), captured when it opens; later Explorer
  selection changes do not alter it. The dialog
  outlives the menu, row, or selection toolbar that opened it and closes on
  `attricat.dialog.close()`, its close controls, Escape pressed on the host, or
navigation. Key presses inside the sandboxed frame never reach the host, so a
dialog frame should call `attricat.dialog.close()` on Escape. Closing it
  before starting a run creates nothing; closing it afterwards does not cancel
  the run. A dialog may declare `accepts`, as an operation action does, to ask
  for a file with `attricat.files.pick()`.

- **`export_mapping`** (`panel`, requiring `client.export_mapping`) appears in
  the export status section of the extension's own management page, once per
  export destination the release declares, with the strict context
  `{ "context_version": 1, "export_id" }`. Use it to edit large destination
  mappings (attribute to product-type attribute, value to destination value)
  kept in extension storage. Only the extension's own contribution mounts there.
  It is the one `panel` allowed `attricat.command`: the broker
  (`extensionBroker.ts`) and `POST /extensions/{id}/{contribution}/command`
  refuse commands from every other panel. A command from this outlet
  additionally requires the caller to hold `extensions.manage`, on top of the
  route's `records.write`, because the panel only appears on the management
  page. The reference extension's `field-map` contribution and command
  exercise this in its `e2e/marketplace/verify.mjs`.

- **`data_health_card`** (`panel`, requiring `client.data_health_card`)
  appears as a host-owned card below the Data Health summary cards, only when
  the summary loads. Its strict v1 context is `{ "context_version": 1 }`:
  private health metrics and filter values are not passed to the frame. At most
  three cards are visible before overflow. The panel is read-only.

- **`blueprint_publish_check`** (`panel`, requiring
  `client.blueprint_publish_check`) appears in the blueprint revision's publish
  confirmation dialog. Its strict v1 context contains `context_version: 1`,
  `blueprint_id`, and `blueprint_version`; the frame receives no draft contents.
  This panel is **informational only**: it cannot block or approve publication,
  call commands, or replace the host's server-side validation. Authoritative
  publish-time checks require a separate server contract.

- Fields and files on a record page carry no frames. Extensions describe
  them with [field notes](#field-notes) instead.

- **`attribute_editor`** (`editor`, requiring `client.attribute_editor`) is
  native only: an input control that a blueprint field in `views.detail` names
  under `editor`. See [Attribute editors](#attribute-editors).

- **`record_form`** (`form_assist`, requiring `client.form_assist`) runs no
  extension code in the browser: the record form calls the assist's server
  command when watched fields change. See [Form assists](#form-assists).

Every manifest-declared outlet has a host-owned client mount path;
`explorer_table_cell` is drawn by the Explorer table itself,
`attribute_editor` by the record's inline fields and `record_form` by the
record form, rather than `ExtensionOutlet`. Form assists are not in
`GET /extensions/runtime`; the form lists them itself. The browser schema tests compare the declared Rust outlets
with the client enum and check each outlet's mount path. A placement is still
shown only when its page, scope, contribution kind, and required grants match.

All mounted frames use the same mediated broker API and capability checks
as route contributions. The host re-authorizes every broker call and unmounts
contributions when their runtime access is removed.

Attricat loads runtime descriptors and JavaScript only for installations whose
effective runtime state is enabled. The deployment gate (`EXTENSIONS_MODE`),
targeted `EXTENSION_DENYLIST`, workspace emergency gate, the operator's
[extension allowlist](#extension-allowlist), installation state,
and grants are all checked before descriptors, artifacts, broker requests,
server commands, host calls, storage, and event delivery. `PUT
/workspace/extensions-mode` with `{"enabled": false}` lets an
`extensions.manage` operator contain one workspace without changing any
installation or grant; the change is audited and setting it back to `true`
restores only still-enabled, authorized installations. Mounted frames poll the
runtime descriptor and unmount within 15 seconds; broker calls are rejected
immediately after containment. Release IDs and
object-store keys are never client addresses. The host
runs every contribution in a distinct `<iframe sandbox="allow-scripts">` with
an opaque origin and a CSP that denies requests from its code. A frame can still
navigate itself, so treat it as containing a contribution rather than as stopping
it from sending data out. The host imports the
artifact and calls its required `mount(root, attricat)` export *inside that
frame*, not in Attricat's document. The artifact has no access to host DOM,
cookies, storage, React state, or other extension frames. `mount` may return a
cleanup function, which the frame calls during shutdown. The host revokes the
frame port and removes the frame on unmount or load error.

### Client API

This section describes Frame UI; native UI reaches the same broker methods
through the SDK's `useAttricat()` (see [Native UI](#native-ui)), plus
`editor.propose` for attribute editors.

A `client_frame` artifact must export `mount(root, attricat)`. It runs only after the
artifact has been imported in its opaque frame; it may return a synchronous or
asynchronous cleanup function. For example:

```js
export const mount = (root, attricat) => {
  root.textContent = `Current record: ${attricat.context.record_id}`;
  return () => root.replaceChildren();
};
```

The frame provides a versioned `MessageChannel` API as `globalThis.attricat` and
passes that same object to `mount`. It may use only granted operations:

- `attricat.navigate({ record_id, tab? })` requires `client.navigation` and
  resolves only to Attricat's record route. `tab` names one of the calling
  extension's own `record_tab` contribution IDs; the host prefixes it with
  that extension's ID, so a frame cannot open another extension's tab.
- `attricat.notify({ message, severity? })` requires `client.notification`;
  messages are trimmed and limited to 512 characters and are displayed through
  a host-owned accessible notification surface.
- `attricat.records.pick({ title?, blueprint?, context? })` requires
  `client.records.pick` and works in frames (routes, panels, dialogs) and
  native UI alike. Attricat opens its own record picker and answers with the
  record the person chose, so a contribution can let someone choose a record
  without listing or searching the catalog itself. Everything the picker shows
  is read in the person's session: only blueprints whose records they may
  read, and only records they may read. The grant is low-risk: it reveals one
  record ID, and only one the person chose and may read.
  `title` (1–120 characters) replaces the dialog's "Choose a record".
  `blueprint` is a blueprint code that restricts the picker; without it the
  person picks a blueprint first. An unknown blueprint, or one the person may
  not read, rejects the call without opening the picker. `context: true` also
  asks for a context. Unknown keys are rejected. Only one picker is open at a
  time: a call while one is open rejects. The call resolves to
  `{ record_id, blueprint: { id, code, version, name }, label, context_id? }`,
  where `version` is the record's blueprint revision, `label` is the record's
  display label as Attricat shows it, and `context_id` is present only when
  `context` was `true`. It resolves to `null` when the person cancels, presses
  Escape or clicks outside the dialog; focus then returns to the caller. To
  read the chosen record, call
  `attricat.request('/api/records/' + record_id)` (needs `attricat.read`).
  Values resolved in a context are not available through `request` yet.
- `attricat.files.pick()` requires `client.files.upload` and is available only
  in an action dialog that declares `accepts` (host ABI 1.9). The host opens the
  browser's file chooser for those media types, uploads the file and resolves to
  `{ id, name, byte_size }`, or `null` when the person cancels. The dialog never
  sees the content; pass `id` to `operations.start` as `input_file_id` within an
  hour for a run to read it. If the upload fails the host tells the person why
  and the call rejects. Browsers open the chooser only after a click or key
  press, so call it from one.
- `attricat.errors.describe({ errors: [{ code, message, details? }] })` needs no
  capability (host ABI 1.9). It answers `{ texts }`: the text Attricat shows for
  each API error in the viewer's language, or its `message` when the code is not
  one of Attricat's. Use it for the rejections a run collected from
  `blueprint-records.write`. At most 1,000 errors per call.
- `attricat.blueprints.pick({ title? })` requires `client.blueprints.pick`
  (host ABI 1.6) and works in frames and native UI alike. Attricat opens its
  own blueprint picker, offering only published, unarchived blueprints whose
  records the person may read, and answers with
  `{ id, code, name, version }`, where `version` is the blueprint's current
  published revision and `name` is shown as Attricat shows it to the person.
  `title` (1–120 characters) replaces the dialog's "Choose a blueprint";
  unknown keys are rejected. It resolves to `null` when the person cancels.
  It shares the record picker's limit: one picker of either kind is open at a
  time. The grant is low-risk: it reveals one blueprint the person chose.
- `attricat.blueprints.get({ id })` requires `attricat.read` (host ABI 1.6).
  It answers with the blueprint's current published revision, narrowed to
  `{ id, code, name, version, attributes: [{ code, name, description,
  value_type, cardinality, context_editable }] }`. Names and descriptions
  are translated as Attricat shows them to the person; an attribute without a
  name gets its code with spaces. `cardinality` and `context_editable` are
  `null` when the attribute doesn't set them. The definition, views, record
  schema and rules are not included. The call is refused, without saying
  why, when the person may not read the blueprint's records, lacks
  `blueprints.read` on it, or it has no published revision. Archived
  blueprints still answer, since their records still work. The ID is one the
  extension was given, by a picker, in a record it read or kept from before;
  there is no way to list blueprints.
- `attricat.request(path)` requires `attricat.read` and is limited to `GET`
  reads of `/api/records`, `/api/records/:uuid`, or the exact revision
  route `/api/blueprints/:uuid/versions/:positive-version`. Responses are
  limited to 1 MiB measured as UTF-8 bytes. Revision reads are bound to the
  `blueprint_attribute_configuration` outlet's blueprint ID and revision.
- `attricat.command({ command_id, payload })` requires `client.commands` and
  invokes a declared, bounded server command. The host validates the caller,
  contribution, release, installation state, configuration, and grants.
- `attricat.refresh({ target: 'current_record' })` requires `client.refresh`
  and a record tab or action dialog with a current record. It invalidates the
  host's record-scoped views and awaits active refetches; it cannot select
  another record or mutate server data.
  Call it after a successful command that changes the current record.
- `attricat.dialog.close()` is available only inside an `action_dialog`
  frame. Dialogs are opened by the host when the user chooses an action.
- `attricat.operations.start({ operation_id, input, idempotency_key })` requires
  `client.operations.start` and is available only in an action dialog. The host
  supplies the records of the action that opened it; the frame cannot
  name records, a workspace, a release, or a user. `idempotency_key` is 1–64
  visible ASCII characters. It resolves to `{ run_id }`. Three more options came
  with host ABI 1.9: `input_file_id` is a file from `files.pick`; `search: true`
  runs a [search operation](#exporting-a-whole-search-attricathost-19) on the
  search the dialog was opened for, or on the selected records when it was
  opened from a selection, and the frame never sees that search; and
  `announce: false` leaves out the host's own notifications about the run, for a
  dialog that shows its progress and outcome itself. When a start is refused, the
  host tells the person why and the call rejects.
- `attricat.operations.list()`, `attricat.operations.get({ run_id })`, and
  `attricat.operations.download({ run_id, artifact_id })` require
  `client.operations.read`; `attricat.operations.cancel({ run_id })` requires
  `client.operations.cancel`. They see only the signed-in user's runs of the
  calling extension, even when that user is an operator: the host sends these
  requests with `scope=own`, which the server enforces, and checks the run's
  `initiated_by_me` flag. Downloads are started by the host; the frame never
  receives a URL.
- `attricat.storage.get/set/delete/list(...)` requires `storage.extension` and
  provides the extension's storage (keyed by workspace and extension, so it
  survives upgrades; only the installed release may access it). Storage requests and values are
  bounded; `set` and `delete` support an optional optimistic
  `expected_revision`.
- `attricat.context` contains only the documented outlet identifiers (the
  record preview outlet supplies `record_id` and optional `context_id`).
  `attricat.configuration` is supplied only when `configuration.read` is
  granted. `client.events` dispatches an `attricat:context-changed.v1` event on
  the `root` passed to `mount` at startup and after every host context update.
  The event detail and `attricat.context` are replaced together through the
  versioned private `MessageChannel`; no browser event, route state, or host
  object is exposed. A frame remains mounted across context updates, so
  extensions must discard work scoped to the prior context.
- `attricat.theme` is always supplied, without any capability, and contains `{ color_mode: 'light' | 'dark' }`, the mode Attricat is currently
  rendering (the user's explicit choice, otherwise the system preference). The
  frame document's `color-scheme` is set to match before `mount` runs, so
  native controls and system colors such as `Canvas` and `CanvasText` follow
  it. An `attricat:theme-changed.v1` event with the same detail is dispatched on
  `root` after `mount` and whenever the user switches modes; the frame stays
  mounted, so extensions should restyle rather than reload. For example:

  ```js
  export const mount = (root, attricat) => {
    const apply = () => (root.dataset.mode = attricat.theme?.color_mode ?? 'light');
    root.addEventListener('attricat:theme-changed.v1', apply);
    apply();
  };
  ```

- `attricat.locale` is always supplied, without any capability, and contains
  `{ language, format_locale, time_zone }`: the interface language (`en`,
  `pl`), the BCP 47 locale whose conventions format numbers (`pl-PL`), and the
  IANA zone instants are shown in (`Europe/Warsaw`). Each is the value in
  effect: the viewer's account preference, otherwise what Attricat falls back
  to (the interface language for `format_locale`, the browser zone for
  `time_zone`). The frame document's `lang` is set to `language` before
  `mount` runs. An `attricat:locale-changed.v1` event with the same detail is
  dispatched on `root` after `mount` and whenever any member changes; the
  frame stays mounted. Format what people read with it and keep values sent to
  the host plain:

  ```js
  export const mount = (root, attricat) => {
    const render = () => {
      const { format_locale, time_zone } = attricat.locale;
      const number = new Intl.NumberFormat(format_locale);
      const date = new Intl.DateTimeFormat(attricat.locale.language, { timeZone: time_zone });
      root.textContent = `${number.format(1234.5)} · ${date.format(new Date())}`;
    };
    root.addEventListener('attricat:locale-changed.v1', render);
    render();
  };
  ```

- `attricat.deployment` (1.8) is always supplied, without any capability, and
  contains `{ web_url }`: the web app's origin from `ATTRICAT_WEB_URL`, or
  `null` while it is unset. It is never the browser's own address, which may be
  internal. Native UI receives the same object in its mount init.

### Mediated interaction contracts

The interaction and placement capabilities above are independent, narrow
permissions; none grants browser privileges. Every request is versioned,
schema-validated, byte-bounded, bound to the contribution's documented outlet
context, and re-authorized by the host at execution time. The host owns focus,
confirmation, notification, download, navigation, upload, error, and
accessibility UI.

`client.refresh` currently supports only `current_record` in record outlets;
other targets such as Explorer results require separate host implementations.
The color mode and the viewer's locale are available to every contribution as
`attricat.theme` and `attricat.locale`, without a capability.

A capability exists only with the frame member, broker method and check that
implement it. A manifest requesting anything else fails validation, so a grant
always gives what it names.

Placement capabilities authorize only their matching fixed outlet; they do not
imply `client.commands`. Disabling, quarantining, removing, upgrading, or
revoking a grant removes a contribution from runtime descriptors. Mounted
outlets refresh at least every 15 seconds, unmount removed frames, close their
ports, reject pending calls, and discard subscriptions; broker calls are
re-authorized immediately.

There is no generic `fetch`, URL navigation, credential/header access, DOM
bridge, event stream, or inter-extension RPC. Every mediated Attricat request
uses the signed-in browser session in the parent and the server still applies
normal authorization. Invalid messages, missing grants, failures, and startup
timeouts are denied; frame startup failures render as host-owned warnings
without exposing extension source or host internals. Runtime-descriptor
fetch failures render host-owned warning alerts while the affected outlet has no
runtime descriptor. Extension UI must provide its own localized
text and accessible labels; the host owns the surrounding landmarks, focus,
loading state, and failure announcements.

## Native UI

Native UI is the second way for an extension to draw in the browser. Its code
runs isolated in a Worker and composes elements of the **Attricat UI kit**;
the host validates the tree and draws it with its own components, so the
result looks and behaves like the rest of the app and no extension markup
reaches the host DOM. Extensions therefore have three tiers:

| Tier | Who draws | Where code runs | Typical uses |
|---|---|---|---|
| Declarative (`cell`, `action`, field notes) | Attricat | nowhere in the browser | table cells, menu actions, badges |
| Native UI (`client_native`) | Attricat, from UI kit elements | the extension's Worker | tabs, panels, dialogs, settings, attribute editors |
| Frame UI (`client_frame`) | the extension | a sandboxed frame | full pages and tools the UI kit cannot build |

### Rendering modes

A contribution is native when its `artifact` is the release's `client_native`
artifact; kind, outlet, title, translations, `when`, capabilities, context
version and layout rules do not change. `UiOutlet::rendering_modes` is the
named per-outlet allowlist: native mode is allowed for `record_tab`,
`blueprint_attribute_configuration`, `blueprint_detail_panel`,
`blueprint_panel`, `data_health_card`, `export_mapping`, `action_dialog`,
`attribute_editor` and `extension_configuration` (both native only); `route`,
embedded `navigation`, `blueprint_publish_check` and `audit_event_panel` stay
frame-only, and declarative kinds name no artifact. The one-frame-per-outlet rule applies
only to frames. A contribution's `id` is the key the Worker registers its
component under: the host ignores (and, in development, warns about)
registrations of undeclared IDs, and a declared contribution that never
registers shows the host failure state. Native rendering is a rendering mode,
not a permission: there is no new capability, and broker calls are checked
exactly as for frames.

The runtime descriptor carries `rendering` (`frame` or `native`), `ui_kit` (the
highest supported UI kit version in the artifact's range, which the host draws
with), an editor's declaration, and `artifact_revision` (see
[Development builds](#development-builds)).

### UI kit

`scripts/ui-kit/definition.ts` is the single source of truth. Per element it
defines the custom-element tag, props (JSON Schema fragments with types,
enums, bounds and required props), events with the payloads the host builds,
allowed children (none, plain text or elements) and slots, the few host
methods (`focus` on inputs) and the props that must hold an accessible name.
There is no free-form styling: spacing, size, tone and emphasis are enums the
adapters map to theme tokens, status tones are semantic, icons are
`HOST_ICONS`, text is plain strings localized by the extension, and links are
`https:` URLs or in-app paths. Large content is data (`Table` rows, `Select`
options, `TextField` suggestions), so the host can sort and page it.

`UPDATE_CONTRACTS=1 pnpm --dir apps/web vitest run uiKitContract` regenerates
`contracts/ui-kit-v1.schema.json` and the host validators
(`native/generated/uiKit.ts`); the same test fails while either is stale. The
SDK generates its UI kit reference (`docs/ui-kit.md`) from its copy of the
contract. Every element, prop and event records the version that introduced
it. A released version is frozen: its
snapshot in `contracts/ui-kit-released/` is written once and the test fails if
the current definition no longer projects to it, so later minors can only
add. `nativeAdapters` (`native/adapterMap.ts`) draws each element with thin
wrappers over Attricat components; a test fails for any element without an
adapter. The SDK vendors the contract and generates its Preact components
from it. The development-only **UI kit gallery**
(`/manage/extensions/ui-kit`) draws every element through the real receiver
and adapters in both color modes and the current language.

### Runtime and isolation

`NativeIsolation` is a host decision. Today one hidden
`<iframe sandbox="allow-scripts">` per session (`nativeSandboxDocument`, an
opaque-origin `srcdoc` like frame UI's documents, with
`default-src 'none'; script-src 'nonce-…' blob:; worker-src blob:; connect-src 'none'`)
starts one dedicated Worker per extension release from the artifact, so two
extensions never share a realm, and an extension could later get its own frame
without changing extensions or the host API. Workers are classic scripts:
browsers refuse module Workers from `blob:` URLs in an opaque origin. A Worker
created from a `blob:` URL inherits the frame's opaque origin and policy;
`pnpm --dir apps/web verify:native-sandbox` (with `WEB_URL` set to a running dev
server) checks in Chromium that such a Worker reports origin `null` and cannot
`fetch` remote hosts or the Attricat API, `import()` remote code, open a
WebSocket or use IndexedDB. No token or credential enters the frame or a
Worker.

Each Worker gets one `MessageChannel` port, and that port is the extension's
identity: `NativeExtensionHost` speaks `@quilted/threads` over it, exporting
`ready(ids)` and `request(mountId, method, payload)` and importing `mount`,
`update`, `unmount` and `ping`. A request is attributed to the host that owns
the port and to one of the mounts that host created; mount IDs are issued per
port, so a Worker can neither name another extension's mount nor act with its
grants. Frame UI is attributed the same way: each frame's handler is bound to
its own contribution, and request payloads cannot carry identity
(`extensionBroker.test.ts`).

Runtime descriptors, containment (`EXTENSIONS_MODE`, `EXTENSION_DENYLIST`, the
workspace gate and allowlist, installation state and grants) and the 15-second runtime
refresh apply to native contributions exactly as to frames:
`containNativeHosts` terminates the Worker of any release the unscoped runtime
no longer lists. The app shell (`NativeWarmup`) reads the runtime once at app
start and starts every enabled native release's Worker, so the sandbox frame
and each Worker load once per app start and survive in-app navigation; a
contribution mounted later waits only for its own data.

### Rendering and safety rails

Each mounted native contribution has its own `NativeReceiver`, which receives
the Worker's Remote DOM mutations. It keeps every node the extension sent, so
child indexes stay aligned, but validates each element, prop, listener, slot
and text against the negotiated UI kit version: unknown elements and props,
any attribute other than `slot`, undeclared events and over-long text are
kept out of the drawing, with a development warning naming the element and
extension. An element draws only once its required props and accessible names
are present. `NativeTree` draws the result inside the outlet's box; extensions
cannot open overlays — the host's own controls (a select's menu, a text
field's suggestions) and host dialog chrome naming the extension are the only
popups. Adapters build every event payload; inputs are host-owned and send
debounced changes (flushed on blur and Enter). The mount init carries
`locale` (the interface language), `format_locale` and `time_zone` with the
same meaning as a frame's `attricat.locale`, and `deployment` with that of
`attricat.deployment`. Context, locale and theme
changes reach the Worker as `update`, so only the resulting diff is drawn and
component state survives; unmount disposes the receiver and drops every
function reference the extension handed over.

Per extension, the host bounds the tree size, the mutation rate and the size
of each message (`nativeUiBudgets`), and a heartbeat watchdog pings the
Worker. Exceeding a budget, missing a heartbeat or failing to register within
the start timeout terminates that extension's Worker and fails its mounts with
a code from `nativeUiErrorCodes` (translated in both locales); other
extensions and the page are untouched. Each mount also has an error boundary
with the host failure treatment.

### Diagnostics

With the Inspector enabled (development builds with `ATTRICAT_DEVTOOLS=true`,
or any build after `localStorage.setItem('attricat.inspector-enabled', 'true')`
and a reload), the host records extension UI in this tab and shows it in the
Inspector's **Extensions** pane (`extensionDiagnosticsStore`):
- each native Worker and frame: UI kit version, development build, start
  time, failure code, heartbeat delay, and the native budgets in use;
- broker requests: method, duration and outcome, with the reason for a
  denial, which extension code never sees;
- what the receiver kept out of a drawing, and why.

Only names, durations and reasons are kept, in bounded histories; request
and answer contents never are. Without the Inspector nothing is recorded.

A record field that names an extension editor explains it in its details
popover: which editor and extension it is, and whether it draws the field or
why the field fell back to its default control (starting, failed with its
code, unavailable, or not declared for the field's type). A field that fell
back shows its details button as a warning.

### Attribute editors

An `editor` contribution at `attribute_editor` (requiring
`client.attribute_editor`, artifact always `client_native`) declares
`value_types` and `props` exactly like a [cell](#fixed-contribution-outlets):

```json
{
  "id": "formula",
  "version": 1,
  "kind": "editor",
  "artifact": "ui",
  "outlet": "attribute_editor",
  "title": "Formula",
  "editor": {
    "value_types": ["string"],
    "props": {"rows": {"type": "integer", "minimum": 1, "maximum": 8}}
  }
}
```

A field in `views.detail` names it with its extension (`editor: {extension_id:
acme.formulas, id: formula, version: 1, props: {rows: 3}}`), so two extensions may
use the same contribution ID; the compiler rejects `editor` in any other view, and saving or
publishing the blueprint checks the field's value type and the props against
an enabled release's declaration, as table columns are checked against cells.
The definition editor suggests editors whose value types fit the field.

The strict v1 context (`attributeEditorContextSchema`) holds the value, the
attribute's code, name, value type, constraints and options, read-only and
required state, current validation errors, the record (`record_id` is null while
a new record is entered) and value context and the field's props; locale and theme arrive with every update. The editor only
proposes values (`editor.propose`, accepted only from attribute-editor
mounts). The first UI kit input that sets `hideLabel` draws the field's label
on its outline, at the field's size, as every other field does; the host's own
label then names the field for assistive technology only. The host converts a proposal to the field's type, validates it
against the attribute and saves it through the inline-edit path — save on
blur or Enter, Escape restores — with the user's permissions, or in the record
form keeps it as a change until the form is submitted; label, help,
errors, focus and keyboard stay host-drawn. When the extension is disabled,
lacks the grant, fails or is not ready yet, the field keeps its default
control, so a blueprint never depends on an extension being healthy. Editors
are never used in Explorer table cells, which keep their `renderer` cells.

### Configuration editors

A release whose manifest declares `configuration` may draw its own editor for
it with one native `panel` at `extension_configuration` (version 1, at most one
per release, no capability):

```json
{
  "id": "settings",
  "version": 1,
  "kind": "panel",
  "artifact": "ui",
  "outlet": "extension_configuration",
  "title": "Settings"
}
```

The management page's **Configuration** tab then opens on this editor, with a
**Form / JSON** switch beside it; without one, or when it fails to start or
render, the tab shows the JSON editor alone, with a warning when the editor
failed. Both views edit one draft: the editor's strict v1 context
(`extensionConfigurationContextSchema`) is `{ "context_version": 1,
"configuration", "schema", "read_only", "errors" }`, holding the draft (the
last one that parsed, when JSON is being typed), the manifest's configuration
schema, whether the viewer lacks `extensions.manage`, and the translated reason
the last save was refused. The editor proposes a whole configuration
(`configuration.propose` with `{ "configuration" }`); the host replaces the
draft with it, and **Save configuration** validates and saves the draft
through `PUT /extensions/{id}/configuration` as before. A proposal from a viewer
who cannot manage the extension is ignored.

Unlike every other outlet, the editor is drawn for an installation in any
state: disabled, not yet granted, or with a configuration that no longer
validates, which is when it is most needed. It is therefore never part of
`GET /extensions/runtime` or the contribution artifact route.
`GET /extensions/{id}/configuration-editor` (a 404 when the release declares
none) and `GET /extensions/{id}/configuration-editor-artifact` serve its
descriptor and Worker bundle with `extensions.read`, unless the deployment's
extension policy blocks the extension or the workspace has extensions turned
off. It runs in a Worker of its own
that the page stops when it leaves, holds no capabilities and receives no
saved configuration: every broker method other than `configuration.propose`
is refused, so it can show and change only what the person could type as JSON.
In the SDK, `useConfigurationEditor()` returns the draft, schema, read-only
state and errors and a `propose` function.

### Development builds

With `ATTRICAT_DEVTOOLS=true`, `PUT /extensions/{id}/dev-artifact` (requiring
`extensions.manage`) stores a new Worker bundle for the installed release
(`extension_dev_artifacts`), and the runtime descriptor's `artifact_revision`
changes. Clients restart that extension's Worker on their next runtime read,
without a new upload or new grants; frame artifacts are unaffected.
`acli extension dev <id> --build "pnpm build" --watch src` rebuilds and
swaps on every change, and `acli extension new <dir> --id <id>` scaffolds a
native Preact extension whose manifest validates against the host.

## Development builds of server components

`PUT /extensions/{id}/dev-server-artifact` stores a component under its SHA-256 and
records the revision in `extension_dev_server_artifacts`. Like the native
`dev-artifact` route, it is a 404 unless `ATTRICAT_DEVTOOLS` is on. The runtime reads
the revision with the installation, and includes it in the component and
pre-instantiation cache keys, so the next invocation compiles the new build. The
route checks only the component preamble, so a build that doesn't link faults on its
next invocation.

## Testing

### Local extension integration testing

The sibling [`attricat-extension-example`](../../extensions/attricat-extension-example)
checkout is the host's end-to-end test extension. From an Attricat worktree,
it is two levels above the main checkout, and three above a worktree:

```sh
example_extension="$(cd ../../extensions/attricat-extension-example && pwd)" # ../../.. from a worktree
(cd "$example_extension" && just check && just pack)
```

With this worktree's local stack running, upload the resulting
`$example_extension/dist/*.tar.zst` archive through **Manage → Extensions →
Upload archive**. Grant every requested permission and enable the extension.
To replace it, raise its version and use **Upgrade from archive** or `acli
extension upgrade --file`; the new release must be granted and enabled again.
`acli extension dev` swaps built code while keeping grants. Exercise an extension UI contribution and a server event (for example,
update a formula dependency in the example's blueprint YAML) to verify both the
browser and WASM runtime paths. Use this workflow when changing extension
installation, permissions, artifact storage, runtime, or event dispatch; unit
tests alone do not prove host integration.

For a CLI-driven local verification, authenticate with the workspace **login
identifier**, not its slug, name, or UUID. Discover it first and retain the
browser-session file for every subsequent command; the bootstrap workspace is
normally `default.local`:

```sh
cargo run -p acli -- --session-file .acli-session auth discover default.local
cat .secrets/bootstrap_owner_password | \
  cargo run -p acli -- --session-file .acli-session auth login default.local \
    --email "$ATTRICAT_BOOTSTRAP_OWNER_EMAIL" --password-stdin
```

When verifying an inter-extension event, use two packaged server components:
the producer should emit a manifest-declared export while handling a real
Attricat event, and the enabled consumer should make an observable, idempotent
host-mediated change (for example an extension-storage write). Confirm the
producer event and completed consumer delivery through the API/CLI first; use
`just sql` only if the CLI has no read endpoint for the resulting host state.
This distinguishes session/workspace routing failures from event
materialization or runtime failures.

### Testing exports locally

The reference extension (`attricat-extension-example`, see
[Local extension integration testing](#local-extension-integration-testing))
exports published listings to Shopify, Amazon and Allegro. Its
`e2e/marketplace/mock-server.mjs` (`just mock-marketplace`) serves stand-ins
for those APIs (Amazon with LWA, SP-API and S3 feed documents) over HTTPS for
`*.mock.test`, with a copy of the test CA in `apps/api/tests/fixtures/mock-tls`,
plus an inspection API on `http://127.0.0.1:9080` (`/state`, `/requests`,
`/fail` to inject 429, 5xx or a response that never arrives,
`/allegro/approve`). It never contacts the real services. Point the broker at
it in development only (`ATTRICAT_DEVTOOLS=true`), with `EXAMPLE` the
extension checkout:

```sh
EXTENSION_DEV_EGRESS_RESOLVE=*.mock.test=127.0.0.1:9443
EXTENSION_DEV_EGRESS_CA_FILE=$EXAMPLE/e2e/marketplace/tls/ca.pem
EXTENSION_PUBLIC_FILE_BASE_URL=http://127.0.0.1:$API_PORT/api/public/extension-files/
EXTENSION_OAUTH_CALLBACK_URL=http://127.0.0.1:$API_PORT/api/public/extension-oauth/callback
EXTENSION_OAUTH_RETURN_URL=http://127.0.0.1:$WEB_PORT/manage/extensions/
```

Restart the API, side-load the extension with every capability and host
permission granted, start the mock and run the scenario from the extension
checkout with `just e2e-marketplace` (its README has the exact commands). It
creates Shopify (client credentials), Amazon (refresh token) and Allegro
(device code, and an authorization code authorized through the OAuth callback)
connections, publishes listings with variants and an image, and checks
variants, staged image uploads, single-item and feed listings polled to
completion, Allegro offer commands polled through deferral, rejections,
throttling, a 5xx, an uncertain push reconciled by SKU, a single-record retry,
withdrawal after unpublishing, and that no credential reaches the API log or
the mock's query strings.

The Rust suites `extension_export_platform`, `extension_brokered_egress` and
`extension_export_scale` (in `apps/api/tests`) cover the same contracts against
a local TLS mock without the dev stack.

### Reference extension and connector compatibility suites

When the sibling `../../extensions/attricat-connector-csv` checkout is available, the
packaged CSV connector can be exercised against this host from the repository
root:

```sh
(cd ../../extensions/attricat-connector-csv && just pack)
ATTRICAT_CONNECTOR_CSV_ARCHIVE="$(pwd)/../../extensions/attricat-connector-csv/dist/attricat-connector-csv-2.0.0.tar.zst" \
  cargo test -p api --test integration extensions::packaged_csv_connector_exports_through_the_real_host
```

This test installs the actual packaged component into a migrated PostgreSQL
workspace, grants its capabilities, runs an export, a multi-batch import and a multi-batch export
through the production Wasmtime task handler, restarts the runtime between
batches, and verifies output/download and 30-day retention. The
`packaged_transfer_import_rejects_ssrf_without_network_io` test packages
a second component and exercises the actual `transfer` WIT denial path.
When public HTTPS is available, set `ATTRICAT_PUBLIC_HTTP_TRANSFER_TEST=1`
and run `packaged_public_http_transfer_and_redirect_policy` to exercise
real bounded HTTPS input, denied redirects and idempotency-keyed PUT delivery
through that packaged component. The test requires `httpbin.org`; it is
opt-in to keep offline CI deterministic. For an
S3-backed deployment, side-load the same archive via `acli extension sideload
--file ...`, grant `attricat.read`, `attricat.write`, `artifacts.read`,
`artifacts.write`, enable the release, then POST an export or import to
`/extensions/attricat-connector-csv/operations` and inspect the run and
`/extension-operation-runs/{run_id}/artifacts` afterward. The run list returns
the most recent 200; `GET /extension-operation-runs/{run_id}` retrieves an older
run by ID. Run history includes `schedule_id` and `outputs_expired`
without exposing input or secrets. `last_error_code` names the host's category
of the last failure (`rejected`, `retry` or `operation`) and
`last_error_message` holds its diagnostic as JSON. Every value of the
extension's secrets is first replaced with `[redacted]` (they are the only
credentials a component can read; connection tokens never reach it), then a
JSON diagnostic gets secret-named fields redacted and plain text, such as a
fault's or trap's, is kept as `{"message": ...}`. The text message of a typed
`rejected` or `retry` failure is kept in a `message` field beside the
rejection's `rejection_code`; a JSON-object message keeps its own fields
instead. Only when the extension's secrets cannot be read is the text stored
as `operation failure (diagnostics redacted)`. Handler and export-status
messages lose the secret values the same way. A committed batch clears the
run's last failure. The run's page shows the failure's message to the person
who started it, and lists the records a completed run reports as failed in
`progress.results` (`[{record_id?, outcome, message?}]`, `outcome` being
`succeeded`, `failed` or `skipped`). The extension's Failures tab and
**Manage → Extensions → Failures** for every extension, both backed by
`GET /extension-failures/runs` and `/extension-failures/deliveries` (the tab
passes `extension_id`), list
failed and retrying runs and completed runs with failed records, with their
messages, beside rejected and exhausted handler deliveries. Reject with a
specific code and a message a person can act on, and never put a secret in
either.

When available, the sibling checkout at `../../extensions/attricat-extension-example`
contains the packaged `attricat-extension-example` formula component using the
`attricat:host` ABI and sandboxed client contributions. It
responds to `record.updated.v1` by writing a calculated numeric attribute.

The same checkout's `just pack` also writes `dist/reference-documents.tar.zst`
(`attricat.reference-documents`), which exercises actions and dialogs: grant all of
its permissions and enable it, then use **Generate document** from a record
preview, an Explorer row, or an Explorer selection. It renders PDFs (separate,
ZIP, or combined) in an interactive operation run, writes a `report.json` with
per-record results, and annotates records whose output was finalized. A
record without values fails rendering on purpose, which exercises partial
failures without failing the run.

Run the real-host compatibility suite only against a worktree-local stack after
creating an owner personal API token:

```sh
just setup
just dev # separate terminal
source .worktree
export ATTRICAT_TOKEN=... # owner token for this worktree
just test-reference-extension-e2e
```

The suite builds and packages the maintained sibling example archive, side-loads
it through the public CLI, grants every manifest-declared capability, enables
it, and downloads a declared client contribution. It creates a fresh formula
blueprint and record, updates a dependency in the default context, and waits
for the real event handler's calculated write in that same context. It uses no
repository/runtime mocks. The caller's token needs extension management,
blueprint write/publish, record write/read, and audit-read permissions.

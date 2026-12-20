# Install and operate solution packs

A solution pack is a versioned `.tar.zst` archive supplied by a publisher. It
sets up ordinary workspace resources for a use case: blueprints, contexts and
publication channels, rules, workflows, saved searches, navigation, extension
layouts, label translations, presentation assets, setup guidance, and optional
samples. A pack only provisions a new installation.

After applying a pack, users work with its resources through normal Attricat
features. There is no pack service to keep running, and packs do not retain
ownership or synchronize resources. An installation can be undone while
nothing outside the pack depends on it; see [Undo an installation](#undo-an-installation).

## Install from the web

**Manage → Solutions** lists the packs the official Attricat registry offers
and those installed in the workspace. A new workspace offers the same list as
the first step of its getting-started page.

1. Choose **Set up** on a pack. Decide whether to add its sample records and,
   if its default code prefix is taken, choose another.
2. **Review installation** plans the pack without changing the workspace. The
   review lists what is created and every extension the pack installs with the
   permissions it is granted. Conflicts are listed instead, with a way back to
   change the options.
3. **Install** runs in the background; the page shows each pack's progress and
   can be left. A pack that needs other packs installs them first, in order,
   and stops at the first failure. When a pack installed after the first one
   needs an extension, the install pauses before granting anything and shows
   that pack's review; **Continue installing** accepts it.
4. When it finishes, **Next steps** shows the pack's setup checklist and guide.

Only packs that the registry has reviewed, at the version and SHA-256 digest
it pins, are offered or installed. If the registry cannot be reached, the
installed list still shows and the install retries; a downloaded archive that
does not match its pinned digest is refused with
`solution_pack_release_mismatch`. **Try again** on a stopped install continues
it from the first pack not yet installed. One install runs at a time per
workspace. Packs applied with `acli` appear in the installed list too.
Installing needs `solution_packs.manage` and is unavailable in demo mode and
in [demo workspaces](demo-workspaces.md).

## Before you start

- For `acli`, obtain an immutable archive from a trusted publisher and review
  its release notes and compatibility requirements. Only the web install
  downloads packs, and only the releases the official registry pins.
- Use an authenticated `acli` session or personal token for the intended
  workspace. Pack administration requires `solution_packs.manage`, granted to
  the workspace owner and administrator roles by default. See [CLI](cli.md) and
  [authentication](authentication.md).
- Check the selected server and workspace before applying. Test unfamiliar
  packs in a disposable development workspace first, especially with samples.
- A pack may install the extensions it requires from the official Attricat
  extension registry. Applying it installs, configures, grants, and enables
  them without a separate approval; see [Extensions](#extensions). It never
  removes, upgrades, or reconfigures an installed extension.

Do not edit or repackage a supplied archive to work around validation errors.
Ask its publisher for a compatible release.

## Inspect the archive

```sh
acli solution-pack inspect --file pack.tar.zst
```

The server validates the archive and returns its identity, version, digest,
resource summaries, extension requirements, guidance counts, and sample-data
warnings. The `seeds` summary lists prerequisite packs, contexts and their
publication channels, rules and workflows with whether each is installed
enabled, and saved searches. Inspection does not apply resources or persist the archive. Validation
alone does not mean the pack is suitable for your workspace.

## Create and review a plan

```sh
acli solution-pack plan create --file pack.tar.zst \
  --prefix example --blueprint-publication publish
acli solution-pack plan get <plan-id>
```

Planning saves an immutable dry run without changing catalog resources. Review
readiness, all actions, conflicts, extension requirements, and the sample-data
selection.

- `--prefix` determines new blueprint codes, such as `example_product`. It must
  be 1–32 characters, start with a lowercase letter, contain only lowercase
  letters, digits, and underscores, and not end with an underscore.
- `--blueprint-publication draft` creates drafts on apply; `publish` creates
  published blueprints. Navigation entries and sample creation may require
  published targets, so choosing `draft` can block such a pack.
- With `publish`, apply creates blueprints in dependency order, whatever their
  declaration or key order: included blueprints, the blueprints a table column
  or `browse_by` path reads, a movement's target and factor blueprints, and the
  blueprints an attribute's `default_from` path, a label path or a view's
  `suffix` path reads are created first. Such a path back to the blueprint
  itself (a variant's `base.price`) adds no dependency. A cycle among these
  paths is rejected at inspection. With `draft`, a blueprint whose table path or `default_from`
  reads another new blueprint is blocked as
  `draft_table_path_target_unpublished` or
  `draft_default_from_target_unpublished`, because saving resolves those paths
  through published revisions only.
- Sample data is omitted unless you explicitly add `--include-sample-data`
  during planning. Review [sample-data safety](solution-pack-sample-data.md)
  before selecting it.

Extension requirements have their own statuses: `satisfied`, `install` (apply
installs the listed official release), `blocked`, or `skipped`.

| Action | Meaning |
| --- | --- |
| `create` | Create a new blueprint, context, publication channel, rule, workflow, saved search, asset, or selected sample record. |
| `map` | Reuse an explicitly selected compatible resource, a selected context, or a resource a prerequisite pack installed. |
| `append` | Add navigation (with the sections it uses, after the workspace's own), extension-layout, or translation entries. |
| `satisfied` | The requested setting or publication channel is already present exactly. |
| `skip` | Leave an optional unavailable item out. |
| `conflict` | Existing workspace state prevents the operation. |
| `blocked` | A requirement is unmet or the requested change is unsupported. |

Only ready plans can be applied. Plans expire after 24 hours if application has
not started. Planning does not reserve ordinary blueprint codes against other
users; apply checks the workspace again.

## Resolve conflicts and requirements

For a code collision, choose a different prefix, or explicitly reuse a published
blueprint whose definition matches the pack exactly. Use resource keys reported
by inspection and the publisher's installation instructions:

```sh
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map blueprints/product=shared_product
```

You must select existing resources explicitly. If a resource does not match,
Attricat reports a conflict without overwriting or automatically adopting it.

For presentation-asset reuse, inspect existing assets and supply an exact match:

```sh
acli presentation-asset list
acli presentation-asset get <asset-id>
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map-asset assets/brand-logo=<asset-id>
```

A navigation shortcut the workspace already has for one of the pack's
blueprints must match the pack: different role visibility is a
`visibility_mismatch` conflict, and a shortcut in another section than the one
the pack names is a `section_mismatch` conflict. Move or edit the shortcut in
the workspace navigation settings, or remove it, and create a fresh plan.

If an extension requirement is blocked, resolve it through normal extension
administration and create a fresh plan. See [Extensions](#extensions).

## Contexts and publication channels

A pack can declare contexts, for example for markets or languages, and mark some
of them as publication channels. Each appears in the plan as a `context` action
and, for a channel, a `publication_channel` action with key `channels/<code>`.

By default, planning creates each context with the prefixed code
`<prefix>_<code>` under its declared parent (or the workspace default context)
and creates its channel. To use a context your workspace already has instead,
map it explicitly:

```sh
acli context list
acli solution-pack plan create --file pack.tar.zst --prefix example \
  --blueprint-publication publish \
  --map-context contexts/poland=PL
```

A channel can also require pack rules and a valid record before publication.
The plan shows them as `required_rule_codes` (the rules' physical codes) and
`require_valid_record`, and orders channel actions after rule actions. A
channel whose required rule cannot be created or found is
`dependency_not_creatable`. Apply writes the channel through the same
validated path as an ordinary channel update. A required rule that is
installed disabled is ignored by the channel gate until it is enabled, because
the gate uses only enabled rules.

A mapped context is used as it is; its data and parent are not changed. If the
pack declares it as a channel, a channel whose enabled state and required
checks match exactly is `satisfied`, a missing channel is created, and a
channel whose settings differ is a `publication_channel_mismatch` conflict. Packs never change an existing channel.
Apply rechecks mapped contexts and channels, so a later change makes the plan
stale. Rules, saved searches, and sample values that use a pack context use the
created or mapped workspace context.

## Rules, workflows, and saved searches

- **Rules** are created for the plan's created or mapped blueprint, in the
  mapped context if they declare one. The pack declares whether each rule is
  enabled; the others are installed disabled.
  A rule needs a published blueprint, so with `--blueprint-publication draft` a
  rule for a newly created blueprint is `blueprint_not_published`. New rule
  codes are `<prefix>_<code>` and conflict with an existing rule code.
- **Enforcing rules** on a mapped or reused blueprint, which may already have
  records, are created disabled even when the pack enables them. The rule
  action's summary keeps `requested_enabled: true` and reports
  `enable_deferred_reason: enforcing_rule_requires_dry_run`. Enable it through
  the ordinary rule lifecycle after a full dry run. Apply also enforces the
  ordinary enable gate, so an enforcing rule on a blueprint that gained
  records since planning fails its step instead of being enabled unchecked.
- **Workflows** are created with code `<prefix>_<code>` and always published;
  they are enabled only if the pack declares so. Packs cannot seed schedule triggers, because a
  schedule targets one workspace record.
- **Saved searches** are created as named Explore searches with **Workspace**
  visibility, so they appear in every authorized member's saved searches. The
  person who applies the plan owns them. Their blueprint, relationship and
  context references use the plan's physical codes. Planning validates the
  search with those codes like any saved-search write; a search that becomes
  invalid, for example larger than 32 KiB, is `saved_search_state_invalid` and
  its summary gives `invalid_state_reason`.

Enabled rules and workflows react to later workspace activity, including sample
records created by the same application. Review them before applying. Once
installed they are ordinary resources: disable, revise, or delete them through
normal administration.

## Prerequisite packs

A pack can require other packs, for example a supplier-compliance pack that
reuses the Supplier blueprint of a supplier-master pack. The plan shows each
prerequisite as a `prerequisite` action:

- `map` with `prerequisite_satisfied`: a completed application of the required
  pack, with the newest version in the declared range, is reused.
- `blocked` with `prerequisite_missing` or `prerequisite_incompatible` (the
  summary lists the versions that are installed).

Blueprints the pack declares as reused from a prerequisite are mapped to the
blueprint that prerequisite's application created or reused, but only when the
latest published revision matches the pack's definition exactly
(`prerequisite_blueprint_match`). A changed, unpublished, or deleted blueprint is
`prerequisite_blueprint_incompatible` or `prerequisite_blueprint_unavailable`;
the plan never creates a copy. Reused blueprints cannot be mapped with `--map`.
Attricat never installs prerequisites for you: apply the prerequisite pack
first, then create a fresh plan.

## Extensions

Planning looks up every extension the pack requires that is not installed in
the workspace. When the official Attricat registry offers a release in the
pack's version range, the requirement's status is `install` and the plan shows
the selected release (`install.version`, `install.repository`,
`install.tag_name`) and the permissions apply will grant (`install.grants`).
Workspace-added registries are never used. Planning therefore needs access to
the official registry and fails with `503` while it is unreachable. Planning
downloads and validates the release but installs nothing.

A requirement's configuration template may name the pack's blueprints as
`{"$ref": "blueprints/<key>"}`, an object with that one key. The plan writes in
the code its mappings give that blueprint (the pack's prefix, or an existing
blueprint it maps to), installs a new release with that configuration and
compares an installed one against it. Pack validation refuses a `$ref` to a key
the pack does not declare; the release's configuration schema is checked
against the pack's own codes when planning resolves it, and against the
plan's codes when the plan is saved
(`resolve_configuration_template`, `CONFIGURATION_TEMPLATE_REF_KEY`).

Before its other steps, apply downloads that exact release again and installs
it. It applies the pack's configuration, grants the release's required
permissions, and enables it. Optional permissions are not granted. Each
installation, configuration, grant, and enablement is recorded in the
extension's lifecycle history and the audit log like a manual change. If the
release changed since review, apply refuses it as `solution_pack_plan_stale`;
create a new plan.

A pack does not change extensions that are already installed:

- A compatible installation satisfies the requirement as it is, enabled or not.
- An incompatible version, a quarantined installation, or a configuration that
  differs from the pack's template blocks a required extension. Resolve it
  through [extension administration](extensions.md) and plan again; packs never
  upgrade or reconfigure an installed extension.
- Re-applying a completed plan does not re-enable an extension an operator
  disabled afterwards.

Extensions a pack installed are ordinary installations. Manage, disable, or
remove them through normal extension administration.

A pack's blueprints may list record and Explorer extension contributions in
`views.detail.extensions` and `views.table.extensions`
([placement](extensions.md#where-record-and-explorer-contributions-appear)).
The entries need no extension requirement and stay in the created blueprint
even when the extension is not installed; they take effect once it is enabled.
Each blueprint action's `summary.view_extensions` lists them with a `status`:
`available`, `extension_not_installed`, `extension_not_enabled` or
`contribution_missing` (ignored until that changes), or, with `warning: true`,
`contribution_targets_other_view` or `contribution_has_no_view`, which will not
appear where they are listed. A pack's workspace extension layout may only
arrange shared outlets, such as navigation and panels.

## Apply and verify

```sh
acli solution-pack apply <plan-id>
acli solution-pack applications list
acli solution-pack applications get <application-id>
acli solution-pack checks list <application-id> --limit 25 --offset 0
acli solution-pack checks get <application-id> <run-id>
acli solution-pack checks rerun <application-id>
```

Apply accepts only the reviewed plan ID; you cannot change its choices. The server revalidates
workspace state before each step. Completed applications receive an informational
check run; operators can rerun checks after setup changes. False check results
do not roll back resources or block an otherwise completed application.

Follow the publisher's setup checklist and try the intended business workflow.
The application record documents the resources created or reused. It does not
track later user edits.

On a hosted deployment, the operator may install a pack when it creates the
workspace, from the packs the deployment offers; see
[solution pack installs](api.md#solution-pack-installs). That application
appears in `applications list` like any other, and the audit log attributes it
to the operator rather than a member. Its saved searches belong to the
workspace's owner, or to the person invited to become it.

## Retry and recovery

Retry an interrupted or resumable failed application with the same plan ID.
The server verifies completed steps and continues pending steps without
duplicating resources. Every created resource, including contexts, channels,
rules, workflows, and saved searches, commits together with its step record. A
started application can resume after the original plan expires,
subject to its application-specific retention deadline.

A stale plan cannot silently overwrite changed workspace state. Review the
application's completed steps and diagnostic before planning again. If a later
step fails permanently, previously completed writes remain in the workspace;
Attricat does not roll them back. To give up on an application that cannot
finish, abandon it with `acli solution-pack applications abandon
<application-id>`; its completed writes stay, and a new plan can then be
applied.

Sample-selected plans have additional identity and recovery constraints. Do not
create a fresh plan expecting it to replay the same dataset. See
[sample retry, expiry, and abandonment](solution-pack-sample-data.md#retry-expiry-and-abandonment).

## Translations

A pack may ship entries for the workspace [lexicon](blueprints.md#translated-labels),
shown as the `workspace/lexicon` setting in inspection and as one `append`
action in the plan. Applying it adds entries that are missing and updates
entries a pack supplied earlier. Entries written in the workspace, before or
after installation, are never overwritten, and editing a pack-supplied entry
makes it a workspace entry. Translation entries never conflict, so the step's
result reports how many entries were written (`written_count`). Manage the
entries afterwards with `acli lexicon` ([CLI](cli.md#translations)).

## Limits and removal

Packs cannot alter membership or role grants, change existing contexts or
channels, install extensions from anywhere but the official registry, upgrade
installed extensions, run executable installers, or
update existing blueprints, rules, workflows, or saved searches. There is no
generic settings replacement or continuing resource ownership.

`acli` applies only the archive it is given; it does not install prerequisite
packs. The web install does, from the registry. Beyond
[undoing an installation](#undo-an-installation), administrators may edit or
remove individual resources through normal operations, subject to permissions,
dependencies, publication, and retention rules. Removing application history is
not a supported way to remove resources.

## Undo an installation

**Undo installation**, on an installed pack's page or a finished install,
removes what that pack created: its blueprints with their records, contexts,
publication channels, rules, workflows, saved searches, navigation entries,
extension layout entries, and translations it supplied. Blueprints and other
resources it reused from earlier packs or the workspace stay. Packs installed
together with it, such as its prerequisites, can be removed in the same step
when nothing else needs them.

The dialog first shows exactly what goes, including resources edited since
installation and the number of records people added or changed, which must be
confirmed separately. The undo is refused with `solution_pack_undo_changed`
when the workspace changed after that preview, and runs in one transaction:
everything listed goes, or nothing does.

An undo is refused with `solution_pack_undo_blocked` while anything outside the
pack depends on it: another installed pack, blueprints, rules, or workflows
that refer to its resources, contexts added under its contexts, records outside
it linked to its records, records under a retention hold, or more than 10,000
records. The dialog names what blocks it. While an install is running, an undo
waits for it.

Extensions the pack installed stay installed and enabled; remove them under
**Extensions** if nothing else uses them. An extension keeps the configuration the pack gave it, so installing the pack again with another prefix is blocked (`configuration_mismatch`) until that extension is removed. Audit entries and events stay, and
each removed record emits `record.deleted.v1`. Installing the pack again later
creates new resources with new IDs. Saved searches of other people that refer
to removed blueprints remain, and return nothing.

The API is `GET` and `POST /solution-packs/applications/{application-id}/undo`;
see [API](api.md).

## Start over

While a workspace holds no data worth keeping, for example while a pack is
still changing before go-live, an owner can return its catalog to that of a new
workspace and apply the pack again:

```sh
acli workspace reset-catalog --dry-run
acli workspace reset-catalog --confirm <login-identifier>
acli solution-pack plan create --file <archive> --prefix <prefix> --blueprint-publication publish [--include-sample-data]
acli solution-pack apply <plan-id>
```

The reset (`POST /workspace/catalog-reset`, `workspace.manage`) runs only while
the server has `ATTRICAT_SETUP_MODE=true` ([configuration](configuration.md));
otherwise it returns `403 setup_mode_required`, though `--dry-run` still works.
Turn setup mode off once the deployment holds data worth keeping. The reset runs
in one transaction and cannot be undone. It deletes every blueprint and everything
built on it: records with their values, history, comments, approvals,
publications and movements; shared attributes; contexts other than `default`;
publication channels; rules and workflows with their runs; saved views;
translations supplied by packs; extension runs, export mappings and
blueprint-scoped extension configuration; solution pack plans, applications and
sample-data reservations; domain events, the audit log and notifications.
The settings packs apply, Explore navigation with its sections and the
extension layout, are cleared; tag colors and agent settings stay. Role grants and pending invitations scoped to a blueprint,
record or context are removed, since those ids never come back.

The reset also advances the workspace's `catalog_epoch`, which pack planning
folds into the IDs it generates (`deterministic_target_id`). Applying the same
archive with the same prefix again therefore creates blueprints, contexts and
other resources with new IDs, so nothing cached under a deleted ID, such as an
immutable published blueprint revision, is served for them. A workspace that
was never reset keeps the IDs it would have had without an epoch.

Members, workspace-wide role grants, roles, teams, personal API tokens,
single sign-on, installed extensions with their grants, secrets, connections,
storage and schedules, workspace translations, presentation assets, files,
tag colors, agent settings and agent conversations stay. Files no longer attached to anything are purged by
ordinary file retention. Data an extension keeps in its own storage may still
name deleted records.

Work already running is not waited for: rule, workflow, migration, event
delivery and extension runs end at their next step without a retry. The reset
writes one audit event with the number of rows it deleted from each table.

# Relationship Authoring

These relationship options extend the basics in
[Blueprint Authoring](blueprints.md#attributes): `value_type: relationship`,
`target_blueprint` and the two cardinalities.

## Several target blueprints

`target_blueprints` lists every blueprint a relationship may target. It cannot
be combined with `target_blueprint`; a one-item list is the single-target form.

```yaml
attributes:
  - code: subject
    value_type: relationship
    target_blueprints: [product, product_revision, material, part]
```

A write linking a record of any other blueprint returns
`422 relationship_target_type_mismatch`. Compiled attributes expose the complete
allowed set as `target_blueprint_codes` (empty means any blueprint);
`target_blueprint_code` is set only when exactly one target is allowed.

A relationship path may pass through a multi-target relationship, such as
`item.unit` or `item.supplier.name` where `item` links to a product or a
material. Table columns and their sorting, Explorer filters,
`relationship_filters`, saved searches (including solution-pack seeds), agent
search filters and the search syntax resolve it the same way
(`attricat_validation::relationship_path`):

1. The segment after the hop is looked up in the latest published revision of
   **every** allowed target.
2. The path is valid when at least one target declares the segment, and every
   target that declares it agrees on its `value_type`. For a relationship the
   path continues through, they must also agree on its set of targets, which
   are where the next segment is looked up. Otherwise the request or definition
   is rejected with `422 relationship_path_type_conflict`, whose `details`
   name the blueprints of each kind.
3. A record linked to a target that lacks the segment shows no value and does
   not match, as for a historical revision whose path no longer resolves.

Shared parameters declared once in a mixin have the same code and value type
on every target, so a path through them always resolves. Table metadata lists
a path's `declared_on` blueprints when only some targets declare its leaf, and
Explorer's field picker names them. The usual limits still apply: at most
three hops, a scalar leaf for columns, and `cardinality: one` on every hop for
sorting. An unrestricted relationship (no targets) cannot be continued
through, since no published revision describes what lies beyond it. A
relationship filter (`relationship_filters`, and a picker's `target_scope`) may
end in a multi-target or unrestricted relationship, since its last hop only
matches the selected records. Path walks (`REACHED_SQL`) follow links to any of
a relationship's allowed targets.

Relationship facets with a `hierarchy_field`, tree-facet paths
(`source_relationship_field`) and `browse_by` still need a single target on
every hop a path continues through: a tree's nodes and the browse rail come
from one blueprint's records, so continuing through several blueprints needs a
separate design. Explorer's relationship-facet paths follow the same rule. The record relationship picker searches up to four allowed blueprints at once;
with more, or every record blueprint when the relationship names no target, it
first offers the blueprints in the same list and then searches the chosen one,
and an `incoming_relationship_list` on any
allowed target can list the field. A migration preview reports
`relationship_target_changed` when the allowed set differs between revisions.

## Hierarchies

`acyclic: true` rejects relationship writes that would close a cycle through
the attribute. `tree: true` is an acyclic hierarchy where every record has at
most one target (its parent): it implies `acyclic` and defaults `cardinality`
to `"one"` (`"many"` is rejected). Both require `context_editable: default`,
because cycle checks follow direct default-context edges, and the targets must
include the blueprint itself (any target set is allowed for mixins; a consuming
record blueprint must then be among the selected attribute's targets).

```yaml
attributes:
  - code: parent
    value_type: relationship
    target_blueprint: location
    tree: true
    context_editable: default
```

- A write closing a cycle returns `409 relationship_cycle` with
  `error.details = { attribute, path }`. `path` lists record IDs from the
  written record along the cycle back to it, for example `[c, a, b, c]`; a
  self-link is `[a, a]`.
- In a tree, a second target returns `409 relationship_cardinality_conflict`,
  also for records pinned to a revision that allowed several.
- The check walks edges of every revision of the blueprint family's field
  (matched by code), resolved in each context whose value the edge becomes.
  It runs while the edge is inserted, under the workspace relationship lock
  every relationship writer holds, so concurrent writes cannot jointly create
  a cycle.
- Removing an edge is not checked. For a record pinned to an older revision
  that allowed non-default edges, removing its last edge in a context exposes
  the inherited edge there, which can close a cycle. Publishing a revision
  that changes the hierarchy, and moving a context to another parent, recheck
  all edges and report such cycles.
- The latest published revision decides whether a field is a hierarchy, for
  every record in the family.
- Publishing a revision that adds or changes `acyclic`/`tree` checks existing
  edges first. Cycles, or tree records with more than one target, fail
  publication with `409 relationship_hierarchy_violations` and
  `error.details = { attribute, cycles, multiple_parents }` (up to 20 each).

## Owned records

An `owned_records` attribute makes another blueprint's records part of this
one's, such as an order's lines. It holds no value: it lists the live records
of `blueprint` whose `back_link` relationship links to the record. The owned
blueprint keeps an ordinary relationship back.

```yaml
# order
attributes:
  - code: lines
    value_type: owned_records
    blueprint: order_line
    back_link: order
# order_line
record_schema: '{"type": "object", "required": ["order"]}'
attributes:
  - code: order
    value_type: relationship
    target_blueprint: order
    cardinality: one
    context_editable: default
```

- Only record blueprints declare it, with both `blueprint` and `back_link` and
  none of the keys that shape a value (`value_schema`, `default_value`,
  `default_from`, `cardinality`, `readonly`, `lock_when_referenced`,
  `generated`, `balance`, `target_scope`, `picker_filter`). A blueprint can't
  own its own records, owns a given blueprint through one attribute at most,
  and its `record_schema`, unique keys and movements can't name the attribute.
- The back link must target the owner, have `cardinality: one` and
  `context_editable: default`, be listed in the owned blueprint's
  `record_schema.required`, and not be set by a movement. A blueprint's records
  are part of one kind of record at most. Publication checks this once both
  blueprints are published, in either order, and refuses an owned-blueprint
  revision that breaks it; solution packs check it at planning.
- Place the attribute only in `detail`, as a `field` block without `editor` or
  `suffix`. It shows as an editable table of the owned records, also on the
  create form, with the attribute columns of the owned blueprint's
  `views.table` (every attribute but the back link without one). It can't be a
  table column, label path, `browse_by` or `suffix` path.
- Writing the attribute fails with `422 owned_records_readonly`; changing an
  owned record's back link fails with `409 owned_record_moved`.
- Deleting a record deletes its owned records first, or nothing if one can't
  be deleted. A status `lock` covering the attribute (`all` or its code) locks
  them (`409 record_locked`). A grant on the owner covers them; creating
  records still needs a workspace grant.
- A [duplicate](blueprints.md#duplicates) always copies them, and search
  finds the owner by them: `lines.item:widget`, `lines.quantity:>=5`, or a
  relationship filter on `lines`. Nesting is followed at most 4 levels.
- Blueprint responses of the owned blueprint carry `owner`
  (`{blueprint, attribute, back_link}`), read from the latest published
  revisions and cached per catalog generation
  (`AttricatRepository::blueprint_owner`). The web app's `offersCreate`
  refuses such a blueprint, so owned records are only added in their owner's
  table: no Explorer **Create**, create-page blueprint choice, relationship
  create-in-place, **New …** action or **Create another**. The API still
  accepts a record created on its own with its back link set.

## Target scope

`target_scope: {attribute, equals}` on a relationship with exactly one target
blueprint filters its record picker: it offers only targets whose `attribute`
links to the record this record's `equals` links to, such as the unit
conversions of the selected product. `equals` must be another relationship
of the blueprint with `cardinality: one`; publication checks that `attribute`
is a single-target relationship of the target blueprint's latest published
revision (`repository/movements.rs`). The check itself is
`attricat_blueprint::target_scope_problem` (`target_references.rs`), which
solution-pack planning also applies against the pack's own target, and which
warns when a target's new revision no longer fits (see
[Picker filter](views.md#picker-filter)). The scope is stored on the attribute
row (`attributes.target_scope`) and is only a picker filter: the web form sends
it as a `relationshipFilters` entry. Guard saved values with a `linked` record
check.

Picker filters, label paths and unit suffixes are described in the view
configuration guide.

File attributes declare their cardinality and upload policy. `many` values are
ordered by default; set `ordered: false` when callers must not rely on their
order. File policy fields are valid only with `value_type: file`.

```yaml
attributes:
  - code: product_images
    value_type: file
    cardinality: many
    allowed_mime_groups: [image]
    allowed_extensions: [jpg, png, webp]
    max_bytes: 10485760
    purposes: [product_image]
    image_only: true
```

`cardinality` is `one` by default. The compiler rejects a file value schema or
relationship target, duplicate/empty policy entries, invalid purpose codes,
zero size limits, and ordered single-file declarations. The persisted policy is
part of the pinned blueprint revision.

# View Configuration

Blueprint `views` define declarative layouts for catalog screens. The platform
renders known blocks and registered components; definitions never run arbitrary
frontend code. Views are optional, with schema-order fallbacks for blueprints
that do not define them.

## View Types

- `detail`: the record page layout, used for both display and editing, and
  the layout of the create and migration forms.
- `page_title`: the record page's browser tab title, joined from scalar
  `fields` with an optional `separator`. Record blueprints only, under that
  name. The page falls back to the `dropdown_option` label, then a short ID.
- `table`: configured columns in the record explorer.
- `quick_create`: the fields of the quick-create form, in order. Record
  blueprints only, under that name; see [Quick create](#quick-create).
- `linked_create`: **New …** items in the record page's Actions menu that
  create a record of another blueprint linked to this one. Record blueprints
  only, under that name; see [Linked create](#linked-create).
- `explorer`: Explorer defaults. `browse_by` names the single-target
  relationship the browse rail lists first, a relationship path of up to three
  hops with `cardinality: one` such as `model.brand`, or is `false` to keep
  the rail closed (see [Relationship tree facets](search-facets.md)). The
  compiler checks the first hop; saving and publishing resolve the rest
  through the published target blueprints, as for table column paths.
  `listed: false` leaves the blueprint out of the Explorer's blueprint select
  (`ExplorerSearchForm`), the **All blueprints** overview while it has no
  query (`ExplorerOverview`), and the create form's blueprint choice
  (`RecordBlueprintSelect`), all through `isExplorerListed`. **Show all
  blueprints** reveals them in the select, an overview query searches them,
  links still open their records, and the agent's `list_blueprints` reports
  `listed`. It is a navigation hint, not access
  control.

`detail` uses a recursive layout root. A table column may reference a
local scalar field or a scalar leaf through at most three relationship hops.

On the record page (`RecordInlineFields`), every field the user may change is
an always-editable control in its `detail` position; readonly, status-locked
and default-context-only attributes, and every field for users without write
permission, render as values. Editable fields placed in the
`attricat.record_heading` block are offered as editors before the layout,
because the heading only displays values. Editable attributes the layout does
not place render after it under **Other attributes**, and reusable attributes
under **Additional attributes**, so a required attribute is never out of
reach. An unplaced attribute locked by a status, a referencing record or an
applied movement stays under **Other attributes** as a value. The create and migration forms (`RecordForm`) use the same order:
heading fields, the layout, then **Other attributes**.

## Extension placement

A record blueprint's `views.detail` and `views.table` decide which record and
Explorer extension contributions appear on its records, in order, through
`extensions`: `<extension-id>/<contribution-id>` entries, at most 32, each
once. Only contributions that declare that view appear (`detail`: record
actions and header actions, record tabs and form assists; `table`: Explorer
row, bulk and toolbar actions). A view that only places extensions keeps the
default layout or columns:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/recalculate, acme.inventory/summary]
  table:
    type: table
    extensions: [acme.stock/recalculate-selected]
```

The lists are versioned with the revision and neither grant permissions nor run
extension code. Entries for extensions that are not installed or enabled are
ignored until they are; an entry for a contribution of the other view, or of
none, is accepted with a warning. The workspace extension layout keeps
arranging the shared outlets (navigation, panels) only. See
[Extensions](extensions.md#where-record-and-explorer-contributions-appear).

The record page shows every placed record tab as a subtab of one extensions
tab. `views.detail.record_tabs` arranges it: `default` names one of the
view's `extensions` that the page opens on, with the extensions tab first;
`label` renames that tab (lexicon references resolve); and `data: hidden`,
which requires `default`, leaves out the Data tab and with it editing on the
record page, keeping the context picker and record actions above the tabs.
While the `default` tab is unavailable the page opens on the data as usual.
Presentation only: changing it never blocks record migration.

```yaml
views:
  table:
    type: table
    columns:
      - {field: title, label: Product}
      - {field: family.product_type.name, label: Product type}
```

`columns` must be non-empty and have unique `field` paths. Every intermediate
segment must be a relationship and relationship-path leaves must be scalar.
Direct columns may also be file attributes when a compatible renderer is used.
Paths are resolved with each linked record's pinned blueprint revision; incompatible
historical revisions yield an empty cell. `label` is optional; a direct column
defaults to the attribute's `name`. A relationship-path column defaults to
"Blueprint: field", the name of the blueprint that declares the leaf and the
leaf's `name` (or humanized code), such as "Customer: Name"; when several of
the last hop's targets declare the leaf, only the field's name is shown.

`link: true` on a relationship column or a relationship path makes each value a
link: a relationship column's labels open their records, and a path's values
open the records they were read from. A relationship column already carries its
targets' IDs; for a path, search returns each value with its record in
`table_links` (see [Search table path projections](api.md#search-table-path-projections)).
Saving rejects `link` on a local scalar or file column, which has no other
record to open, and together with a `renderer`, which would draw the cell
instead.

A `number` or `integer` column may list `suffix` paths, whose first value is
shown after each number as its unit; see [Unit suffixes](#unit-suffixes).

Use `attricat.table_image@1` to render a direct, image-only single-file attribute
as a thumbnail. Such a column falls back to the thumbnail when it names no
renderer; other file columns without one show the record's file count:

```yaml
views:
  table:
    columns:
      - field: main_photo
        label: Image
        renderer: {id: attricat.table_image, version: 1}
```

The renderer is valid only when the attribute has `value_type: file`,
`cardinality: one`, and `image_only: true`. It cannot be used on a
relationship path or a multi-file/non-image attribute. Empty values display the
normal unset state; files still processing or without a usable thumbnail show
the thumbnail status UI.
`fields: [title, price, available]` remains a legacy shorthand for
local scalar columns; do not combine it with `columns`.

Explorer's version-scope selector defaults to the current published revision,
can select an older published revision, and provides an explicit **All
versions** option. Current and historical single-version scopes can sort a
configured scalar column in ascending or descending order. In an all-version
scope, relationship sorting is enabled only when the complete matching result
set contains one source revision. The built-in **Schema** column is sortable
without any blueprint table-column configuration. Select **All versions** and
click **Schema** for ascending version order (oldest/outdated first); click
again for descending order (newest first). In a single-version scope every
record has the same schema version, so this sort only changes the ID tie order.
The built-in **Publication** column is sortable when the selected context is an
enabled publication channel. Click once for unpublished records first and
again for published records first. Changing the selected context sorts by
that channel instead; the agent `search_records` tool can request the same
order with `sort.field = "publication_status"` and `sort.context_code`.
Explorer has no data quality column: records that need attention carry the
`attricat.needs_attention` system tag, shown in the **System tags** column, and
for viewers with `rules.read` the **Data quality** filter
(`dataQuality` in saved searches) narrows results to `open`, `acknowledged`, or
`clean` records.

### Table context

Explorer sends its selected context as the search `context_code` (default
`default`). Table cells, relationship-path hops, scalar and relationship
filters, and column sorts read the value of the nearest context on the selected
context's ancestor path, so an untranslated value shows the inherited one. An
attribute with `context_fallback: none` reads only the selected context. The
**Display** column uses the nearest context's `display` label. Free-text query
terms still match values in every context.

The table uses the API's version-bound keyset cursor for the selected field.
Relationship-path sorting requires `cardinality: one` on every hop and uses
fixed-depth, leaf-first traversal for paths of up to three hops. Many-valued
paths are displayable but are not sortable, and columns that resolve to
non-scalar values are rejected.

A column path may pass through a relationship to
[several target blueprints](blueprint-relationships.md#several-target-blueprints), such as
`item.unit` on a stock record whose `item` is a product or a material. Its
leaf must exist on at least one target and have one value type on every target
that declares it; otherwise saving the blueprint fails with
`422 relationship_path_type_conflict`. A row whose linked record's blueprint
lacks the leaf has an empty cell and sorts with the rows that have no value.
The sort walks the same fixed-depth joins and reads leaf values of every
target blueprint, so no row is looked up per blueprint.

## Blocks

Container blocks are `stack`, `grid`, `section`, `tabs`, and `accordion`.
`stack`, `grid`, and `section` contain `children`; tabs and accordion sections
contain named `children` collections. Leaf blocks are `field`,
`relationship_list`, `heading`, `text`, and `divider`.

A `grid` shows its children in one column on small screens and side by side
from the `md` breakpoint. `columns` sets how many, from 1 to
`MAX_GRID_COLUMNS` (4), and defaults to 2. A grid with more than two columns
keeps two at `md` and shows all of them from `lg`. Children fill the columns
row by row. Record previews render every grid as one column.

```yaml
views:
  detail:
    type: stack
    children:
      - type: tabs
        tabs:
          - label: Overview
            children:
              - type: grid
                children:
                  - {type: field, field: title}
                  - {type: field, field: price}
```

Every referenced field must be an effective attribute. `field` accepts scalar
attributes; `relationship_list` accepts relationships only.

A `field` block on a `number` or `integer` attribute, balances included, may
list `suffix` paths for a unit shown after the value; see
[Unit suffixes](#unit-suffixes).

When editable, a relationship field opens the record picker for its allowed target
blueprints. With up to four, it searches all of them and groups the matches by
blueprint. With more, or when the attribute names no target and so allows any
record blueprint, the same list first offers the blueprints and then searches
the chosen one under its name; closing the list without a pick, clearing the
selection, or Backspace in the empty input goes back to the blueprints. Selected records are labelled with their own blueprint's
`dropdown_option` view in the Default context, falling back to the record ID
when there is no label or the editor cannot read the record. An
`incoming_relationship_list` may name such a field on any of its allowed target
blueprints.

## Incoming relationships

`incoming_relationship_list` displays records that reference the current
record through configured relationship fields. It opens a modal and does not
request linked records until the user opens it. Results are cursor-paginated;
`page_size` controls each requested page and is bounded by the API's
`INCOMING_RELATIONSHIP_MAX_PAGE_SIZE` setting.

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: name}
      - type: incoming_relationship_list
        label: Products in this category
        page_size: 10
        relationships:
          - {source_blueprint: product, field: categories}
        component: {id: attricat.incoming_relationship_list_display, version: 1}
```

Each selector names a source blueprint and one of its relationship fields. A
source record matched by multiple selectors appears once. Selecting an item
opens that source record. A field with several `target_blueprints` can be
listed on every allowed target blueprint.

With the default `display: links`, people who can write records also get a
**New {source blueprint}** button per selector, whose create form opens with
`field` set to the current record (`IncomingRelationshipLinks`). The web app
offers it only when `offersLinkedCreate` (`records/creatable.ts`) allows the
pair, the same rule [Linked create](#linked-create) actions follow:

- the source blueprint has a create form at all (`offersCreate`): something
  to fill in, and no `owner`. The blueprint API reports `owner`
  (`{blueprint, attribute, back_link}`) for a blueprint that a published
  [`owned_records`](blueprint-relationships.md#owned-records) attribute owns;
  such records, such as a document's lines, are added in their owner's lines
  table, never on their own, so this holds for every `field`, the back link
  included;
- the form takes `field` (`enterableOnCreate`): it is not a movement's
  managed target nor otherwise read-only, unless the record schema requires
  it.

`create: false` on the block leaves out every New button, and on a selector
(`{source_blueprint: …, field: …, create: false}`) that selector's, for the
remaining cases. The compiler allows it only with `display: links`. Like the
other view options it is presentation only and never blocks automatic record
migration.

`display: table` lists one relationship's records on the page instead, such
as an order's lines; `columns` names the source attributes it shows (every
attribute but the link back when empty) and `editable: true` lets people who
can write records edit their values in the table's cells, and add and delete
them in place:

```yaml
      - type: incoming_relationship_list
        label: Materials
        display: table
        editable: true
        columns: [item, quantity, conversion]
        page_size: 50
        relationships:
          - {source_blueprint: production_material, field: production_order}
```

The web app (`IncomingRelationshipTable`, loaded lazily because it uses the
record editors that register into the view registry) searches the source
blueprint with a relationship filter on this record and reads each row's
resolved default-context values. A number column shows the unit the source
blueprint's `views.table` declares for that field with `suffix`, after the
value and as the end adornment of its input, and a relationship changed in
a row moves it to the new target's unit before saving; declare units there,
not on the incoming list (see [Unit suffixes](#unit-suffixes)). In
an editable table each row (`IncomingEditableRow`) also loads its record
form and edits the cells it may change with the same `InlineFieldEditor`,
`useRecordFieldSaves` and `changeableInlineAttributes` the record page uses,
so saves, conflicts, status locks and applied-movement locks behave alike; `CompactFieldsContext` makes
choices a list and leaves out relationship previews in cells. **Add** opens a
new row (`NewIncomingRow`) whose cells are the columns' editors; Enter or its
save button validates them against the record schema and creates the record
with the link set, then empties the row; Escape discards it. A required
attribute outside `columns` fails that validation, so list every attribute a
new row needs; **Open** shows the row in the record
panel; **Delete** asks first. Once the record's status applied the rows'
movements, the record form's `settled_lines` names the
`{blueprint, relationship}` pair and the table only shows and opens rows; the
server refuses the changes anyway (`movement_lines_locked`, `movement_immutable`).
The compiler requires exactly one relationship for a table, and `editable`
and `columns` only with it.

A `field` block on an [`owned_records`](blueprint-relationships.md#owned-records)
attribute, allowed only in `detail` and without `editor` or `suffix`, renders
the same editable table: `ownedRecordsNode` (`views/ownedRecords.ts`) turns
the attribute into an `incoming_relationship_list` with `display: table`,
`editable: true`, `OWNED_RECORDS_PAGE_SIZE` (50) rows, the attribute's label,
and the owned blueprint's `back_link` as its one relationship, marked
`ownedRecords` so `incomingTableColumns` takes the columns from the owned
blueprint's `views.table`: its local columns in order, without relationship
paths or the back link, or every attribute but the back link when it lists
none. Without a layout `detail` view each
`owned_records` attribute shows this way by default. Editable incoming tables
remain for links that are not ownership.

On the create form an editable table, an `owned_records` one included (`stagedIncomingNodes`), takes rows before the record exists
(`StagedIncomingTable`). `CreateRecordPage` provides `StagedIncomingContext`
from `useStagedIncoming`: it chooses the new record's ID up front, keeps the
rows (also in the form's session draft, as `related`), and builds each
table's `incomingRowModel` from the source blueprint, which `NewIncomingRow`
shares, so rows in tabs that are not mounted are still submitted. On save,
empty rows are skipped, the others are validated like a new row, and the
record and its rows go to `POST /v1/records/batch` as creates, the record's
first with its chosen `record_id` and its staged files, so all of them are
created or none is. A failed row's `operation_index` puts the error on that
row instead of the form. A staged row reads nothing from the unsaved record;
`default_from` paths through the link back are filled by the server when the
row is created. A record without rows still uses `POST /v1/records`.

`views.detail` lays out both display and editing: the record page renders
every field the user may change as an editor in its place, and the create and
migration forms use the same layout. The compiler rejects a `views.edit`.

Field, relationship-list, and table blocks may optionally reference a
platform-registered component:

```yaml
views:
  detail:
    children:
      - type: field
        field: website
        component: {id: attricat.url_display, version: 1}
```

Component IDs use lowercase, underscore-separated dotted namespaces. React
component definitions are assembled by the TypeScript registry at
`apps/web/src/features/views/components/registry.ts`, with each
definition in its own module. The Rust validation contract is
`contracts/view-components.json`; it validates the
version, allowed props, placement, value type, and requested view capability.
The frontend registry test enforces matching metadata between the two.

## Quick create

`views.quick_create` lists the fields the quick-create form shows, in order:

```yaml
views:
  quick_create:
    type: quick_create
    fields: [name, email, company]
```

Each field is an attribute of this blueprint that people set: a scalar, file
or relationship attribute with `cardinality: one` or `many`. The compiler
rejects an empty list, duplicates, relationship paths such as
`company.name`, and readonly (including movement-managed), `generated`,
`balance` and `owned_records` attributes.

The web app always adds the `record_schema`'s required attributes the view
leaves out, so a quick-created record passes validation. Without a
`quick_create` view the form shows the required attributes; when there are
none, the local fields of the `dropdown_option` label; when there are still
none, the full `detail` layout. A duplicate unique value
(`[[unique_keys]]`) is reported on save, with an option to use the existing
record instead.

## Linked create

`views.linked_create` declares items in the record page's Actions menu that
create a record of another blueprint whose relationship points at the current
record:

```yaml
# on the company blueprint
views:
  linked_create:
    type: linked_create
    actions:
      - {source_blueprint: contact, field: company}
      - {source_blueprint: deal, field: company}
```

Each action shows as **New {source blueprint}**; its form opens with `field`
set to the current record. The compiler requires one to
`MAX_LINKED_CREATE_ACTIONS` (8) actions, each a distinct pair of valid codes.
Like an `incoming_relationship_list` selector, solution-pack planning checks
that `source_blueprint` is a pack blueprint and `field` one of its
relationships whose targets include this blueprint, and rewrites the pack key
to the installed code. Planning also refuses an action whose `field` the
create form cannot take: a movement's managed target, or another read-only
attribute the record schema does not require. Saving a blueprint through the
API does not check the other blueprint, so an action can name one that is not
published yet; the web app then leaves out actions that `offersLinkedCreate`
refuses, as for [incoming relationship lists](#incoming-relationships),
including those whose source blueprint has an `owner`, and those an
`incoming_relationship_list` of the `detail` view already offers as a New
button for the same `source_blueprint` and `field`.

Both views are presentation only: adding, changing or removing them never
blocks automatic record migration.

## Record Heading

The preview heading reuses a normal `stack` with the
`attricat.record_heading` component override. Its first child is the scalar
field rendered as the page `h1`; subsequent children are subtitle or metadata
content.

```yaml
views:
  detail:
    children:
      - type: stack
        component: {id: attricat.record_heading, version: 1}
        children:
          - {type: field, field: title}
          - {type: text, text: Current catalog entry}
```

The record ID is the fallback when the first field is unset or its renderer
fails. The heading block is removed from the normal detail body so it is not
rendered twice. This component is detail-only; its first child must be a scalar
field and later children may be text or scalar fields.

## Components

Data blocks select registered components with a versioned reference:

```yaml
views:
  detail:
    children:
      - type: field
        field: website
        component: {id: attricat.url_display, version: 1}
```

Where a `detail` field is editable, `viewFieldEditComponents` resolves the
display component's paired edit component (`editComponentId` in the
TypeScript definition, for example `attricat.url_display` →
`attricat.url_edit`). Fields without a paired editor use the built-in editor
for their value type.

### Extension attribute editors

A `field` in `views.detail` may also name an extension's attribute editor
under `editor`, by its `extension_id`, contribution `id`, `version` and `props`:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: price_gross
        editor: {extension_id: acme.formulas, id: formula, version: 1, props: {rows: 2}}
```

The compiler rejects `editor` in other views and malformed references; saving
and publishing check that an enabled extension declares that editor for the
field's value type and that the props fit its declaration
(`validate_field_editors` in `crates/repository/src/blueprint_resolver.rs`).
On the record page, `RecordView` passes the reference to `renderEditor`, and
`RecordInlineFields` draws `ExtensionAttributeEditor` when
`resolveAttributeEditor` finds the editor in the runtime; otherwise — and
until the editor is ready, or after it fails — the field keeps its default
control. Saving, validation, Escape and focus follow the inline-edit path.
See [Attribute editors](extensions.md#attribute-editors).

Component IDs use dot-delimited lowercase, underscore-separated segments. The frontend registry lives at
`apps/web/src/features/views/components/registry.ts`. Layout and
relationship components have their own modules in that directory; the field
controls below live together in `apps/web/src/features/views/controls`.
`RecordView` resolves a blueprint reference through this registry and isolates
field renderers with an error boundary.

The Rust blueprint compiler reads
`contracts/view-components.json` to validate a
component's version, props, placement, value type, and required `display` or
`edit` capability. Keep this contract synchronized with the TypeScript
definition. `registry.test.ts` verifies that their metadata is identical.

### Field controls

These controls change how an attribute of one value type is shown and edited.
They are opt-in per detail field or table column: unconfigured fields keep the
standard input and display for their value type. None of them accepts props,
and none changes what is stored.

| Control | Value type | Display (detail field, table column) | Paired editor |
| --- | --- | --- | --- |
| Color | `string` | `attricat.color_display@1` | `attricat.color_edit@1` |
| Email | `string` | `attricat.email_display@1` | `attricat.email_edit@1` |
| URL | `string` | `attricat.url_display@1` | `attricat.url_edit@1` |
| Phone | `string` | `attricat.phone_display@1` | `attricat.phone_edit@1` |
| Markdown | `string` | `attricat.markdown_display@1` (detail field only) | `attricat.markdown_edit@1` |
| Star rating | `integer` | `attricat.star_rating_display@1` | `attricat.star_rating_edit@1` |

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: website
        component: {id: attricat.url_display, version: 1}
  table:
    type: table
    columns:
      - field: website
        renderer: {id: attricat.url_display, version: 1}
```

Shared behavior:

- The color, email, URL and star rating editors validate in the web app only,
  as the value changes and again before the field is saved (on Save in the
  create form).
  Choosing a component does not constrain API, CLI or agent writes; add an
  attribute `value_schema` or the blueprint `record_schema` for that.
- String values are trimmed before saving, except Markdown, which is stored
  verbatim.
  Clearing an optional value unsets it; required, readonly, context and draft
  behavior is the same as for other fields.
- Display controls never hide data. A stored value the control cannot use
  (for example a malformed URL, or a rating of 42) is shown as plain text
  without a link, swatch or stars. Links do not trigger the surrounding table
  row.

#### Color

The editor accepts opaque six-digit hex (`#RRGGBB`, case-insensitive) as text
or through the native color picker. Shorthand, alpha, named colors and CSS
expressions are rejected. The display shows a swatch next to the stored text.
For API-wide enforcement add a pattern such as `^#[0-9A-Fa-f]{6}$`.

#### Email

The editor accepts a single ASCII dot-atom address (plus tags allowed) and
preserves case. Internationalized addresses, quoted local parts, display names
and recipient lists are not supported. Valid values link to the user's mail
client; nothing is sent or verified. Set
`value_schema: '{"type":"string","format":"email"}'` to validate API writes
too; the server's format check may accept a broader set of addresses.

#### URL

Only absolute HTTP/HTTPS URLs without whitespace, control characters,
backslashes or embedded credentials are accepted and linked. Links open in a
new tab without opener access or a referrer, and no destination is fetched for
a preview. Typed URLs are not rewritten.

#### Phone

Any text can be typed, including national numbers and extensions; the display
preserves it. Only international numbers starting with `+` become `tel:` links:
spaces, parentheses, periods and hyphens are removed from the dial target, and
a numeric extension after `ext.`, `ext` or `x` becomes `;ext=`. No country is
inferred and reachability is not checked.

#### Markdown

The editor has Write and Preview tabs; preview and display render CommonMark.
Raw HTML is ignored, images show their alt text without being fetched, and
links are limited to HTTP(S), `mailto:`, relative paths and fragments. The
source is stored exactly as typed, including indentation and trailing spaces;
whitespace-only input counts as unset. Record comments use the same renderer
and link policy.

#### Star rating

A whole number from 0 to 10 (`STAR_RATING_MAX`) shown as ten stars with the
number beside them, since ten stars are slow to count. The editor is changed
with clicks: a star sets that many, and the last filled star clicked again
sets 0. Because 0 is a rating, unsetting is separate: an optional rating has a
clear button, a required one has none. On the record page every click saves at
once, like other choices. The arrow keys move the rating too. For API-wide
enforcement add `value_schema: '{"type":"integer","minimum":0,"maximum":10}'`.

### Status attributes

Status is not a view component: it is configured on the attribute's
`value_schema` and applies wherever the attribute appears. See
[Status attributes](status-control.md).

See [Component Authoring](component-authoring.md) for the implementation and
verification workflow.

## Picker filter

`picker_filter: [{field, operator, value}]` on a relationship with exactly one
target blueprint is a list of record-search conditions the web picker sends as
`filters` (and the Explorer link as `attributeFilters`), together with any
`target_scope` and the typed query. The compiler checks the shape
(`picker_filter.rs`, `saved_search::filter_condition_shape_valid`);
publication checks each field, operator and value against the target's latest
published revision with `saved_search::filter_condition_value`, the check
record search applies to its filters. It is stored in `attributes.picker_filter`
and never enforced on save.

Publication skips that check while the target has no published revision, and a
solution pack may publish the owner first, so pack planning repeats it against
the pack's compiled target (`solution_packs/blueprints.rs`,
`validate_target_references`) and refuses the pack. A condition on an
`extension_type` attribute is left to publication, which knows the type the
extension resolves (when the owner is published first, only the target's
`reference_warnings` report it); a scope naming one is refused, since an
extension type is never a relationship. It adds no publication
order, so blueprints may filter each other's pickers. All three paths call
`attricat_blueprint::picker_filter_problem` and `target_scope_problem`
(`target_references.rs`), so they report a problem in the same words.

Publishing a record blueprint revision never fails for the pickers that point
at it. Instead the response lists `reference_warnings`
(`ReferenceWarning`: `blueprint_id`, `blueprint_code`, `blueprint_name`,
`attribute_code`, `setting` = `picker_filter` | `target_scope`, `message`): the
latest published revision of every record blueprint, this one included, whose
relationship to it has a picker filter or target scope that the new revision
no longer fits (`movements.rs`, `target_reference_warnings`). The blueprint
page shows them after publishing (`ReferenceWarningsAlert`).

## Label paths

A `dropdown_option` field may be a relationship path (`product.name`). The
compiler checks the first hop is a local `cardinality: one` relationship;
saving walks the rest through published revisions like `default_from`
(single-valued hops, scalar leaf), and solution packs order the targets first.
Labels are built at read time (`label_paths.rs`): one query per hop depth in
the default context, one for the leaves' previews and one authorization check
per page of labels, and a path value is shown only when the actor may read
every record on it. Values are not stored in previews, so a renamed product
needs no rewrite of the records linking to it and readers see only what they
may read. The web app uses the server's `display` for such labels.

## Unit suffixes

A number often means something only with a unit that lives on another record:
a stock line's quantity is in its unit conversion's unit, or else in its
item's base unit. A `field` block or table column on a `number` or `integer`
attribute (balances included) may list `suffix` paths; the first that has a
value the reader may see is shown after the number:

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {type: field, field: base_quantity, suffix: [item.base_unit.code]}
  table:
    type: table
    columns:
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
```

Each path uses table-column syntax: a local scalar attribute, or up to three
`cardinality: one` relationships and a scalar attribute of the linked record.
The compiler (`view_validation.rs`) checks that the list holds 1 to
`MAX_SUFFIX_PATHS` (4) distinct paths, that the field is a number, and each
path's first hop; saving walks the rest through published revisions like
label paths (single-valued hops, scalar leaf), and checks that a
relationship-path column carrying a suffix ends on a number. Solution packs
order the targets first. Invalid suffixes are `invalid_blueprint_definition`.

Suffixes are read, never stored (`suffixes.rs`): renaming a unit changes every
record that shows it. Each hop and leaf resolves in the displayed context with
fallback, and a path through a record the reader may not read has no value. A
path that is empty or unreadable falls through to the next; when none has a
value there is no suffix, and nothing fails. Reads return the value of each
path in `suffix_values`, keyed by path, and clients pick each field's first
listed path with a value:

- `GET /records/{id}/resolved-preview` returns the layout's paths for the
  requested context; the record page shows them after values and as the end
  adornment of number inputs (`ValueField`, `ScalarAttributeEditor`).
- Search items return the table columns' paths. They are walked with the
  table's relationship columns by `path_values.rs`, so a page costs one query
  per hop depth, one authorization check per depth and one leaf query in
  total, and a suffix that follows a column's path adds none.
- An incoming relationship table (`display: table`) shows the source
  blueprint's own `views.table` column suffixes: a listed number column takes
  the paths of the first source table column for the same field, whatever
  order either lists them in, from the search items' `suffix_values`. The
  incoming list's `columns` stay plain attribute codes; declare a unit on the
  source blueprint's table view, and a field that view gives no `suffix` has
  no unit in the incoming table either.
- While a record is edited, a relationship the user changes reads its paths
  from the new target through `POST /v1/records/default-values`
  (`useSuffixValues`), before anything is saved; a local path follows the
  field as typed. That endpoint returns the paths of the layouts and of the
  table columns, so the record form and an incoming table's edited or new
  rows (`IncomingEditableRow`, `NewIncomingRow`) both follow a changed unit
  conversion.


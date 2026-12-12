---
title: Views and layouts
description: Control how record pages, forms, and Explorer tables are laid out, using declarative blocks and registered components.
---

Views are part of a blueprint revision. They describe layout only: which attributes appear, in what order, grouped how. They cannot run code. The web app renders the blocks it knows and the components registered with it.

Views are optional. Without them, the web app shows attributes in declaration order, respecting [visibility tags](/reference/blueprint/#visibility-tags).

## The views a blueprint can define

| View | Where it appears |
| --- | --- |
| `dropdown_option` | The label of a record in pickers, filter pills, and search. Required for record blueprints. |
| `page_title` | The record page's browser tab title. Falls back to the `dropdown_option` label. |
| `detail` | The record page, its preview, and the create form. Fields are shown and edited in this layout. |
| `table` | The Explorer's result columns. |
| `explorer` | Explorer defaults, such as the field the **Browse by** panel lists. |
| `quick_create` | The fields of the quick-create form. See [Quick create](#quick-create). |
| `linked_create` | **New …** items in the record page's **Actions** menu that create a linked record. See [Creating linked records](#creating-linked-records). |

There is no separate edit view: records are edited in place on the detail layout. A blueprint that defines `views.edit` is rejected.

## Building a detail layout

A layout is a tree. Containers hold other blocks; leaves show a field or static content. In the web app, **Record page** in the **Views** tab of the [visual editor](/builders/blueprints/#the-visual-editor) builds this tree with forms; this section describes the YAML it writes.

| Containers | Leaves |
| --- | --- |
| `stack` (vertical), `grid` (responsive columns), `section`, `tabs`, `accordion` | `field`, `relationship_list`, `incoming_relationship_list`, `heading`, `text`, `divider` |

YAML gives you two ways to write the same tree. Block style, one key per line, is verbose but easy to diff:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: title
      - type: grid
        children:
          - type: field
            field: price
          - type: field
            field: stock_on_hand
```

Flow style, with `{ }` and `[ ]`, is compact:

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: title}
      - {type: grid, children: [{type: field, field: price}, {type: field, field: stock_on_hand}]}
```

A `grid` puts its children side by side on wide screens and stacks them in one column on phones. It has two columns unless `columns` sets from 1 to 4. A grid with three or four columns shows two on medium-width screens and all of them on large ones. Children fill the columns row by row, so five children in a three-column grid make one full row and a second row of two:

```yaml
- type: grid
  columns: 3
  children:
    - {type: field, field: length}
    - {type: field, field: width}
    - {type: field, field: height}
```

Tabs and accordions take a list of labeled groups:

```yaml
views:
  detail:
    type: tabs
    tabs:
      - label: Overview
        children:
          - {type: field, field: title}
      - label: Logistics
        children:
          - type: accordion
            sections:
              - label: Stock
                children:
                  - {type: field, field: stock_on_hand}
```

`field` accepts scalar and file attributes. `relationship_list` accepts relationship attributes. Referencing an attribute the blueprint does not have, or the wrong kind, fails validation.

The detail layout drives both display and editing. On the record page, every field the user may change is an editable control in its place in the layout; readonly fields, fields locked by the record's status, and fields managed in the default context show their value. Editable attributes the layout leaves out appear after it under **Other attributes**, so a required attribute is always reachable. The create form uses the same layout.

### Units after numbers

A number often needs a unit that another record holds. A stock line's quantity is in the unit of its unit conversion, or, without one, in its item's base unit. Add `suffix` to a `field` block on a `number` or `integer` attribute, balances included, to show that unit after the value:

```yaml
views:
  detail:
    type: stack
    children:
      - {type: field, field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {type: field, field: base_quantity, suffix: [item.base_unit.code]}
```

`suffix` lists one to four paths in the same syntax as table columns: a scalar attribute of the record, or up to three relationships with `cardinality: one` followed by a scalar attribute of the linked record. The first path that has a value is shown: after the value on the record page, at the end of the number input while editing, and after each value in a table column with its own `suffix` (see [Explorer table](#explorer-table)).

- The unit is read whenever the record is shown, never stored, so renaming a unit changes every record that shows it.
- Each relationship and the unit are read in the context the record is shown in, falling back to parent contexts like other values.
- A reader sees a unit only if they may read every record on its path. A path that is empty or that they may not read falls through to the next one; when none has a value, the number is shown without a unit.
- When you change a relationship a path starts with, such as the unit conversion, the form shows the new unit before you save.

Saving checks each path against the published blueprints it reaches.

## Record heading

To give the detail page a proper title, wrap fields in a `stack` with the `attricat.record_heading` component. Its first child must be a scalar field and becomes the page heading. Later children, text or scalar fields, form the subtitle.

```yaml
views:
  detail:
    type: stack
    children:
      - type: stack
        component: {id: attricat.record_heading, version: 1}
        children:
          - {type: field, field: title}
          - {type: field, field: sku}
```

If the title field is empty, the record ID is shown. The heading is removed from the page body so it does not appear twice. The heading only displays values, so its editable fields are offered as editors first, above the rest of the layout.

## Showing what links here

`incoming_relationship_list` shows records that point at the current one, such as the products in a category. It is a link that opens the Explorer in a new tab, filtered to those records. The Explorer searches one blueprint at a time, so a list with several `relationships` shows one link per entry, named after its source blueprint.

```yaml
- type: incoming_relationship_list
  label: Products in this category
  page_size: 10
  relationships:
    - {source_blueprint: product, field: categories}
```

`page_size` is required, but the link does not use it.

People who can create records also get **New** with the source blueprint's name next to each link. Its form opens with `field` already set to the current record. The button is left out when such a record can't start out linked here:

- the source blueprint has nothing to fill in, such as a stock level that receipts create;
- its records are [part of another record](/reference/blueprint/#owned-records), such as a receipt's lines, which are added in the receipt's lines table;
- `field` is set by a [movement](/reference/blueprint/#balances-and-movements), such as a receipt line's stock item, or is otherwise read-only.

To leave out the rest, add `create: false` to one of its `relationships`, or to the list for all of them. Only `display: links` has **New** buttons, so a table cannot set `create: false`:

```yaml
- type: incoming_relationship_list
  label: Movements
  page_size: 10
  relationships:
    - {source_blueprint: receipt_line, field: stock_item, create: false}
    - {source_blueprint: stock_note, field: stock_item}
```

To list and edit records that are part of this one, such as an order's lines, place its [`owned_records`](/reference/blueprint/#owned-records) attribute in a `field` block instead. It shows as an editable table, also on the create form; see [Order lines](/reference/blueprint/#order-lines). With `display: table` and `editable: true`, an `incoming_relationship_list` gives the same table for links that are not ownership. Other incoming lists are left out of the create form, since nothing links to a record before it is saved.

## Quick create

The quick-create form asks only for what a new record needs. `quick_create` lists its fields in order:

```yaml
views:
  quick_create:
    type: quick_create
    fields: [name, email, company]
```

List attributes people set, relationships included. The form always adds the attributes the `record_schema` requires, so you cannot leave one out by mistake. Without the view, the form shows the required attributes, then the `dropdown_option` label's own fields, then the full detail layout. If a value duplicates a [unique key](/reference/blueprint/#unique-keys), saving says so and offers the existing record instead. See [`quick_create`](/reference/blueprint/#quick_create) for the rules.

## Creating linked records

`linked_create` adds items to the record page's **Actions** menu that create a record already linked to the current one, such as a new contact from a company's page:

```yaml
# on the company blueprint
views:
  linked_create:
    type: linked_create
    actions:
      - {source_blueprint: contact, field: company}
```

The action is labelled **New** with the contact blueprint's name, and its form opens with `company` set to the company. `field` must be a relationship of the source blueprint that targets this one, and one a new record's form takes: not set by a movement or otherwise read-only. An action for records that are part of another record, such as an order's lines, is not shown, since they are added on their owner. Neither is one that an `incoming_relationship_list` in the detail layout already offers as its own **New** button. To offer the action next to the records it creates, use such a list instead. See [`linked_create`](/reference/blueprint/#linked_create).

## Hierarchies

`attricat.relationship_hierarchy` shows ancestor chains as breadcrumbs, resolved in the selected context.

On a self-referencing relationship, such as `category.parent`, it shows the current record's own ancestry:

```yaml
- type: relationship_list
  field: parent
  component: {id: attricat.relationship_hierarchy, version: 1}
```

On a relationship to another blueprint, set `parent_field` to the target's self-referencing field. On a product, this shows the full path of every linked category, such as *Apparel › Shirts › Linen*:

```yaml
- type: relationship_list
  field: categories
  component:
    id: attricat.relationship_hierarchy
    version: 1
    props: {parent_field: parent}
```

## Explorer table

```yaml
views:
  table:
    type: table
    columns:
      - {field: title, label: Product}
      - {field: family.product_type.name, label: Product type}
```

A column is a local scalar attribute, a local relationship, or a path through up to three relationships that ends in a scalar attribute. A relationship column lists the labels of the records the row links to, up to five, whichever of the relationship's target blueprints they belong to; it can't be sorted. Each hop is resolved with the linked record's own blueprint revision. If an older linked record does not have the attribute, the cell is empty. A many-valued path can show several values in one cell.

A path can pass through a relationship to several blueprints. Say a stock record's `item` is either a product or a material. The column `item.unit` is valid if at least one of them has `unit` and every blueprint that has it declares the same value type. Declaring shared attributes once in a mixin keeps them alike. A row whose item lacks the attribute has an empty cell, and sorts after the rows with a value. A blueprint can't be saved if its path meets the same attribute with different value types.

Columns can be sorted when they resolve to a scalar and every relationship in the path has `cardinality: one`.

### Links to related records

Add `link: true` to a relationship column or a relationship path to make its values links. Each label in a relationship column opens the record it names, and each value of a path opens the record it was read from. In `category.name`, that is the category:

```yaml
views:
  table:
    type: table
    columns:
      - {field: title, label: Product}
      - {field: category.name, label: Category, link: true}
```

`link` is not allowed on a local scalar or file column, which has no other record to open, or together with a `renderer`.

### Units in table columns

A `number` or `integer` column can take a `suffix` too, with the same paths as a [field](#units-after-numbers). Each value in the column is followed by the first path's value:

```yaml
views:
  table:
    type: table
    columns:
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
```

A relationship-path column with a `suffix`, such as `item.weight`, must end on a number.

An editable table of lines on another record's page, an `owned_records` field or an `incoming_relationship_list` with `display: table`, takes its units from here too: each number column shows the unit this table view declares for the same field, in any column order, so declare units on the line blueprint's `views.table`, not on the list. The unit sits at the end of the cell's input while you edit, and when you change a line's unit conversion it follows the new conversion before the line is saved. A field this table view gives no `suffix` has no unit in those tables.

### Image thumbnails

`attricat.table_image` shows a thumbnail for a single-image attribute. The attribute must have `value_type: file`, `cardinality: one` (the default), and `image_only: true`. A column for such an attribute shows the thumbnail even without a `renderer`; naming it keeps the choice explicit. Other file columns show how many files a record has.

```yaml
views:
  table:
    type: table
    columns:
      - field: main_photo
        label: Image
        renderer: {id: attricat.table_image, version: 1}
```

### Extension cell renderers

An enabled extension can declare table cells, such as an amount with a fixed number of decimals and a unit. Reference one by ID and version, and pass its options in `props`:

```yaml
views:
  table:
    type: table
    columns:
      - field: price
        renderer:
          id: example.amount
          version: 1
          props: {precision: 2, unit: USD}
```

The cell must be declared by an enabled extension for the column's value type, and each prop must match the type and bounds it declares. Attricat draws the cell itself; see [Table cells](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/manifest.md#table-cells).

### Extension attribute editors

On the record page, a field in the `detail` view can use an input control from an enabled extension instead of the default one, such as a formula input that suggests attribute names. Name the editor by ID and version, and pass its options in `props`:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: discount_formula
        editor: {extension_id: acme.formulas, id: formula, version: 1, props: {rows: 2}}
```

The editor must be declared by an enabled extension for the field's value type, and each prop must match the type and bounds it declares. The field keeps its label, help, validation and saving: it still saves when you leave it or press Enter, and Escape restores the saved value. While the extension is disabled or not working, the field shows its default control. Editors apply only on the record page, never in Explorer tables.

## Explorer browse panel

The **Browse by** panel beside the Explorer results lists the targets of one relationship. A blueprint with its own [hierarchy](#hierarchies) lists its own tree instead, under the blueprint's name. By default the panel opens for that tree, or else for the first relationship whose target blueprint has a hierarchy. To choose the field, name it in `views.explorer`:

```yaml
views:
  explorer:
    type: explorer
    browse_by: brand
```

The field must be a relationship with a single target blueprint. A field whose target has no hierarchy is listed flat. Set `browse_by: false` to keep the panel closed until someone opens it. People can still pick another field or hide the panel; their choice takes precedence in their browser.

To browse by a blueprint that is a few relationships away, name a path of up to three relationships, separated by dots. On a vehicle linked to a model, which is linked to a brand, this lists brands and counts each brand's vehicles:

```yaml
views:
  explorer:
    type: explorer
    browse_by: model.brand
```

Every relationship on a path must have a single target blueprint and `cardinality: one`. When the last target has a hierarchy, the panel shows its tree. The panel's **Browse by** list also offers such paths after the direct relationships, labelled like "Model → Brand".

## Hide a blueprint from the Explorer

Some blueprints only make sense inside another record, such as order lines that people edit in their order's table. To keep one out of the Explorer's blueprint list, set `listed: false` in `views.explorer`:

```yaml
views:
  explorer:
    type: explorer
    listed: false
```

The blueprint then no longer appears in the Explorer's blueprint list, in the **All blueprints** overview until someone types a search query, or in the blueprint choice of a new record form. Its records are still reachable everywhere else:

- **Show all blueprints** at the end of the Explorer's list reveals unlisted blueprints for the rest of the visit;
- a search query under **All blueprints** still returns their records;
- links, saved searches, relationship fields, the record page, the API, the CLI and the agent work as before.

`listed: false` is not access control: who can read and change the records is still decided by [permissions](/reference/permissions/).

## Field controls

A `string` attribute is plain text by default, and an `integer` attribute a number. To show a string as a color, email address, URL, phone number, or Markdown, or an integer as a star rating, name a display component on its detail field (or table column). Where the field is editable, the web app uses the input that goes with that display component:

```yaml
views:
  detail:
    type: stack
    children:
      - type: field
        field: website
        component: {id: attricat.url_display, version: 1}
      - type: field
        field: description
        component: {id: attricat.markdown_display, version: 1}
  table:
    type: table
    columns:
      - field: website
        renderer: {id: attricat.url_display, version: 1}
```

| Control | Components | Behavior |
| --- | --- | --- |
| Color | `attricat.color_display` | Six-digit hex (`#RRGGBB`), chosen with a color picker; the edit button beside it opens a field for typing an exact value. Shown as a swatch next to the text, which copies the value when clicked. |
| Email | `attricat.email_display` | One plain ASCII address, such as `name+tag@example.com`. Shown as a `mailto:` link. |
| URL | `attricat.url_display` | Absolute `http://` or `https://` URLs only. Links open in a new tab. |
| Phone | `attricat.phone_display` | Stored as typed. Numbers starting with `+` and a country code become `tel:` links; extensions can use `ext.` or `x`. |
| Markdown | `attricat.markdown_display` | CommonMark with **Write** and **Preview** tabs. On the record page a set value shows formatted until you choose to edit it. Raw HTML is ignored, images show their alt text, and links are limited to HTTP(S), `mailto:`, relative paths, and fragments. Text is stored exactly as typed, including whitespace. Not available for table columns. |
| Star rating | `attricat.star_rating_display` | For `integer` attributes: a whole number from 0 to 10, shown as ten stars with the number beside them. Click a star to set that many; click the last filled star again for 0. An optional rating has a button that clears it. |

Values that do not fit the control, such as older data, are still shown, as plain text without a link, swatch, or stars. Fields without a component use the standard editor for their value type.

The edit controls validate only in the web app. To reject bad values from the API, CLI, and imports too, add a `value_schema` or `record_schema`; see [Validation](/builders/validation/).

## Components

`field`, `relationship_list`, `incoming_relationship_list`, `stack`, and `table` blocks can name a component with `component: {id, version, props}`; a `grid`, `section`, `tabs`, `accordion`, `heading`, `text`, or `divider` block that names one is rejected. The ID and version must match a registered component, the component must support the block and value type, and `props` may contain only the options it declares. The built-in components are listed in the [blueprint reference](/reference/blueprint/#component-references).

## Extensions on records and in the Explorer

Record tabs, record actions, form assists and Explorer actions from extensions appear only on blueprints that list them. List them under `extensions` in `detail` (record pages and the record form) or `table` (Explorer row, selection and toolbar actions), in the order you want them:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/recalculate, acme.invoicing/issue-invoice, acme.stock/history]
  table:
    type: table
    extensions: [acme.stock/recalculate-selected]
```

- Each entry is `<extension-id>/<contribution-id>`, at most 32 per view. The extension's documentation names its contributions and which view each belongs to.
- Without `children` or `columns`, the view keeps the default record layout or Explorer columns and only places extensions.
- The order decides which record actions show before **More**, and the order of tabs and form assists.
- Entries for extensions that aren't installed or enabled are ignored until they are, so you can list an extension before installing it. The definition editor warns about an entry that belongs to the other view.
- The list belongs to the blueprint revision. Records follow the revision they are on, and Attricat refuses an extension's action for records whose revision doesn't list it.

The record tabs extensions add share one **Extensions** tab on the record page, with a subtab for each. `record_tabs` on the `detail` view can make an extension's tab the record's main view:

```yaml
views:
  detail:
    type: stack
    extensions: [acme.stock/history, acme.pricing/prices]
    record_tabs:
      default: acme.stock/history
      label: Stock
      data: hidden
```

- `default` names one of the view's `extensions`. The extensions tab comes first and the record page opens on this subtab, unless a link asks for another tab.
- `label` renames the extensions tab. It can use lexicon references.
- `data: hidden` leaves out the **Data** tab, and with it editing on the record page; the extension's tab can offer editing instead. The context picker and record actions stay above the tabs. It requires `default`.
- While the `default` tab isn't available, for example because its extension isn't enabled, the record page opens on its data as usual, even with `data: hidden`.

# Component Authoring

View components connect declarative blueprint views to web renderers.
They are platform components: blueprint definitions select a component by ID and
version, but never execute arbitrary frontend code.

## Files

Every component has a TypeScript definition that owns its ID, version,
applicability metadata, and any renderer or editor it implements. The central
`apps/web/src/features/views/components/registry.ts` imports each
definition and exposes the runtime lookup map.

Layout, relationship and table components have one module each in
`views/components`. The field controls (color, email, URL, phone, Markdown,
star rating) share `apps/web/src/features/views/controls`:

| File | Contents |
| --- | --- |
| `color.ts`, `email.ts`, `phone.ts`, `url.ts`, `starRating.ts` | Pure value policies (parsing, link targets, limits) and form validators. |
| `colorControl.tsx`, `linkControls.tsx`, `markdownControl.tsx`, `starRatingControl.tsx` | Each control's editor and value renderer. `linkControls.tsx` holds email, URL and phone. |
| `TextControl.tsx` | `TextControlEditor` (single-line input) and `LinkedTextValue` (text that links when its policy allows), which the link controls build on. |
| `definitions.ts` | The registered display/edit definitions, built with `controlDisplay` and `controlEdit`. |
| `statusControl.tsx`, `choiceControls.tsx` | Editors and displays selected by the attribute, not by a component: status, `enum` choices and yes/no. |

A new control needs a policy module, a control module with its editor and
renderer, and two `definitions.ts` entries: `controlDisplay(valueType, id,
editComponentId, renderer)` names its edit counterpart, and
`controlEdit(valueType, id, editor, behavior)` carries the form behavior.
`stringDisplay` and `stringEdit` are the two with `string` filled in. To offer
the control in the Views tab, add it to `fieldDisplays` in
`features/visual-editor/layoutBlocks.ts` under the field kind it applies to,
with a label under `blueprintVisual.layout.displays` in both locales.

The Rust blueprint compiler uses `contracts/view-components.json` to validate
blueprint references before they reach the client. The TypeScript registry is
the frontend implementation source; the JSON file is its shared validation
contract.

Persisted value constraints do not belong to view components. Blueprints own
attribute and record JSON Schemas, which Rust enforces before values are stored.
See [JSON Schema Validation](json-schema-validation.md) for that contract.

## Add A Component

1. Create a component module under
   `apps/web/src/features/views/components` (or add a field control
   to `views/controls`, as above).
2. Export a definition that `satisfies ViewComponentDefinition`.
3. Add that definition to `viewComponents` in `registry.ts` (field controls
   are registered through `fieldControlComponents`).
4. Add equivalent metadata to `contracts/view-components.json` in the same
   order.
5. Add the component reference to a blueprint view where it is applicable.

For example, a scalar field display component can delegate to a React value
renderer:

```tsx
import { AttributeValue } from "./values/AttributeValue";
import type { ViewComponentDefinition } from "./componentTypes";

export const priceDisplayComponent = {
  id: "attricat.price_display",
  version: 1,
  capabilities: ["display"],
  placements: ["field"],
  value_types: ["number"],
  allowed_props: [],
  valueRenderer: AttributeValue,
} satisfies ViewComponentDefinition;
```

Use lowercase dotted IDs whose dot-delimited segments are lowercase,
underscore-separated words. A component ID and version uniquely identify the
implementation, so increment the version when making an incompatible change.

## Metadata

`capabilities` limits a component to display views (`detail`, `table`) or
to the deprecated `edit` view, which the UI ignores. Blueprints place display
components; an editable field on the record page or create form uses the
display component's `editComponentId` counterpart, so a display component that
should edit with a custom control must name one. `placements`
selects the supported view block type: `field`, `relationship_list`,
`incoming_relationship_list`, `table`, or `stack`. `value_types` limits the attribute types for data placements.

The compiler enforces capabilities, placements, and value types against the
component reference. When `props` is an object, it also rejects keys outside `allowed_props`.
Non-object JSON props are currently accepted but receive no key validation; use
an object for forward-compatible props. Do not add props
to `allowed_props` until the applicable renderer consumes them: component props
are currently validated but are not passed to frontend renderers.

`value_types` describes renderer applicability, not data integrity. A renderer
must tolerate valid values for its declared attribute type; it cannot make a
stored value valid or invalid.

## Renderers

`valueRenderer` is used for `field` and `relationship_list` display nodes, for
table column `renderer` references in Explorer, and in the blueprint preview
sandbox. It receives the attribute definition and resolved value; a table cell
may receive an array when a column projects several values:

```ts
type ValueRenderer = ComponentType<{
  attribute: Attribute;
  value: unknown;
}>;
```

Table renderers receive the search projection rather than a fetched record:
`attricat.table_image@1`, for example, renders the file metadata hydrated into
the projection for a direct image-only single-file attribute. Use
`NotSetValue` for absent values and `EachValue` when a column can project
several values.

`headingRenderer` is reserved for a stack component that renders the record
page heading. It receives attributes, resolved values, the record ID, and the
detail view.

## Editors

On the record page, `RecordInlineFields` hosts each editor in an
`InlineFieldEditor` and saves it through `useRecordFieldSaves`; the create and
migration forms keep their state in `RecordForm`. An edit component may supply
a `valueEditor` that receives `ValueEditorProps` (attribute, string value,
disabled, required, error, helper text and `onChange`). The value is the
field's text whatever the attribute's type: an integer control reads and
reports `"7"`, and the form converts it when saving. A change made without
typing, such as a click on a star or a picked color, saves at once on the
record page; typing saves when focus leaves the field.

`ScalarAttributeEditor` (`features/records/components`) picks the editor for
a scalar attribute on the record page, in the record form and in the blueprint
preview sandbox: a status annotation first, then the paired `valueEditor` when it
supports the attribute's value type (`resolveValueEditor`), then the built-in
input for the type, as for `attricat.field_edit`.

Two optional fields add form behavior:

- `validateValue(value)` returns a message for an invalid string. The record
  page runs it before saving the field, and the create form on Save after the
  required check; editors can show the same message while typing. It is a
  web-app check only, never a persisted constraint.
- `preservesWhitespace: true` saves the edited string verbatim instead of
  trimming it (used by Markdown).
- `editsOnRequest: true` shows a set value on the record page with the
  paired display component's `valueRenderer` and an edit button, and opens
  the editor only when asked (used by Markdown). The editor closes again when
  focus leaves it or on Escape, and stays open while the value is blank,
  invalid or not saved.

Statuses are not components: `x-attricat-status` in the attribute's
`value_schema` selects the status editor and display for that attribute
everywhere. See [Status attributes](status-control.md).

## Verify

`registry.test.ts` compares registry metadata with
`contracts/view-components.json`. Run it after changing either side:

```sh
pnpm --dir apps/web test -- src/features/views/components/registry.test.ts
cargo test -p attricat-blueprint
```

Run `pnpm --dir apps/web typecheck` as well when adding or
changing renderer types.

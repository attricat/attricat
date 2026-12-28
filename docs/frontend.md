# Frontend Conventions

These conventions apply to `apps/web`. Follow the upstream
[Attricat design style guide](https://github.com/attricat/design/blob/main/STYLE.md)
and the [pinned token and asset snapshot](../apps/web/design/README.md)
for visual changes. The app theme adapts those tokens to its version of MUI;
do not duplicate raw colors or dimensions in feature components. Check both
light and dark modes.

## TypeScript

- Prefer arrow functions for TypeScript functions; route declarations may use a named function when it improves stack traces or route readability.
- Use semicolons and two-space indentation.
- Keep feature code under `src/features/<feature>`.
- Prefer relative imports within and between features; no path aliases are configured.
- Do not repeat magic values. Name a domain string or number once (a `const`
  object such as `viewBlockTypes`, or a constant next to its feature) and use
  that name; this includes API codes, statuses, limits and durations.
- Name non-component TypeScript files in camelCase (for example, `queryKeys.ts` and `latestRevisions.test.ts`); name React component files in PascalCase (for example, `RecordForm.tsx`). Keep file-based route filenames aligned with their URL segments, including kebab-case where appropriate, and retain tooling-required filenames such as `vite-env.d.ts`.

## Feature dependencies

Keep shared attribute interpretation in `src/domain/attributes`, independent of
React, YAML and feature code. Normalize the record response or definition at
its feature boundary, then call the same `fieldKind` classifier. Record rows
must not import the visual editor to display a field.

`pnpm --dir apps/web lint` runs `scripts/check-boundaries.mjs`. It checks
static imports, re-exports and literal dynamic imports, including types, for
direct dependencies between features. When you break a two-way dependency,
remove the resolved pair from the script. Prefer extracting the shared concept
or passing a callback to introducing a new pair. This is not a module cycle
detector.

## Data Fetching

- Keep API request functions in each feature's `api.ts` and their Zod request/response schemas in that feature's `schemas.ts`.
- Route browser API calls through `src/api/request.ts`: use `request` for Zod-validated JSON, `requestNoContent` for successful empty responses, and `requestText` only for deliberately non-JSON or bounded extension responses. Do not call `fetch` or `apiFetch` from feature API clients.
- Preserve endpoint-specific semantics by handling `ApiRequestError` at the feature boundary (for example, an unauthenticated session may map HTTP 401 to `null`); all other API failures must retain the shared structured error.
- Define TanStack Query key factories in a feature-local `queryKeys.ts` file.
- Use those factories for every `queryKey` and invalidation so equivalent requests share the same cache entry and invalidation can reuse the same key definitions. Define a root key when a feature needs to invalidate all variants of a resource.

## Extension UI

- Extension code never runs in Attricat's document. Frame UI runs in a
  sandboxed frame (`ExtensionFrame`); native UI runs in a Worker and is drawn
  by `NativeUi` from validated UI kit elements. Mount either through
  `ExtensionUi`, which picks by the contribution's `rendering`.
- Draw UI kit elements only through `native/adapterMap.ts`: each adapter is a
  thin wrapper over existing Attricat components that maps the element's
  enums to theme tokens. Never forward extension-supplied styles, HTML, URLs
  other than `https:` or in-app paths, or props the UI kit does not declare.
- Change the UI kit only in `scripts/ui-kit/definition.ts`, then run
  `UPDATE_CONTRACTS=1 pnpm vitest run uiKitContract`; never edit the generated
  files or a released snapshot. Check new or changed adapters in the UI kit
  gallery (`/manage/extensions/ui-kit`, development builds) in both color
  modes and both languages.

## Client State

- Use Zustand for client-only state shared across independent components or updated outside React (for example, toast notifications and Inspector timings). Keep stores feature-local unless the state is truly app-wide, and subscribe to the smallest slice needed.
- Keep server state in TanStack Query, navigable search/filter state in the router URL, fields submitted with an explicit Save button in TanStack Form, and component-scoped UI state in React. Do not move these into a global store just to avoid passing a prop or using a small context.
- Bound and sanitize data before writing it to a shared store; do not store sensitive API responses in diagnostic state.
- Keep unsaved values of editors with an explicit Save button across refreshes with `src/features/drafts/useEditorDraft` and its `DraftRestoreDialog`. Drafts live in tab-scoped session storage keyed by workspace, user, editor, and resource/version/context; they are only applied when the user chooses **Restore draft**, and are cleared after a confirmed save or discard. Never pass passwords, tokens, secrets, or file inputs to a draft. The record page saves each field as it is committed and does not use drafts.

## Cross-tab relationship picking

A relationship field (`RelationshipAutocomplete`) opens the Explorer in
picker mode (`/explore?blueprint=&locked=true&relationshipPicker=&relationshipPickerMode=one|many`)
from **Advanced selection…**; the Explorer's own relationship filter picker
also opens record previews (`/records/{id}?relationshipPicker=`). Each field
or picker has one random token. The other tab posts
`attricat.relationship-picker.select` (one `recordId`) or
`attricat.relationship-picker.select-many` (`recordIds`, at most
`MAX_RELATIONSHIP_PICKER_SELECTION`, and their `labels`) to `window.opener`
and closes; `useRecentlyPreviewedRecords` accepts only same-origin messages
with the field's token and UUID IDs. A field takes them as its value, adding
to a field of several records; the filter picker adds them to its draft. Links
that open these tabs need `rel="opener"`, and `window.open` must not pass
`noopener`.
The picker parameters are route-only (`explorerRouteSearchSchema`) and never
reach saved views. In picker mode the Explorer starts and stays in selection
mode (one record for `one`), hides selection and row actions, and shows
`RelationshipPickerSelectionBar`. `AppLayout` leaves out the side navigation
whenever the URL carries `relationshipPicker`, so every page of a picker tab
stays a picker. The server still validates every
relationship write.

The picker tab's selection is kept in its session storage, keyed by the token
(`relationshipPickerStorage`), so it survives creating a record: the Explorer's
**Create** passes `relationshipPicker`, `relationshipPickerMode` and `values`
(the plain relationship facets, such as a target scope) to `/records/new`,
which starts the form from `values`, remembers each created record for the
token and goes back to the Explorer. The Explorer adds the created records to
the selection and forgets them only once added.

## Components

- Keep route files thin and compose feature page components from
  `src/features`.
- Keep one route-level page component per feature module. Extract independent
  pages and substantial page sections into descriptive sibling modules rather
  than growing a multi-route page file.
- Use TanStack Form for forms with an explicit Save button (for example, record create and migration): submitted field values, validation, reset behavior, and submission handling. The record page instead saves fields individually: `InlineFieldEditor` (`src/features/records/components`) keeps a field's typing local and commits it on blur, Enter, or an immediate choice, and `useRecordFieldSaves` (`src/features/records`) queues each committed field as its own save, keeps rejected changes to resend with the next one, and detects concurrent edits. Reserve React state for non-form UI state such as dialogs, notices, and upload progress. Use Material UI for interface components.
- A form the user opened to fill in focuses its first field that can change. Pass `useInitialFocus` from `src/components/initialFocus.ts` as the form's `ref`, with `null` while it loads or a new key when other fields replace the old ones. Dialogs get this from the theme; a dialog that should start elsewhere focuses that field in its own `slotProps.transition.onEntered`. Leave out forms that sit beside other content, such as a settings section or the record page.
- Keep a long form's actions in `FormActionBar` (`src/components`), placed last inside the form's surface, with a status that says what still blocks saving. Leave Save enabled: an invalid submit shows `FormErrorSummary` above the fields and focuses the first field with an error. Record views open the tab or accordion that holds a field when it is requested through `FieldRevealContext` (`src/features/views/fieldReveal.ts`). Mark a field the user changed before Save with the `action.changed` bar, as `RecordFieldRow` does for `RecordForm`, and count the changed fields beside the actions; fields that save on their own show their save state instead.
- Validate API payloads with Zod before using them in the UI.
- Do not scatter magic values through components or feature clients. Name domain values, repeated UI values, limits, storage keys, query parameters, and API literals as feature-local constants; keep a one-off literal inline only when its meaning is obvious at the use site. Promote cross-feature concepts to a shared, descriptive module rather than duplicating them.
- For imperative integrations that retain a callback (for example Monaco commands or browser event listeners), do not capture render-time values that can change. Re-register and dispose the callback when dependencies change, or read current values through refs.
- Reuse the shared building blocks in `src/components` instead of restyling MUI primitives: `LoadingState` says what is loading in a section, and `LoadingSpinner` holds the place of content about to appear; `StatusChip` shows a status with its colour and icon, and `EnabledChip` whether something runs; `ActionMenuItem` is one item of an action menu; `SearchField` narrows a list; `LabeledIconButton` is an icon button named by its tooltip, and `CloseIconButton` closes a panel; `SectionPaper` is the surface of a page section; `CopyIconButton` copies a value; `DetailList` and `Detail` lay out labelled values; `RouterTab` and the other `RouterLink.tsx` exports are MUI components that navigate; `formatBytes` formats a file size, and `downloadUrl` saves a file. Bold text uses `fontWeight: 'fontWeightBold'`, which the theme maps to the design system's label weight, and small text uses a typography variant rather than a raw `fontSize`.
- A disabled or readonly field must disable every mutation path, including inline chip removal, keyboard shortcuts, and auxiliary actions.
- Follow the WAI-ARIA tabs pattern: each `Tab` needs a stable `id` and matching `aria-controls`; the active content needs `role="tabpanel"`, a matching `id`, and `aria-labelledby`. Use `useTabAccessibility` from `src/components` for these props, or generate IDs from stable indices or `useId`, never user-provided labels.
- Blueprint responses can include JSON Schema contracts. Use the feature-local
  Ajv helper for immediate form feedback, but treat server-side `422` schema
  validation as authoritative.

## Record fields

A record's fields look the same wherever they are read or edited: on the record page, in the forms saved with Save (create, quick create and migration), and in the blueprint editor's sandbox, which previews the record page. `RecordFieldRow` (`src/features/records/components`) lays out each of them, and `ValueField` uses it for every field `RecordView` shows, edited or not, so a record also reads alike where nothing is edited: the record page of someone who cannot edit it, a linked record's preview, and the sandbox's other views.

- **Label beside value.** A row puts the label in a fixed column (`SIDE_LABEL_COLUMN`) beside the value, so values line up down the page and across a layout's columns, and stacks them where the row is narrower than `SIDE_LABEL_MIN_FIELD_WIDTH`. Beside its label, every value starts as far down as an input's text, so a label lines up with its value's first line whatever the editor is; stacked under its label, a shown value needs no room above it. Rows sit `VIEW_FIELD_ROW_SPACING` apart; floating labels no longer need room.
- **One label, one name.** The row draws the label; the editor keeps its own label for assistive technology but visually hidden, and the row's label is `aria-hidden`, so a field is announced once. A read-only row has no editor, so its label names it.
- **Type icon opens the details.** The field's kind icon (`attributeKindIcon`, the visual editor's icons) leads its label and opens the field's details: code, type, value source and findings. A field with findings shows the alert icon in their colour instead. The details are always available, so the record page has no switch for them; the blueprint preview's own toggle can still hide them to show the page as a user sees it.
- **Quiet on the record page.** The record page is read more than written, so its inputs (`quiet`) show no outline or dropdown arrow at rest and read as label and value. Pointing at a field, focusing it, an error, or an empty value brings the theme's control back, so every field stays one click or Tab away from editing and an empty one still shows where to type. Forms saved with Save are for writing and keep their outlines. This extends the design system's form guidance and should be proposed upstream before other screens adopt it.
- **Hints while writing.** On the record page a field's hints show only while it has focus; pointing at it leaves the page still. A hint folds away a moment after focus leaves, since folding at once moves what the pointer is pressing, such as the next field or a button, and the click misses it. Forms saved with Save show their hints throughout. Errors, and a status such as where an inherited value comes from (marked with `fieldStatusAttribute`), always show.
- **Values that open something.** On the record page a website, email address or phone number shows as a link until the user edits it (`editsOnRequest`): the link opens it, a click anywhere else in the field opens the editor, and its edit button is the way in from the keyboard. A Markdown value shows formatted the same way. In other fields such values are coloured like links until focused.
- **Changes before Save.** In a form saved with Save, the row carries the `action.changed` bar at its leading edge.
- **Continuous inputs commit once.** An editor that reports every movement, such as the colour picker, previews it locally and changes the field once a value is picked; on the record page each change is a save.
- **Details hold what is not needed to type.** The details popover also links a field's code to the blueprint that declares it (`FieldDiagnostics.blueprint`), and lists a file field's accepted types, size and count (`fileAttributeHint`) and that its uploads save at once. A file editor's own hint says only why files cannot upload yet.
- **Files and images.** An image's removal sits on its thumbnail's corner (`renderCornerAction`) and in its preview's **Actions** menu (`renderPreviewActions`); the preview closes from its title row. Notes extensions give about a file (`FileNotes`) are behind a ⋯ button among its actions, not printed under every thumbnail.
- **The blueprint sandbox is the record page.** The preview's **Edit** tab lays the sample record out as the record page does, so the detail view has no tab of its own. A click in a value edits the sample; a click on a label shows the field in the definition and selects it, and a second click deselects it, in the visual editor too (`DefinitionDeselectContext`). Pointing at a label colours it, and does not tint the field.
- **Not rows.** The duplicate dialog asks for a few required values in a dialog, and owned records are edited in table cells; both keep their controls' own labels.

## Adding Pages

- Add the route file under `src/routes` and keep it thin: it renders one page
  component from `src/features/<feature>`.
- Wrap the page in `PageContainer` (or `SettingsPage` for narrow settings
  layouts) and open it with `PageHeader` from `src/components/PageHeader.tsx`.
  Do not hand-roll a page title with `Typography`.
- Every page title is prefixed with the icon of the system concept it presents.
  Pass that icon to `PageHeader` as `icon`, imported from
  `src/components/systemIcons.ts`. TypeScript rejects a `title` without an
  `icon`. Use the same icon the navigation uses for that section, and keep
  child pages on their section's icon (for example, the blueprint list,
  detail, and editor pages all use `BlueprintIcon`). Pages that present a
  different concept use that concept's icon (for example, creating a personal
  API token uses `PersonalTokenIcon` inside Profile).
- A title about one blueprint's records, such as the Explorer with a blueprint
  selected or a record's heading, also passes `blueprint`. Its `BlueprintTile`
  then replaces the icon, as on shortcuts.
- If the page presents a concept with no registry export yet, add a semantic
  export to `systemIcons.ts` first (see [Icons](#icons)) rather than importing
  a Lucide icon directly.
- A heading rendered outside `PageHeader`, such as a record heading built from
  a view definition, uses `PageTitle` from `src/components/PageTitle.tsx` so
  its icon, colour, and sizing match every other page.
- A header that shows only an `eyebrow` and no title does not take an icon.
- Add a management section to `src/components/navigation.ts` with the same
  registry icon so the side navigation and management dashboard card match
  the page header.

## Wording

- In user-facing text, call a catalog item a **record**, never an "record".
  This covers both locale files, page titles, accessible names, tooltips,
  toasts, and prose sent to agents. In Polish use **rekord** (masculine), and
  make adjectives, pronouns, verbs, and plural forms agree with it, for
  example "Usunąć ten rekord?", "Wybrano {{count}} rekordów".
- Keep "record" in code: identifiers, translation keys, routes, API fields,
  and agent tool names such as `get_record` and `record_id` that agent prose
  refers to.
- When a test or Playwright spec looks up text, use the record wording.
- Render every label a blueprint author writes through `lexiconText` from
  `src/features/lexicon/lexicon.ts`: blueprint and reusable attribute names,
  attribute names (via `attributeLabel`), tab, accordion, column and incoming
  relationship labels, and status option labels (via the `status.ts`
  helpers). This includes select options, page titles, tooltips, and
  accessible names. Codes are identifiers and stay untranslated.
  `lexiconCountNoun` needs the raw name, so pass it unresolved.

## API errors

Show an API failure by its `code`, not its `message`:

- Render a failed query or mutation with `errorMessage()` from
  `src/api/errors`. It translates `apiErrors.<code>` in the active language,
  interpolating the error's scalar `details` and, for generic codes such as
  `invalid_input`, the server's `{{message}}`.
- Never render `ApiRequestError.message` directly; ESLint rejects
  `<query>.error.message`. The message is English, meant for the CLI and
  agents, and is only the fallback for a code without a translation.
- A new backend error code ships with translations in both `en.json` and
  `pl.json`; `src/api/errors.test.ts` checks them against
  `contracts/api-error-codes.json`.

## Timestamps

- The API stores and returns instants in UTC. Render every instant through `src/time`: `<Timestamp value={iso} />` in JSX, or `useInstantFormat()` where only a string fits (for example a tooltip title or accessible label). Do not call `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString`, or `Intl.DateTimeFormat` elsewhere; ESLint rejects them outside `src/time`.
- Instants are shown in the user's preferred zone (`time_zone` on the session, set on the Profile page) and fall back to the browser zone when it is unset. A short zone name is appended only when the preferred zone differs from the browser zone. `<Timestamp>` renders a semantic `<time>` element with the exact UTC value in a tooltip on hover and keyboard focus; pass `focusable={false}` inside links and buttons.
- To place a timestamp inside a translated sentence, use a `<timestamp/>` tag in the message and `<Trans components={{ timestamp: <Timestamp … /> }} />`.
- Pick a named style from `instantStyles` (`dateTime`, `dateTimeSeconds`, `date`, `time`). If you need another presentation, add a style there instead of passing ad-hoc options.
- Calendar dates (`date` attribute values) are not instants: format them with `formatCalendarDate`, which never shifts them into another zone. Zoned `time` values carry their own zone and are shown as stored.
- Interpret `datetime-local` input as wall-clock time in the effective zone with `zonedDateTimeToIso(value, useTimeZone())`, and fill such inputs with `isoToZonedDateTime`. Exports and API payloads keep UTC ISO timestamps.

## Numbers

- The API stores and returns plain numbers. Render every number a person reads through `src/numbers`: `useNumberFormat()` in components, or `formatNumber()` outside React. Do not call `Intl.NumberFormat`, `toFixed`, or `toLocaleString` elsewhere; ESLint rejects them outside `src/numbers`.
- Numbers are shown in the person's regional format (`format_locale` on the session, set on the Profile page) and follow the interface language when it is unset. The format only changes separators; never write a formatted number back to the API, a URL, a query, or an export.
- Pick a named style from `numberStyles` (`value` for a stored value in full, `count` for whole counts) and pass `precision` for a fixed number of fraction digits. If you need another presentation, add a style there instead of passing ad-hoc options.
- Number inputs stay native (`type="number"`), so the browser decides which separators it accepts while typing.

## Account preferences

- Preferences that should follow a person to every browser (language, color mode, number format, time zone) are stored on the account through `PATCH /api/auth/preferences` and read from the session. Save them with `useSavePreferences`, or `useChooseLanguage` and `useChooseColorMode`, from `src/app/accountPreferences.ts`; `useAccountPreferences` applies the stored values when a session loads.
- Local storage is for what belongs to one browser: the language and color mode last shown (so the sign-in page matches), and layout such as panel sizes, column choices, and collapsed sections. Do not add a new cross-device preference to local storage.
- Extensions receive the values in effect as `attricat.locale` (frames) and in the mount init (native UI); extend `useExtensionLocale` when a new preference should reach them.

## Icons

- Use `lucide-react` icons; `@mui/icons-material` is not a dependency. Import the `…Icon` export names (for example `PencilIcon`) so they do not collide with MUI components such as `Menu` or `List`.
- `AppProviders` sizes icons at `1em` of a `1.5rem` baseline, so they follow MUI component sizing (button icons, chips) like `SvgIcon`. For explicit sizes in dense controls use `compactIconSize` (18px) or `smallIconSize` (20px) from `src/components/iconSizes.ts`, and pass theme palette values to `color` rather than MUI color names.
- Side navigation renders registry icons through `NavigationIcon` (`src/components/NavigationIcon.tsx`), which plays a short gesture on row hover or keyboard focus as the upstream `STYLE.md` motion rule describes. When a new navigation item uses an icon without a gesture, add one there with the installed Lucide geometry; do not animate icons outside the navigation.
- `src/app/theme.ts` routes MUI’s built-in component icons (Select and NativeSelect arrows, Alert severity icons, the default Chip delete icon, TableSortLabel) to Lucide, and gives `ListItemIcon` a 36px minimum width so a 24px icon keeps a 12px gap before its label. Checkbox and Radio keep their MUI glyphs.
- Import icons assigned to Attricat concepts from `src/components/systemIcons.ts` so the same concept is represented consistently across navigation, headings, menus, and other surfaces.
- Keep generic action and status icons, such as add, edit, delete, close, expand, and warnings, local to the component using them.
- Give a button a leading icon when it starts an action in a page header, toolbar, section, list row, or error notice. Leave Cancel/Save/confirm pairs in dialogs and form submit buttons as plain text. Use the same icon for the same action everywhere:

  | Action                                | Icon                                                                |
  | ------------------------------------- | ------------------------------------------------------------------- |
  | Create or add                         | `PlusIcon`                                                          |
  | Edit, rename, or start a new revision | `PencilIcon`                                                        |
  | Delete or remove                      | `Trash2Icon`                                                        |
  | Duplicate or copy                     | `CopyIcon`                                                          |
  | Retire or archive                     | `ArchiveIcon`                                                       |
  | Publish                               | `SendIcon` (republish: `RefreshCwIcon`; every channel: `GlobeIcon`) |
  | Migrate or upgrade to a newer version | `CircleArrowUpIcon`                                                 |
  | Enable / disable                      | `PowerIcon` / `PowerOffIcon`                                        |
  | Run now / dry run                     | `PlayIcon` / `FlaskConicalIcon`                                     |
  | Refresh data                          | `RefreshCwIcon`                                                     |
  | Retry a failed request                | `RotateCcwIcon`                                                     |
  | Search                                | `SearchIcon`                                                        |
  | Back / go home                        | `ArrowLeftIcon` / `HouseIcon`                                       |
  | Import or choose a file to upload     | `UploadIcon`                                                        |
  | Download or export                    | `DownloadIcon`                                                      |
  | Install an extension                  | `PackagePlusIcon`                                                   |
  | Grant a permission                    | `LockKeyholeOpenIcon`                                               |
  | More actions                          | `EllipsisIcon`                                                      |

- Build action menu items with `ActionMenuItem` from `src/components/ActionMenuItem.tsx`, using the same icon as the matching button. Pass `tone="destructive"` for deletions and `tone="reversal"` for reversals such as unpublish.
- Give page-level tabs an icon at `compactIconSize` (`icon={<HistoryIcon aria-hidden size={compactIconSize} />}`); the theme places it before the label with the 12px gap. Leave tabs nested inside a panel and tabs whose labels blueprint authors write without icons.
- When select options name distinct kinds of things (a scope, a visibility, a human or an agent), lead each with `IconLabel` from `src/components/IconLabel.tsx`; it also lays out the selected value. Leave plain value lists, such as codes, numbers, versions, and yes/no, without icons.
- When a list, table, or section has nothing to show, render `EmptyState` from `src/components/EmptyState.tsx` inside the surface that would hold the items, with the missing concept's registry icon, a short title, and, where it helps, a description of why it matters. Keep short inline notes, such as an empty relationship field or a run with no outputs, as plain text.
- Add a semantic export to the registry before introducing an icon for another system concept.

## Drag and drop

`ExplorerColumnPreferencesDialog.tsx` (Explorer column order) is the reference
implementation. Follow it for any new drag interaction.

- Use dnd-kit's React package: `DragDropProvider` from `@dnd-kit/react` and
  `useSortable` from `@dnd-kit/react/sortable`. Do not hand-roll HTML5 drag
  events or add another drag library. The `@dnd-kit/*` packages are pre-1.0 and pinned to one exact
  version; upgrade them together.
- Start drags from a dedicated handle: `DragHandle` from
  `src/components/DragHandle.tsx`, wired to `handleRef`, with a label that
  includes the item (for example "Drag to reorder Title"). The rest of the
  row, such as checkboxes and buttons, stays usable.
- Dragging must never be the only way to make a change. Keep an explicit
  alternative, such as move up/down buttons, so people who cannot drag can
  still reorder (WCAG 2.5.7).
- dnd-kit's built-in keyboard support works on the handle: Space or Enter picks
  up, the arrow keys move, Space or Enter drops, and Escape cancels. Its
  default screen reader instructions and announcements are English and name
  raw item IDs. Replace them with `dragAnnouncementPlugins` from
  `src/components/dragAccessibility.ts`, which announces translated text
  with item labels and positions.
- Update state once, in `onDragEnd`, with `droppedOrder(ids, event)` from
  `src/components/droppedOrder.ts`. dnd-kit's own `move` loses a drop that
  ends over no target, which happens when the pointer rests first. Let dnd-kit's optimistic sorting move items during the
  drag, and do not persist on `dragover`.
- To drop an item on a target instead of reordering a list, as the Explorer
  board does with cards and columns, use `useDraggable` and `useDroppable`
  from `@dnd-kit/react`. Let the target decide what it takes with `accept`,
  which reads the dragged item's `data`, not with React state set in
  `onDragStart`, which is a render late for a keyboard drop. Make targets as
  large as the area people aim at, and set the keyboard sensor's `offset` to
  the distance between targets so one arrow key reaches the next. When a drop
  removes the item from where it was, turn the drop animation off
  (`Feedback.configure({ dropAnimation: null })`): dnd-kit waits for the
  animation of an element that is gone and ignores the next drag.
- Constrain list drags to one axis (`RestrictToVerticalAxis` from
  `@dnd-kit/abstract/modifiers`). Lift the dragged item with `liftedSx` from
  `src/components/dragStyles.ts`.
- dnd-kit adds about 40 KiB gzip. Keep drag UIs out of the startup bundle by
  loading their component with `lazyComponent()` when it sits on an initial route (see
  [Bundle size](#bundle-size)).
- jsdom has no layout, so unit tests cover labels, instructions and the
  non-drag controls (the test setup stubs `ResizeObserver`). Cover real
  pointer drags in Playwright, moving the mouse in steps so the pointer sensor
  activates.

## Sign-in hints

On wide windows, `LoginLayout` shows one random product hint beside the sign-in
form. To add one, list it in `src/features/auth/hints/hints.ts` with the
documentation page it links to, give it a diagram in `SignInHints.tsx`, and
write its text in both `signInHints.*.json` locale files. Check the claim
against that documentation page first.

- Diagrams are an exception to the rule against motion on load: each plays once
  and stops. Draw every part in its final state and animate only its entrance,
  so people who prefer reduced motion see the finished diagram.
- Hints and their strings load in their own chunks, and only in wide windows.
  Keep them out of the main locale files and of anything the form needs.

## Bundle size

- Run `pnpm --dir apps/web inspect:bundle` when changing dependencies
  or imports that affect the client bundle. It enforces a 320 KiB gzip budget
  for JavaScript synchronously loaded by `index.html`; keep new code behind
  route or component boundaries when it is not needed at application startup.
- Load a component on demand with `lazyComponent` from
  `src/components/lazyComponent.ts`, not React's `lazy`: a tab opened before a
  deployment names chunks that no longer exist, and `lazyComponent` reloads the
  page once instead of failing for good. Give decoration that the page works
  without a `catch` fallback instead, as `NavigationIcon` does. Load the Monaco
  editors through `LazyYamlEditor` and `LazyYamlDiffEditor`.

## Testing

- Run unit tests with `pnpm --dir apps/web test`. The 100-field `RecordForm`
  regression test measures editor work on a single edit. Pass field-specific
  inputs across the memo boundary, not form-wide maps or fresh callbacks.
- Run `pnpm --dir apps/web test:frontend` with Playwright Chromium installed
  to test production assets against a mocked API. Login, Browse and the YAML
  editor have cold-start budgets for decoded script size, script requests and
  API calls completed by the time the target UI appears. These include lazy
  imports, unlike the entry budget. Elapsed time is diagnostic, not a gate.
  Investigate new requests before adjusting a budget.
- Run the Playwright suite with `pnpm --dir apps/web test:e2e`.
- See [the documentation index](index.md#test-the-web-app) for E2E setup and
  Docker/Colima behavior. Do not point it at or seed the development database.

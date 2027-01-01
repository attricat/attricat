---
title: Explore records
description: Find records with search, filters, relationship facets, and sorting, then save and share the result.
---

The **Record explorer** lists the records of one blueprint at a time, or a preview of every blueprint, and lets you narrow them down with a search query, attribute filters, and relationship facets.

## Choose what to browse

Pick a blueprint from the selector, where typing part of a name or code narrows the list, or from a shortcut in the sidebar. Until an administrator sets shortcuts up, the sidebar and the dashboard list every blueprint you can read. **Search** in the navigation, or Ctrl+K (⌘K), opens a palette that jumps to a page or a blueprint, starts a new record, or searches every record for what you type. Workspace administrators decide which blueprints appear as sidebar shortcuts and may group them into sections. Sections start collapsed; select a section's name to open it, which closes the section that was open. Your browser remembers the last section you opened.

### Dashboard

The **Dashboard** opens when you sign in, unless you were on your way to another page, such as one open when your session ended. Select the Attricat logo at the top of the navigation to return to it. Its **Shortcuts** area shows the same shortcuts as cards, grouped by section, with the shortcuts outside any section last, under **Not in a section**. Select a card to open its blueprint in the Record explorer. A card also says when you last viewed its blueprint there; this is remembered for you in this browser only. You see only the shortcuts available to your roles. Type in **Filter shortcuts** to narrow the cards by blueprint or section name; a matching section keeps all its shortcuts.

Choose **All blueprints** to see one section per blueprint with its first five matching records. A search query applies to every blueprint, and blueprints with no matches, or whose fields the query does not fit, are left out. Select **Show all** or a column header to open that blueprint. The Explorer remembers the last blueprint you opened in the browser tab until you choose **All blueprints** again.

Blueprints whose records belong to another record, such as order lines, can be left out of the list and of the overview by whoever builds the blueprint. Choose **Show all blueprints** at the end of the list to see them too; a search query under **All blueprints** includes them.

The **Version scope** selector controls which blueprint revisions you see:

- **Current** (the default) shows records on the latest published revision. If older records exist, a notice tells you how many are hidden and links to them.
- A specific older **Version** shows only records pinned to that revision.
- **All versions** shows everything. Add the **Schema** column and sort by it to see the oldest records first. See [Revisions and migration](/builders/revisions/).

## Search

Type in the search box. Results follow once you pause; Enter or **Search** runs the search at once. A plain term such as `linen` matches values on the chosen blueprint's own attributes. It does not look inside related records.

To search further, qualify the term:

| Query                             | Finds                                                                      |
| --------------------------------- | -------------------------------------------------------------------------- |
| `linen`                           | Records with "linen" in any of their own text values.                      |
| `sku:ABC*`                        | Records whose `sku` starts with `ABC`.                                     |
| `width_mm:40..60`                 | Records whose `width_mm` number is from 40 to 60.                          |
| `colors:red`                      | Records linked through `colors` to a record with "red" in any value.       |
| `colors.name:red`                 | Same, but only the linked record's `name`.                                 |
| `family.product_type.name:laptop` | Follows two relationships, then matches `name`.                            |
| `*:red`                           | Records with "red" on themselves or on anything linked within three steps. |
| `@id:ID-1,ID-2`                   | Exactly the listed records.                                                |
| `colors.@id:ID-1,ID-2`            | Records linked through `colors` to one of the listed records.              |

Several terms separated by spaces must all match. The full grammar is in [Search syntax](/guides/search-syntax/).

## Filters

**Add filter** narrows results by an attribute's value in the selected [context](#context). Operators depend on the type:

| Type                                  | Operators                                                                  |
| ------------------------------------- | -------------------------------------------------------------------------- |
| String                                | Equals, Contains, Starts with                                              |
| Number, integer, date, datetime, time | Equals, Greater than, Greater than or equal, Less than, Less than or equal |
| Boolean                               | Equals                                                                     |
| Status                                | Equals, chosen from the status labels                                      |
| User or team                          | Equals a person or team, or **Assigned to me (or my teams)**               |
| File                                  | Presence only                                                              |

Every type also offers **Presence**: choose **Has a value** or **Not set**. For a file attribute, **Has a value** finds records with at least one attached file, and **Not set** finds records without one.

You can filter on an attribute of a related record too, such as `brand.name`, through up to three relationships.

When records of another blueprint are [part of](/reference/blueprint/#owned-records) the ones you explore, such as order lines of their orders, the field list offers a filter for each `owned_records` attribute, named after it: **Lines contain**. Pick records of any blueprint the lines link to, such as items or warehouses: an order matches when one of its lines links to a selected record. Searching for text finds orders through those records too. To filter on the lines' own values, such as a quantity, write the path in the query; see [Records that link here](/guides/search-syntax/#records-that-link-here).

The path can also pass through a relationship that links to several blueprints, such as an `item` that is either a product or a material. The field list offers such a path when the blueprint's table has it as a column. When only some of the linked blueprints have the attribute, the field list says which, for example **Only on Product**, and records linked to the others don't match. Columns through such a relationship show an empty cell for those records, and sorting puts them last.

The list also offers [reusable attributes](/builders/modeling/#reuse-attributes) attached to the blueprint's records when their definition sets both `searchable` and `facetable`.

You can also start a filter from the table: hover over a cell and select its filter icon, **Filter by _field_ = _value_…**. **Add filter** opens with that field and value filled in.

Every active filter shows as a pill under the search box. All filters, facets, and the search query must match together.

**Tag** narrows results to records with a [system tag](/builders/modeling/#system-tags-and-metadata), such as one a workflow or an agent added. The list shows the tags the blueprint's records carry, the most used first, with how many records have each; type to find others. Each tag you pick adds a pill, and results must have every picked tag.

**Export status** appears when an extension exports records. It narrows results to records with one status, such as **Rejected**, at one destination. It needs the `data_health.read` permission.

**Data quality** narrows results by the records' unresolved [rule findings](/builders/rules/#work-with-findings): **Open findings**, **Only acknowledged findings**, or **No findings**. Every record matches exactly one of them. It needs the `rules.read` permission.

## Relationship facets

On wide screens, the **Browse by** panel next to the results lists the targets of one relationship attribute, with a count beside each. Click a target to keep only records linked to it, click it again or choose **All** to clear it. The choice shows as a filter pill, like any other filter.

When the target blueprint has a hierarchy, such as a `category.parent` field with `tree: true`, the panel shows a tree:

- Expand a node to load its children.
- Counts next to each node include everything below it. A record assigned to two subcategories is counted once.
- Selecting a parent also matches records assigned to its descendants.
- Counts reflect the search query and version scope. Attribute filters and other facets do not affect them.
- Without a search query, counts can take about 30 seconds to reflect recent changes. New categories appear immediately.

When the blueprint itself is a hierarchy, such as categories, the panel can list its own tree under the blueprint's name. Choosing a node then keeps that record and everything below it.

**Browse by** also offers relationship paths after the blueprint's own relationships, such as **Model → Brand** to browse vehicles by the brand of their model. A path follows single-value relationships only, at most three deep. It shows a tree when the blueprint it ends on has a hierarchy, and selecting a node works as for a direct relationship.

Pick another relationship attribute or path under **Browse by**, or hide the panel. The panel opens by default for the field the blueprint names in `views.explorer`, or else for the first relationship linked to a hierarchy. A blueprint can also keep it closed by default. Attricat remembers your choice for each blueprint in this browser, and saved and shared searches keep it.

To select several targets of one attribute, use **Add filter** and pick the relationship attribute. Several selections in one attribute mean _any of these_ by default. Once more than one is selected, **Match** in the picker switches between **Any selected** and **All selected**; with all, a record must link to every selected target, and the pill reads "all of …". With a filter such as **Lines contain**, each target may be on a different line: all of Widget and Gadget finds orders with a widget line and a gadget line. Selections in different attributes must all match.

When the relationship links to several blueprints, such as products and materials, **Target blueprint** in the picker switches between their records. **Browse** opens that blueprint in a new Explorer tab, where you can search, filter and select records in the table; **Use _N_ selected records** adds them to the filter. **Browse by** also lists such a relationship, with the records of all its target blueprints together, but a path can't continue past it.

## Context

The **Context** selector, under **Search scope**, shows values as they resolve in a context: the context's own value if it has one, otherwise the value it inherits. See [Contexts](/guides/contexts/).

The table columns, the record label, filters, and sorting all use the selected context. For example, with a `pl` context selected, a translated name is shown, filtered, and sorted in Polish, and a record without a Polish name shows the inherited one. Text search matches values in every context.

If the selected context is a [publication channel](/guides/publishing/), the table gains a **Publication (_context_)** column showing whether each record is published there. It can be sorted to put unpublished records first.

## Sort and arrange columns

Click a column header to sort. A column can be sorted when it holds a single scalar value per record. Columns that follow a many-valued relationship are displayed but cannot be sorted.

In **All versions**, sorting on a related value works only when every matching record is on the same revision.

**Columns** lets you show, hide, and reorder columns. The arrangement is saved in your browser. The **System tags** column is hidden until you turn it on; click a tag in it to filter by that tag.

To bring the records that need attention to the top, use the **Data quality** filter with **Open findings**. A record needs attention when it has an open finding. Findings update after a record's checks run, so a record you just saved may briefly show its earlier state.

Records that need attention also carry the `attricat.needs_attention` [system tag](/builders/modeling/#system-tags-and-metadata), shown in the **System tags** column, so anyone can filter by it with **Tag**, even without `rules.read`. A record's own page lists its findings.

## Board

When the blueprint has a status or another field with fixed choices, **Table** and **Board** above the results switch between the table and a board. The board has a column for each value of the field, listing the records the current search finds that hold it, with their count; records without a value get a **Not set** column when there are any. With several such fields, **Group by** chooses one.

A column lists its first 20 records; narrow the search to see the rest. Click a card to open the record. Your choice of layout is kept in your browser for each blueprint and is not part of a saved or shared search.

If you may change records, drag a card by its handle to another column to save that column's value on the record. With the keyboard, press Space on the handle, choose a column with the left and right arrow keys, and press Space again. A status moves only along its transitions: while you drag, the columns it cannot go to are dimmed, and a move the server refuses, such as one that needs a role you do not hold, puts the card back and says why. To clear the value, edit the field on the record.

## Save and share searches

The Explorer keeps everything you set up in the page URL, so reloading the page or sending the link restores it.

- **Save search** stores the search under a name. Choose **Private** to keep it to yourself, or **Workspace** to share it with every member who can read records. Open saved searches from the **Saved searches** list. The name must differ from every saved search you can already see.
- Changing a saved search marks it as having unsaved changes. **Save changes** updates it; **Save search** saves a copy.
- A [solution pack](/builders/solution-packs/#rules-workflows-and-saved-searches) can add ready-made **Workspace** searches, such as review queues. They appear in the same list, and the person who applied the pack owns them.
- A blueprint's saved searches also show as links above its results, beside **All** for the plain list, so each is one click away. The ten most recent show there; the **Saved searches** button lists every one.
- **Share search** copies a link. Long searches are stored as a snapshot and shared as a short link.

A link never grants access. The person opening it needs to be a member of the workspace with permission to read records, and sees only what their role allows.

## Act on several records

Tick the checkbox at the start of a row to select its record; the checkbox in the table header selects the loaded rows. You can select up to 50 records. The selection stays when you change the query, sort, or filters, so you can collect records from several searches of the same blueprint. Click **N selected** to review the list and remove records from it.

The **Actions** menu works on the selection:

- **Send to agent conversation** sends the records to an [agent conversation](/guides/agents/) with instructions.
- **Create saved search** saves a search that matches exactly these records.
- **Export to CSV** saves the selected records as a file that [import](/guides/csv-import-export/) reads.
- **Delete N records** deletes them after you confirm, if you may delete records. Either all are deleted or none: when one cannot be deleted, the dialog says why.
- Installed extensions can add their own bulk actions.

A relationship field's **Advanced selection…** opens the Explorer in a new tab to choose its targets; see [Relationships](/guides/records/#relationships). That tab starts in selection mode for the target blueprint, and a bar above the table sends the selected records back with **Use selected records**, and **Create** adds a new record to the selection. Saving the selection as a search, sending it to an agent, and other selection actions are not offered there, and the tab, including a record form opened from it, leaves out the app's side navigation.

## Extension actions and runs

An extension can offer an action, such as generating documents, from a record preview, from a row's menu, from the **Actions** menu, or for the current selection. These actions always use saved data. If you have unsaved edits for a selected record in the same browser tab, the dialog tells you and links to the editor so you can save first.

Starting the action creates a run in the background. You can close the dialog or leave the page; the run continues and you are notified when it finishes. Open **Profile → Extension runs** to follow your runs, cancel one that is still in progress, and download its results. The status shows whether the run finished; the extension reports separately how many records succeeded, failed, or were skipped.

Only you, and workspace members who manage extensions, can see your runs. You can download results only while you can still read every record in the run. Results become available when the run completes and are kept for 30 days.

## Add a field

If you may change the blueprint, **Actions → Add field** adds a field without leaving the list. Give it a label and choose what it holds; Attricat saves the blueprint's next revision, publishes it and moves the existing records to it, and the field appears on the record page and, where the table has configured columns, as a column. Nothing the records hold changes.

A field added this way is optional. To require it, set a default or change anything else, open the blueprint from the same menu. A blueprint with an unpublished draft is sent there first, so the draft is published or discarded on purpose. See [Revisions and migration](/builders/revisions/).

## Open a record

Click a result to open its preview. In the panel beside the results, **J** and **K**, or the arrows in its header, open the next and the previous result. From there you can edit it, see its history, or open related records; **Details** next to a single-select relationship shows the linked record's values in the preview too. See [Work with records](/guides/records/).

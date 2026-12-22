# Search and CSV

Search records, read the facets a search offers, save searches, and move records in and out as CSV.

## POST /records/search

Search records

```json
{
  "blueprint": { "code": "product", "version": 3 },
  "query": "colors.name:red linen",
  "filters": [{ "field": "price", "operator": "lt", "value": 50 }],
  "relationship_tree_facets": [{
    "source_relationship_field": "categories",
    "hierarchy_field": "parent",
    "context_id": "00000000-0000-4000-8000-000000000001",
    "selected_target_ids": ["e8b7a8d3-c954-4c0f-b658-0f686ba466a3"]
  }],
  "system_tags": ["needs-review"],
  "export_status": { "extension_id": "acme.shopify", "connection": "shop-eu", "status": "rejected" },
  "data_quality": "open",
  "context_code": "PL",
  "sort": { "field": "title", "direction": "asc" },
  "page": { "size": 50, "cursor": null }
}
```

- Omit `blueprint.version` to search all published revisions.
- `query` uses the [search syntax](/guides/search-syntax/).
- `source_relationship_field` can be a relationship path of up to three hops, such as `model.brand`. Each hop needs a single target blueprint and `cardinality: one`, and resolves in the facet's context with its own context fallback. The children endpoint accepts the same paths.
- A `relationship_tree_facets` item without `source_relationship_field` filters the searched blueprint by its own `hierarchy_field`: a record matches when it is a selected node or one of its descendants. The children endpoint accepts the same omission to list the blueprint's own tree, counting each node and everything below it.
- `export_status` keeps records with that export status at one extension's connection, or its default destination when `connection` is omitted. `status` is `pending`, `synced`, `rejected`, `retrying`, `uncertain`, or `withdrawn`. It combines with the other filters like any of them, with no limit on how many records have the status.
- `data_quality` keeps records by their unresolved rule findings: `open` (at least one open finding), `acknowledged` (unresolved findings, all acknowledged), or `clean` (none). It requires `rules.read`; without it the request returns `403 data_quality_filter_forbidden`.
- Filter operators are `eq`, `contains`, `starts_with`, `gt`, `gte`, `lt`, `lte`, and `is_set`, whose `value` is `true` or `false`. `field` can be a relationship path of up to three hops.
- `relationship_filters` (`[{"field", "selected_target_ids"}]`) keeps records that reach the selected targets through `field`, a relationship path of up to three hops. `field` can also be the code of an [`owned_records`](/reference/blueprint/#owned-records) attribute, such as `lines`: a record then matches when one of its owned records links to a selected record through any relationship except the one back to the owner. With `"match": "all"`, each selected record may be on a different owned record.
- A filter, sort or `relationship_filters` path may pass through a relationship to several blueprints. The segment after it is looked up on every target. At least one must declare it, and all that do must agree on its value type and, for a relationship the path continues through, on its targets. Otherwise the request returns `422 relationship_path_type_conflict`. Records linked to a blueprint without the segment have no value there. Blueprint responses list a table column's path in `table_path_attributes`, with `declared_on` naming the blueprints that have its last attribute when not all of them do.
- `outdated: true` keeps records pinned to an older published blueprint revision.
- `page.size` defaults to 20 and can be at most `RECORD_MAX_PAGE_SIZE` (100 by default).
- `context_code` (default `default`) is the context in which filters, sorting, and `table_values` are resolved, inheriting from parent contexts per attribute. `query` matches values in every context.
- `sort.field` must be a scalar column in the blueprint's table view, `blueprint_version`, `system_tag:<tag>`, or `publication_status` (with `sort.context_code` naming a channel). `system_tag:<tag>` sorts records that carry the tag apart from the rest, by record ID within each group.
- `system_tags` (at most 20) keeps records that carry every listed tag, including [Core tags](/reference/api/#system-tags) such as `attricat.needs_attention`.
- Responses contain `items`, `next_cursor`, `result_version_scope`, and, for each item, `system_tags` and `table_values`. Pass `next_cursor` back as `page.cursor` with the same sort.
- For a relationship-path column with `link: true`, an item also has `table_links`: for that column's path, a list of `{id, value}`, each value with the ID of the record it was read from. Items without such values leave `table_links` out.
- For columns with a [`suffix`](/builders/views/#units-in-table-columns), an item also has `suffix_values`: the value of each suffix path that has one for the caller, keyed by path, resolved in `context_code`. A column shows its first listed path's value after each number. Items without such values leave `suffix_values` out.
- `include_total` returns a first-page total in `total_count`, capped at 500; `total_count_capped` says when the cap was reached.
- `include_blueprint: false` leaves `blueprint` out of the response, for later pages when you kept the first page's.
- `include_previews: false` leaves out each item's `preview` and `related` records, unless a table column uses an extension renderer. `display` and `table_values` are always returned.

## POST /records/facets/relationship-tree/children

List a relationship facet's children

One page of a relationship facet's children, with counts. It accepts the same relationship paths as a search's `relationship_tree_facets`.

## POST /records/facets/system-tags

List the system tags records carry

Lists the system tags a blueprint's live records carry, with how many records have each, the most used first:

```json
{ "blueprint": { "code": "product" }, "prefix": "needs", "limit": 50 }
```

```json
{ "items": [{ "tag": "needs-review", "count": 12 }], "truncated": false }
```

- Omit `blueprint.version` to count records of every revision.
- `prefix` keeps tags that start with it, ignoring case.
- `limit` is 1 to 100 (default 50). `truncated` is `true` when more tags match.
- `attricat.sample` is never listed; records show it as the sample badge.
- The facet reads every record of the blueprint, so call it when someone opens a tag picker rather than with every search. When `truncated` is `false` the answer holds every tag, so filter it yourself as the person types; the same goes for a complete answer to a shorter prefix.

## GET /saved-views

List saved searches

Optional `q` narrows the list.

## POST /saved-views

Save a search

Takes `kind` (`explorer_search`), `name`, optional `description`, `visibility` (`private` or `workspace`), and `state`.

State is at most 32 KiB and uses the Explorer URL keys: `blueprint`, `version`, `allVersions`, `query`, `context`, `locked`, `sort`, `attributeFilters`, `relationshipFacets`, `browseBy`, `exportStatus`, `systemTags`, and `dataQuality`.

## GET /saved-views/{saved_view_id}

Read a saved search

Your own, or one shared with the workspace.

## PUT /saved-views/{saved_view_id}

Update your saved search

## DELETE /saved-views/{saved_view_id}

Delete your saved search

## POST /view-state-links

Create a shareable snapshot of a search

## GET /view-state-links/{link_id}

Read a shareable snapshot

## POST /records/export

Export records as CSV

Takes a search body and returns every record it finds as `text/csv` that imports back. `separator` is `,` (default), `;` or a tab (`%09`). More than 50,000 records returns `422 csv_export_too_large`. The [CSV import and export guide](/guides/csv-import-export/) describes the file format.

## GET /record-imports

List your imports

Your recent imports, optionally for one `blueprint`. Imports are visible only to you.

## POST /record-imports

Upload a CSV file to import

`?blueprint=product&file_name=products.csv`, with the file as the body (up to 10 MB). Returns the file's `columns` and a `suggested_mapping`. Files that cannot be read return `422` with a `csv_*` code, such as `csv_not_utf8`.

Imports need `records.write`, run with your permissions, and are visible only to you. The [CSV import and export guide](/guides/csv-import-export/) describes the file format.

## GET /record-imports/{import_id}

Read one of your imports

With its progress and issues.

## GET /record-import-options

List what an import mapping may use

The attributes, contexts and unique keys a mapping into the blueprint `blueprint` names may use.

## POST /record-imports/{import_id}/preview

Check an import's rows

`{"mapping": {"columns": [{"column": 0, "attribute_code": "sku"}], "update_key": "sku"}}` checks every row in the background, writing nothing. Read the import until `status` is `previewed`; `preview` then counts the rows that create, update or fail, and `issues` lists problems by `row` and `column`.

## POST /record-imports/{import_id}/start

Import the checked rows

Imports the checked rows in the background, skipping rows with problems, until `status` is `completed` or `failed`.

## POST /record-imports/{import_id}/cancel

Stop an import

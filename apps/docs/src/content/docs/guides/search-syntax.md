---
title: Search syntax
description: The Explorer query language, from plain terms to qualified relationship paths and wildcards.
---

The Explorer search box and the `query` field of `POST /records/search` share one query language. Queries are checked against the blueprint before they run. A query that names an attribute or relationship that does not exist fails with an error instead of returning no records.

## Terms

A query is one or more terms separated by spaces. A record must match **every** term.

```text
linen shirt
```

matches records that contain both "linen" and "shirt".

There is no `OR`, `NOT`, grouping, or quoting, so a term cannot contain a space.

## Plain terms

A term without a colon searches the chosen blueprint's own scalar attributes. It matches anywhere in a value and ignores case. Numbers, dates, and times match by their stored form, such as `2026-05`, so `4` also finds 40 and 14. To find an exact number, name its attribute: see [Numbers](#numbers). It does not follow relationships, except those the blueprint's label names: when a stock item is labelled with `product.name`, a plain term also matches its product's name, for readers who may read that product. See [`dropdown_option`](/reference/blueprint/#dropdown_option).

A plain term also looks inside records that are [part of](/reference/blueprint/#owned-records) the ones you search. When order lines are part of their orders, `widget` finds the orders with a line that links to a record with "widget" in any of its values, such as an item or a warehouse. The lines' own values aren't searched, and neither are their links back to orders. Anyone who may read an order searches its lines; the records they link to are searched only for someone who may read every record of their blueprints.

```text
linen
```

## Similar words

A text attribute tagged [`search:fuzzy`](/reference/blueprint/#search-tags) also matches values similar to a term of four letters or more, so a term finds other forms of the same word and small typos: `tarcze` finds "Tarcza tnąca 125 mm". A value that contains the term still matches as usual. Terms ending in `*` and `*:` terms match exactly.

## Wildcards

A trailing `*` matches any ending:

```text
sku:ABC-12*
```

`*` is only allowed at the end of a term, and not in a term on a number or true/false attribute.

## Qualified terms

`selector:term` narrows where a term is matched. A selector is a dotted path.

| Form | Example | Matches |
| --- | --- | --- |
| `attribute:term` | `sku:ABC*` | The blueprint's own `sku`. |
| `blueprint:term` | `product:linen` | Any own attribute of the chosen blueprint. The blueprint can be named by code or display name, so `Produkt:lniana` also works. |
| `blueprint.attribute:term` | `product.sku:ABC*` | Same as `sku:ABC*`, written explicitly. |
| `relationship:term` | `colors:red` | Any attribute of a record linked through `colors`. |
| `relationship.attribute:term` | `colors.name:red` | The `name` of a record linked through `colors`. |
| `rel.rel.attribute:term` | `category.parent.name:summer` | Follows up to three relationships, then matches one attribute. |

Blueprint display names are matched without regard to case. If two blueprints share a display name, use the code.

The Explorer search box suggests fields as you type. You can type a field's code or its label, such as `country of origin`; choosing the suggestion inserts the code. Labels only find suggestions: the query itself must use the code.

The last part of a longer path must be a scalar attribute, not a relationship, file, or JSON attribute. A term can contain only one colon.

A relationship can link to records of several blueprints, such as an `item` that is either a product or a material. A term through it matches the linked records of all of them: `item:steel` searches every attribute of the linked product or material, and `item.name:steel` searches `name` on those that have it. An attribute only one of them has, such as `item.sku:HK*`, matches only that blueprint's records. A path can continue through such a relationship into a relationship its blueprints declare alike: `item.brand.name:acme` follows `brand` on the products that have it. If the blueprints declare the next part differently, for example as a relationship to different blueprints, the term is rejected.

When a one-part selector could be either the blueprint's name or one of its attributes or relationships, the blueprint wins.

## Numbers

A qualified term on a `number` or `integer` attribute compares the value as a number instead of matching its text. `width_mm:4` finds 4 and 4.0, but not 40 or 14.

| Form | Example | Matches |
| --- | --- | --- |
| `attribute:n` | `width_mm:4` | Values equal to 4. `width_mm:=4` is the same. |
| `attribute:>n` | `width_mm:>4` | Values greater than 4. |
| `attribute:>=n` | `width_mm:>=4` | 4 and greater. |
| `attribute:<n` | `width_mm:<4` | Values less than 4. |
| `attribute:<=n` | `width_mm:<=4` | 4 and less. |
| `attribute:from..to` | `width_mm:40..60` | 40 to 60, both included. |

Write decimals with a point or a comma: `width_mm:2,5` is the same as `width_mm:2.5`. The forms also work at the end of a relationship path, such as `spec.width_mm:40..60`. Through a relationship to several blueprints, the term compares the values of those that have the attribute, which must all declare it with the same type.

An `integer` attribute takes whole numbers only, so `qty:2,5` is rejected. A value that is not a number, such as `width_mm:abc`, a wildcard, such as `width_mm:4*`, or a range that starts after it ends, such as `width_mm:60..40`, is rejected too.

A `boolean` attribute matches `true` or `false` exactly, in any case: `in_stock:true`.

Plain terms and `*:` terms name no attribute, so they still match numbers by their text. Dates, times, and timestamps match by their text in every term, so `due:2026-05` finds dates in May 2026.

## Record IDs

`@id:` matches records by ID instead of by value. List several IDs separated by commas, without spaces. A record matches when its ID is any one of them:

```text
@id:0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9d,0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9e
```

Put `@id` at the end of a relationship path to match records linked to one of the listed IDs:

| Form | Example | Matches |
| --- | --- | --- |
| `@id:ids` | `@id:…9c9d,…9c9e` | The chosen blueprint's records with one of these IDs. |
| `blueprint.@id:ids` | `product.@id:…9c9d` | Same as `@id:…`, written explicitly. |
| `relationship.@id:ids` | `colors.@id:…4a1b,…4a1c` | Records linked through `colors` to one of these records. |
| `rel.rel.@id:ids` | `category.parent.@id:…77e0` | Follows up to three relationships, then matches the linked record's ID. |

A term lists at most 100 IDs, and wildcards are not allowed. IDs that do not exist, or that belong to another blueprint, match nothing. Other terms still apply, so `@id:… linen` keeps only the listed records that also contain "linen".

Because the list is part of the query, saving the search as a [saved search](/guides/explore/#save-and-share-searches) keeps a fixed selection of records.

## Records that link here

A path can also start from another blueprint whose records link to the chosen one, even though the chosen blueprint holds no relationship back. Suppose order lines have an `order` relationship to orders and an `item` relationship to items. Searching orders:

| Form | Example | Matches |
| --- | --- | --- |
| `blueprint:term` | `order_line:urgent` | Orders with a line that has "urgent" in any of its own values. |
| `blueprint.attribute:term` | `order_line.quantity:>=5` | Orders with a line whose `quantity` is at least 5. |
| `blueprint.relationship:term` | `order_line.item:widget` | Orders with a line linked to an item with "widget" in any value. |
| `blueprint.rel.attribute:term` | `order_line.item.name:widget` | Orders with a line whose item's `name` contains "widget". |
| `blueprint.rel.@id:ids` | `order_line.item.@id:…4a1b` | Orders with a line linked to that item. |

When orders [own](/reference/blueprint/#owned-records) their lines through an `owned_records` attribute such as `lines`, a path can start with that attribute's code instead:

| Form | Example | Matches |
| --- | --- | --- |
| `attribute:term` | `lines:urgent` | Orders with a line that has "urgent" in any of its own values. |
| `attribute.attribute:term` | `lines.quantity:>=5` | Orders with a line whose `quantity` is at least 5. |
| `attribute.relationship:term` | `lines.item:widget` | Orders with a line linked to an item with "widget" in any value. |
| `attribute.rel.attribute:term` | `lines.item.name:widget` | Orders with a line whose item's `name` contains "widget". |
| `attribute.rel.@id:ids` | `lines.item.@id:…4a1b` | Orders with a line linked to that item. |

An order matches when at least one of its lines matches. Deleted lines and links that were removed don't count. The first part names the linking blueprint by code or display name, or an `owned_records` attribute by code, without regard to case. The step to the lines counts as one of the three relationships a path may follow, so `order_line.item.category.name:tools` and `lines.item.category.name:tools` are the longest such paths.

- The chosen blueprint's own relationships and its own name come first: a first part that names one of them is never read as another blueprint.
- The linking blueprint must link to the chosen one through exactly one relationship, or through several of which one is the back link of the chosen blueprint's [`owned_records`](/reference/blueprint/#owned-records) attribute; the term then follows that one. Otherwise, such as a transfer's `from_order` and `to_order`, the term is rejected as ambiguous.
- Linking records are only searched for someone who may read every record of their blueprint. For anyone else, a term through them matches nothing. Records that are part of the chosen ones are the exception: anyone who may read an order searches its lines. Relationships past the lines follow the usual rule.

Each term is checked on its own, so `order_line.item.name:widget order_line.quantity:>=5` can match an order whose widget is on one line and whose large quantity is on another.

## Global search

`*:term` searches every blueprint, then walks back along relationships, up to three steps, to find records of the chosen blueprint connected to a match.

```text
*:red
```

finds products that are red themselves, products linked to a color named red, and products linked to a family linked to something red.

Global search is the most expensive query form. It has server-side limits on how many values, records, and links it will examine and a 250 ms time limit on each database read. If a query exceeds them, the request fails with `422` rather than returning partial results. Narrow the query with a qualified selector when that happens.

## Combining with filters and facets

The query, [attribute filters](/guides/explore/#filters), [relationship facets](/guides/explore/#relationship-facets), version scope, and system-tag filters all narrow the same result set. Facet counts reflect only the query and version scope. Attribute filters and other facets do not change them, so a count can be higher than the filtered result list.

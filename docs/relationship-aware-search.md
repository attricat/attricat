# Relationship-Aware Explore Search

> **Status: deployed.** This document describes the relationship-aware search
> behavior used by the Explorer and `POST /v1/records/search`.

Explore finds records of the selected blueprint from values on the record
itself and values on records connected to it through relationships. It uses a typed query language parsed and validated before candidate resolution.

The query pipeline is application-owned Rust code: it parses and validates the
query, plans every term, performs breadth-first traversal, and combines
candidate ID sets. PostgreSQL is used only for parameterized batched set reads in the
relationship-aware candidate resolver; it introduces no database functions,
triggers, or other database-resident query behavior. Relationship-facet tree
queries may use recursive CTEs for hierarchy traversal.

## Matching Model

Search produces candidate IDs for the selected blueprint, then applies the
existing version, system-tag, outdated, facet, ordering, and cursor filters.

For a bare free-text term, the server searches the non-relationship scalar
values on records of the selected blueprint (depth 0), and the paths its
`dropdown_option` label names, such as `product.name`
(`label_path_terms` in `record_search.rs`). Each path becomes another
resolved term with `or_previous` set, so the clause ORs it with the bare
term while terms still intersect. A path reuses the qualified-term plan when
the reader holds a workspace or blueprint-family read grant on every
blueprint after the first hop (or has no actor). Otherwise a one-hop path
matches the linked records the reader may read, at most
`MAX_LABEL_PATH_MATCHES` (200), as an `@id` plan, and a longer one adds
nothing, so search never reveals what the label hides. A bare term also
matches through [owned records](#owned-records), such as the items on an
order's lines. Other relationships are not traversed.

A relationship-qualified term, such as `color.name:red` or
`family.product_type.name:graphics`, follows up to three named **active
relationship edges** to matching scalar values on the path's target blueprint:
an edge from Product to Color allows a matching Color value to select that
Product. Deleted records and inactive edges are excluded.

The `*:` selector explicitly opts into global relationship-aware discovery. It
first finds matching scalar values across blueprints, then traverses incoming
active relationship edges in breadth-first batches for up to three edges before
returning selected-blueprint records. Intermediate ID sets use batched set
reads rather than N+1 queries.

Every query term independently produces a candidate set. Multiple whitespace-
separated terms are intersected (implicit `AND`). Relationship-tree facet
counts, selected-facet filtering, and paginated result pages consume that same
candidate set, so they cannot disagree about which source records match.

## Query Language

| Form | Meaning |
| --- | --- |
| `red` | Free text across scalar values on the selected blueprint only. |
| `*:red` | Explicit global relationship-aware search through up to three incoming edges. |
| `color:red` | Match values on records reached through selected-blueprint relationship `color`. |
| `color.name:red` | As above, restricted to related attribute `name`. |
| `Produkt:czerwony` | Free text limited to the selected blueprint, identified by its user-specified name (its code, `product:czerwony`, also works). |
| `sku:123*` | Match selected-blueprint attribute `sku`. |
| `width_mm:4`, `width_mm:>=4`, `width_mm:40..60` | Compare number attribute `width_mm` by value (see [Typed leaves](#typed-leaves)). |
| `product.sku:123*` | Explicit selected-blueprint form of the preceding query; `product` may be its code or user-specified name. |
| `@id:ID-1,ID-2` | Selected-blueprint records whose ID is one of the comma-separated UUIDs (`product.@id:…` is equivalent). |
| `color.@id:ID-1,ID-2` | Selected-blueprint records linked through `color` to one of the listed records. |
| `order_line.item.name:widget` | Searching orders: orders with an order line (a blueprint whose `order` relationship targets orders) whose item's `name` matches. See [Reverse hops](#reverse-hops). |
| `order_line.item.@id:ID-1` | Orders with a line linked to item `ID-1`. |
| `lines.item.name:widget` | Searching orders whose `owned_records` attribute `lines` owns order lines: the same as above, starting with the attribute code. See [Owned records](#owned-records). |

Selectors are validated against the selected blueprint revision before the
query executes:

- A one-part selector matching the selected blueprint's code or user-specified
  name (for example `Produkt:czerwony`) scopes free-text matching to that
  blueprint's own scalar values. This selected-blueprint alias takes precedence
  over a same-named relationship field.
- Otherwise, `relationship` must name a relationship on the selected blueprint,
  or the first part is a [reverse hop](#reverse-hops).
- `relationship.attribute` must name an attribute on that relationship's target
  blueprint.
- `attribute` is selected-blueprint shorthand.
- `blueprint.attribute` is valid only when `blueprint` identifies the selected
  blueprint by either its code or its user-specified name, and the attribute
  exists there. Blueprint-name matching is case-insensitive; if multiple active
  blueprints share that name, the selector is rejected as ambiguous and the
  caller must use the blueprint code.

- `@id` as the final part (case-insensitive) matches record IDs instead of a
  scalar leaf. The preceding parts, if any, must be the selected-blueprint alias
  or up to three relationships. The value is a comma-separated list of at most
  100 UUIDs; wildcards are rejected. Listed IDs seed the same incoming-edge
  traversal as scalar matches, and witnesses have no matching attribute code.

Unknown, ambiguous, or incompatible names and malformed terms return a clear
`400` input validation error. When the targets of a multi-target hop declare
the leaf with different value types, the term returns `422`
`relationship_path_type_conflict`, as table columns and filters do. `*` is a query-language wildcard only in a trailing position
and means prefix matching. Values are always passed to SQL as parameters;
query wildcards are never interpolated into SQL.

### Typed leaves

Once a qualified selector resolves to one attribute (`attribute:`,
`blueprint.attribute:`, or a relationship path ending in a scalar leaf), the
leaf's value type decides how the term compares values. Multi-target hops
resolve the leaf by the same rule as other relationship paths, so every target
that declares it has one value type.

- `number` and `integer` leaves compare by value, never by text:
  `width_mm:4` (or `=4`) matches 4 and 4.0 but not 40, 14, or 4.5. `>`, `>=`,
  `<`, `<=` bound one end, and `from..to` is a closed range including both
  ends. Decimals may use a point or a comma (`2,5`). A value is an optional
  sign, digits, and an optional fraction; exponents, `NaN`, and infinities are
  not numbers. A non-number, a trailing `*`, or a range that starts after it
  ends is a `400`. An `integer` leaf accepts only whole numbers (`4,0` is 4;
  `4,5` is a `400`, not an empty result), so a mistyped quantity is reported
  rather than silently matching nothing. The term compares the leaf's own
  column (`value_number`, or `value_integer` with `bigint` bounds) so the
  per-attribute value indexes apply. Bounds are SQL parameters; only the
  comparison operators, chosen from the parsed form, are part of the SQL
  text.
- `boolean` leaves match `true` or `false` exactly, ignoring case; anything
  else, including a wildcard, is a `400`.
- `string` leaves keep substring and `*` prefix matching and `search:fuzzy`
  similarity. `date`, `datetime`, and `time` leaves keep matching their
  canonical text, so `due:2026-05` still finds a month.

Terms that name no single leaf keep text matching on every scalar value:
bare terms, `blueprint:term`, `relationship:term`, and `*:term`. A bare `4`
therefore still matches 40 and 14; free text means "this text anywhere", and
a qualified term is the way to ask for an exact number.

Follow-up: `date` and `datetime` leaves could accept the same `=`, comparison,
and range forms. That needs a rule for a day against a timestamp's time zone
and would change today's partial-date matching (`2026-05`), so it is not part
of the number change.

### Reverse hops

A path's first part may also name another blueprint whose records link to the
selected one, although the selected blueprint holds no relationship to them:
searching orders, `order_line.item.name:widget` reaches each order's lines (the
`order_line` records whose `order` targets it), then their items. Resolution
takes the first part as a reverse hop only when it is neither a relationship of
the selected blueprint nor the selected blueprint's own code or name, so
existing selectors keep their meaning (filters compare relationship codes
ignoring case here too, so a miscased relationship is reported rather than
read as a hop). It is then an `owned_records` attribute of the selected
blueprint, by code ignoring case (see [Owned records](#owned-records)), or
else a published record blueprint, by code or else by the
user-specified name of its latest published revision, ignoring case, with a relationship
declaring the selected blueprint among its targets (a relationship to any
blueprint does not count). The rest of the path resolves from that blueprint as
usual; `order_line:term`, `order_line.quantity:>=5`, `order_line.item:term`
(the linking records' `relationship:term`) and `order_line.item.@id:…` all
work. A blueprint name several published blueprints share is ambiguous, as for
the selected-blueprint alias. When the linking blueprint has several
relationships to the selected one, the hop follows the one an
`owned_records` attribute of the selected blueprint names as its `back_link`
(see [Owned records](#owned-records)); without one the term is rejected with `400
ambiguous_reverse_relationship` naming them, since the path cannot say which to
follow. The reverse hop counts against `MAX_RELATIONSHIP_HOPS`.

A selected record matches when at least one linking record meets the rest of
the term; deleted linking records and inactive edges never count. In the
resolved plan the hop is a `ReverseHop`, kept apart from the condition it leads
to (`ResolvedTextTerm.reverse`, `RecordSearchFilter.reverse`,
`RecordRelationshipFilter.reverse`), and the statement wraps that condition in
one existence test on the linking records (`reverse_hop_sql` in
`record_search.rs`). Each term and filter is such a group holding one
condition, so two terms through the same hop may be met by different linking
records. A later version can attach several conditions to one hop, such as a
line with item A and quantity of at least 5, without changing what today's
terms mean. Query terms follow the hop's edges in any context, as their other
hops do; filters resolve it for the search context.

`filters` and `relationship_filters` paths take the same reverse hop
(`filter_reverse_hop` in `search_scope.rs`), so the Explorer can offer paths
such as "Order line → Item". It lists the linking blueprints through
`GET /blueprints/by-code/{code}/incoming-relationships`.

Read authority follows the rule label paths use: a reader matches through a
reverse hop only with a workspace or blueprint-family read grant on the linking
blueprint (and a token that allows reading), or without an actor. Otherwise the
hop compiles to `FALSE`, so search never reveals a linking record the reader
cannot read, even one they may read on its own through a record grant. For
such a reader a blueprint linking through several relationships is not
reported as ambiguous either, as the error would name its relationships; the
hop just matches nothing. A hop along an owner's back link is the exception:
it is always readable, since the owned records' access follows their owner.
The records after the hop follow the rules of other qualified terms. Label paths never resolve as reverse hops, and one that would
be an ambiguous hop is skipped like any other that no longer resolves.

### Owned records

The records of an [`owned_records`](blueprint-relationships.md#owned-records) attribute of
the selected blueprint, such as an order's `lines`, are searched as part of
it in three ways:

- A path can start with the attribute code: `lines:urgent`,
  `lines.quantity:>=5`, `lines.item:widget`, `lines.item.name:widget`,
  `lines.item.@id:…`. It resolves as a reverse hop into the owned blueprint
  along the back link (`resolve_reverse_hop` in `reverse_hops.rs`, before
  blueprint names), and the step counts against `MAX_RELATIONSHIP_HOPS`.
- A bare term also matches free text on the records the owned records link
  to, as the qualified term `lines.item:widget` would: one `or_previous` term
  per relationship of each owned blueprint (`owned_record_selectors` and `owned_record_terms` in
  `record_search.rs`). The owned records' own values are not searched.
- A `relationship_filters` item whose `field` is the attribute code matches
  records with an owned record that links to a selected record through any of
  those relationships. It resolves to one `RelationshipFilterPath` per
  relationship (`contained_record_paths` in `search_scope.rs`), ORed for each
  selected record, so with `match: all` each selected record may be reached
  through a different line and relationship. When the owned blueprint has no
  such relationship it matches nothing. The former `@contains` field is gone.

All three leave out the relationships whose declared targets include the
selected blueprint, the back link among them (`contained_relationships` in
`reverse_hops.rs`), so a line that replaces another order doesn't find that
order. Owned blueprints come from `owned_links`: the `owned_records`
attributes of the selected blueprint's latest published revision whose owned
blueprint is published and still has the back link to it.

The hop into owned records is always readable (`OwnedLink::hop`): a record or
blueprint-family grant on the owner covers its owned records, so access
follows the owner and no grant on the owned blueprint is needed. Hops after
it, and the bare term's relationship targets, still need a workspace or
blueprint-family read grant on every blueprint they reach, and otherwise add
nothing.

### Relationship filter match modes

A `relationship_filters` item with several `selected_target_ids` matches a
record linking to any of them by default (`match: any`, one `= ANY(...)` test).
`match: all` compiles one existence test per selected ID, ANDed, so a record
must reach every one; through a reverse hop each ID may be reached by a
different linking record. `all` therefore takes at most `MAX_SELECTED_IDS`
(100) distinct IDs, as saved searches do, and the Explorer offers it only up to
that many. The mode is `RelationshipMatch` in `attricat_domain::states`; an
unknown one is `400 invalid_relationship_match`. Agent saved-search tools carry
a facet's `match` through.

Explicit selectors may contain up to three relationship hops followed by a
scalar leaf, such as `category.parent.name:summer`. Deeper selectors, implicit
relationship traversal, boolean operators other than implicit `AND`, and ranking
are out of scope. `*:` remains the only global multi-hop mode.

## API and UI Contract

`POST /v1/records/search` continues to take the query in its existing `query`
string field. An empty or absent query preserves current browse behavior. The Explore query field and URL query parameter preserve the supplied
query text. The UI shows selector and wildcard examples. API errors
are rendered in the Explore error alert.

There is no client-selected traversal depth. The server owns the
default and hard cap so large traversals cannot be requested by a browser or
CLI client.

## Implementation Boundaries

The backend parses typed query terms and compiles validated terms using blueprint
metadata into conditions each statement tests, alongside attribute filters and
selected tree facets. A search page loads up to 20,000 matching IDs
(`MAX_LOADED_FILTER_MATCHES`) and reads them from then on. A search matching more
runs its conditions inside each statement, per record, so a page and its capped
total stop as soon as they have enough. Relationship-tree facet children with a
search term read every match, because their counts are exact.

No migration is required. Only `*:` global traversal loads its matches: all
such terms in one request share caps for matching scalar rows, discovered
records, and relationship edges. Traversal is an ordered, three-level BFS;
exhausting any cap fails the whole request with a typed `422` response (never a
partial page). Its scalar, edge, and selected-ID reads run in one transaction
with a 250 ms PostgreSQL `statement_timeout`. Counters, histograms, and warning
logs record global-search outcomes and the consumed dimensions. Bare and
qualified selectors retain their existing semantics and are not subject to
these global caps.

## Coverage

Integration tests cover direct matches, the fact that bare terms do not
traverse relationships, `*:` global traversal, explicit relationship matches,
deleted records, inactive relationships, structured selectors (including
selected-blueprint code and user-specified-name aliases in both `blueprint:term`
and `blueprint.attribute:term` forms), wildcard matching, numeric equality,
comparisons, and ranges on number and integer leaves (directly, through one
hop, and through a multi-target hop), exact boolean leaves, string leaves'
unchanged substring matching, invalid or ambiguous
syntax/selectors, AND intersections, pagination, and facet counts/filtering.
`reverse_hop_search.rs` covers reverse hops in selectors, `@id` terms and
filters, their precedence, the ambiguous-relationship error, the hop limit,
`any` and `all` relationship filters (including `all` met by different linking
records), read authority on linking records, and deleted linking records and
inactive edges. Frontend coverage should verify URL parsing/submission and forwarding structured
query text.

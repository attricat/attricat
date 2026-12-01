use super::authorization::{GrantCodes, RECORD_DIRECTLY_GRANTED_SQL, RECORD_GRANTED_SQL};
use super::relationship_paths::{PathBlueprint, WalkedHops, walk_hops};
use super::search_page::{BROAD_SEARCH_SAMPLE_MATCHES, SEARCH_MATCH_SAMPLE};
use super::*;
use super::{record_projection::display_label, system_annotations::validate_system_tag_filter};
use crate::model::ExportStatusFilter;
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::model::TableLink;
use attricat_domain::permissions::Permission;
use attricat_domain::states::{DataQualityFilter, RelationshipMatch, RuleFindingState};
use attricat_validation::relationship_path::{CodeMatch, resolve_in};
use attricat_validation::saved_search::{FIELD_PATH_SEPARATOR, MAX_RELATIONSHIP_HOPS};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use sqlx::AssertSqlSafe;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt::Write as _,
    time::Duration,
};
use tokio::sync::OnceCell;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct RecordPreviewRow {
    id: Uuid,
    blueprint_version: i64,
    is_sample: bool,
    system_tags: Vec<String>,
    created_at: DateTime<Utc>,
    preview: Value,
    blueprint_views: Value,
    blueprint_context_fallback: Value,
}

#[derive(sqlx::FromRow)]
struct SortedRecordPreviewRow {
    id: Uuid,
    blueprint_version: i64,
    is_sample: bool,
    system_tags: Vec<String>,
    created_at: DateTime<Utc>,
    preview: Value,
    blueprint_views: Value,
    blueprint_context_fallback: Value,
    sort_value: Option<String>,
    sort_is_null: bool,
    sort_target_id: Uuid,
}

#[derive(Clone, Debug)]
pub struct RecordSearchSort {
    pub field: String,
    pub relationship_path: Vec<String>,
    pub leaf_field: String,
    /// The blueprints the sorted path may end in; a path through a
    /// relationship to several blueprints ends in each.
    pub leaf_blueprint_ids: Vec<Uuid>,
    pub value_type: ValueType,
    pub descending: bool,
    pub effective_source_version: Option<i64>,
    pub publication_context_id: Option<Uuid>,
    /// Set for a `system_tag:` sort: records with this tag sort as 1, others
    /// as 0.
    pub system_tag: Option<String>,
    /// Values are resolved for this context path; see [`SearchContext`].
    pub context: SearchContext,
}

/// The context whose values search filters, sorts and table cells read: the
/// requested context first, then its ancestors up to the default context.
/// An attribute resolves to the nearest context on the path with an active
/// value; one with `context_fallback: none` only reads the first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchContext {
    pub ids: Vec<Uuid>,
    pub codes: Vec<String>,
}

impl SearchContext {
    /// Context `id` and the contexts it falls back to, nearest first.
    pub(super) fn in_tree(
        tree: &super::record_values::ContextTree,
        id: Uuid,
    ) -> Result<Self, RepositoryError> {
        let ids = tree.path(id, true)?;
        let codes = ids
            .iter()
            .map(|id| {
                tree.get(*id)
                    .map(|context| context.code.clone())
                    .ok_or(RepositoryError::InvalidContext)
            })
            .collect::<Result<_, _>>()?;
        Ok(SearchContext { ids, codes })
    }

    pub fn requested_id(&self) -> Uuid {
        self.ids[0]
    }

    /// The nearest non-null value of `code` in a preview projection.
    pub(super) fn resolve_preview<'a>(
        &self,
        preview: &'a Value,
        code: &str,
        inherit: bool,
    ) -> Option<&'a Value> {
        let codes = if inherit {
            &self.codes[..]
        } else {
            &self.codes[..1]
        };
        codes.iter().find_map(|context| {
            preview
                .get(context)
                .and_then(|values| values.get(code))
                .filter(|value| !value.is_null())
        })
    }
}

/// SQL condition selecting the attribute value rows `value` that resolve for
/// the context path bound at `path`: rows of the nearest context on the path
/// with an active value of the same record attribute. `attribute` supplies
/// `context_fallback`.
pub(super) fn resolved_context(value: &str, attribute: &str, path: &str) -> String {
    format!(
        "{value}.context_id = ANY({path}::uuid[]) AND ({value}.context_id = ({path}::uuid[])[1] \
         OR ({attribute}.context_fallback <> 'none' AND NOT EXISTS (\
             SELECT 1 FROM attribute_values nearer \
              WHERE nearer.workspace_id = {value}.workspace_id AND nearer.record_id = {value}.record_id \
                AND nearer.attribute_id = {value}.attribute_id AND nearer.active \
                AND nearer.context_id = ANY(({path}::uuid[])[1:array_position({path}::uuid[], {value}.context_id) - 1]))))"
    )
}

#[derive(Clone, Debug)]
pub struct RecordRelationshipFilter {
    pub field: String,
    /// The paths to the selected records; a record matches through any of
    /// them. A relationship path has one; an `owned_records` attribute has
    /// one for each relationship of its owned blueprint, and none when there
    /// are none, so it matches nothing.
    pub paths: Vec<RelationshipFilterPath>,
    pub selected_target_ids: Vec<Uuid>,
    pub match_mode: RelationshipMatch,
}

/// One relationship path a relationship filter reaches its selected records
/// through.
#[derive(Clone, Debug)]
pub struct RelationshipFilterPath {
    /// Set when the path starts by reaching back to the records that link to
    /// the searched ones; `relationship_path` then continues from those.
    pub reverse: Option<ReverseHop>,
    pub relationship_path: Vec<String>,
}

/// The first step of a path that reaches back from the searched records to
/// the records of another blueprint linking to them, such as from an order to
/// its lines through each line's `order`. A filter or term starting with one
/// tests the rest of its path and its condition on those records, and a
/// searched record matches when at least one of them meets it.
///
/// The hop stays apart from the condition it leads to, so that several
/// conditions can later be tested on the same linking record. A filter or
/// term today is such a group holding one condition.
#[derive(Clone, Debug)]
pub struct ReverseHop {
    /// The blueprint whose records link to the searched ones.
    pub blueprint_id: Uuid,
    /// Its relationship that targets the searched blueprint.
    pub field: String,
    /// Whether the reader may read every record of the blueprint. A hop they
    /// may not read through matches nothing, so search never reveals what a
    /// hidden linking record holds.
    pub readable: bool,
}

/// One hop of a tree facet's source path: a relationship of the previous
/// hop's target blueprint (the source blueprint for the first hop) and the
/// single blueprint it targets. The last hop targets the facet's nodes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipFacetHop {
    pub field: String,
    /// The blueprints the hop reaches. Only the last hop of a path may reach
    /// several, such as an item that is a product or a material; a hop that
    /// another follows has one, which the next hop starts from.
    pub target_blueprint_ids: Vec<Uuid>,
}

/// The blueprint whose hierarchy a tree facet walks: a hierarchy belongs to
/// the single blueprint of a tree facet, so it is the first of its targets.
fn hierarchy_blueprint(target_blueprint_ids: &[Uuid]) -> Uuid {
    target_blueprint_ids[0]
}

impl RelationshipFacetHop {
    /// The blueprint the next hop starts from.
    fn next_source(&self) -> Uuid {
        self.target_blueprint_ids[0]
    }
}

/// The `context_path` CTE of the context bound at `$4`, nearest first.
const FACET_CONTEXT_PATH_SQL: &str = r#"context_path AS (
        SELECT id, parent_id, 0 AS depth FROM attribute_contexts WHERE id = $4
        UNION ALL
        SELECT c.id, c.parent_id, path.depth + 1
        FROM attribute_contexts c JOIN context_path path ON c.id = path.parent_id
    )"#;

/// SQL selecting the records of blueprint `blueprint` whose relationship
/// `field`, resolved along `context_path`, targets a record in the CTE `allowed`. A
/// value counts only when no nearer context on the path has one for its
/// record, and only in the requested context without fallback. It joins
/// through the target-side relationship indexes, so its cost follows the
/// size of `allowed` rather than the whole relationship.
fn facet_sources_sql(allowed: &str, blueprint: &str, field: &str) -> String {
    format!(
        r#"SELECT source.id
           FROM {allowed}
           JOIN attribute_values av ON av.relationship_target_record_id = {allowed}.id
            AND av.active AND av.relationship_target_record_id IS NOT NULL
           JOIN attributes a ON a.id = av.attribute_id AND a.blueprint_id = {blueprint} AND a.code = {field}
           JOIN context_path path ON path.id = av.context_id
            AND (path.depth = 0 OR a.context_fallback <> 'none')
           JOIN records source ON source.id = av.record_id AND source.blueprint_id = {blueprint}
            AND source.blueprint_version = a.blueprint_version AND source.deleted_at IS NULL
           WHERE NOT EXISTS (
               SELECT 1 FROM attribute_values nearer
               JOIN context_path nearer_path ON nearer_path.id = nearer.context_id
               WHERE nearer.record_id = av.record_id AND nearer.attribute_id = av.attribute_id
                 AND nearer.active AND nearer.relationship_target_record_id IS NOT NULL
                 AND nearer_path.depth < path.depth
           )"#
    )
}

/// The cache key part naming a facet's source path.
fn facet_path_key(source_path: &[RelationshipFacetHop]) -> String {
    if source_path.is_empty() {
        return "-".to_owned();
    }
    source_path
        .iter()
        .map(|hop| hop.field.as_str())
        .collect::<Vec<_>>()
        .join(".")
}

/// Internal string operator: `value` is a JSON array of strings, any of which
/// may match exactly. Resolved from request-level shorthands such as `@me`;
/// clients cannot send it.
pub const SEARCH_FILTER_EQ_ANY: &str = "eq_any";

/// Applied in a transaction to the counts that run outside a request, on a pool
/// with no statement timeout of its own.
const SCOPE_STATEMENT_TIMEOUT: &str = "SET LOCAL statement_timeout = '30s'";

/// Applied in a transaction to statements joining a whole relationship. PostgreSQL
/// underestimates a resolved edge list as a single row and would pick nested loops
/// over it, one comparison per pair of sources and nodes.
const HASH_JOINS_ONLY: &str = "SET LOCAL enable_nestloop = off";

/// A blueprint's matching records grouped by relationship target; see
/// [`AttricatRepository::relationship_target_groups`].
#[derive(Clone, Debug)]
pub struct RelationshipTargetGroups {
    /// Every matching record.
    pub total: i64,
    /// Matching records that link to any target.
    pub linked: i64,
    pub groups: Vec<(Uuid, i64)>,
    /// More readable targets exist than `groups` holds.
    pub truncated: bool,
}

/// What narrows a search within its blueprint and version. IDs and filters
/// apply together.
#[derive(Clone, Copy)]
pub struct RecordMatching<'a> {
    /// The records a text query or tree facet resolved to, if either applies.
    pub ids: Option<&'a [Uuid]>,
    /// Evaluated inside each statement, so their matches never load into the API.
    pub filters: Option<&'a ResolvedRecordFilters>,
    /// The filters are known to match many records, so a statement can stop early
    /// and shouldn't start from their values.
    pub broad: bool,
}

impl RecordMatching<'_> {
    /// Nothing narrows the search.
    pub const ALL: Self = Self {
        ids: None,
        filters: None,
        broad: false,
    };
}

/// A search's attribute and relationship filters, resolved against its blueprint.
#[derive(Clone, Debug)]
pub struct ResolvedRecordFilters {
    pub context: SearchContext,
    pub filters: Vec<RecordSearchFilter>,
    pub relationship_filters: Vec<RecordRelationshipFilter>,
    pub text_terms: Vec<ResolvedTextTerm>,
    pub tree_facets: Vec<ResolvedTreeFacet>,
}

/// One text query term a statement can test on each record: its scalar values or
/// listed IDs, directly or through a relationship path. Global `*:` terms aren't
/// among these, as they traverse under their own budgets.
#[derive(Clone, Debug)]
pub struct ResolvedTextTerm {
    pattern: String,
    /// Whether only text values can match, so the trigram index applies.
    text_only: bool,
    attribute: Option<String>,
    /// Set for a term on a number, integer or boolean leaf, which compares the
    /// leaf's values instead of their text.
    typed: Option<TypedTermValues>,
    /// Set for a term that also matches values of [`FUZZY_SEARCH_TAG`]
    /// attributes by similarity.
    similar: Option<SimilarValues>,
    /// Relationship codes from the selected blueprint to the matched records.
    fields: Vec<String>,
    /// The blueprints at each level of the path, ending with the matched
    /// records'. A hop to a relationship with several targets reaches several.
    levels: Vec<Vec<Uuid>>,
    /// Path levels on the selected blueprint, whose records are results too.
    selected_levels: Vec<usize>,
    /// Set for an `@id` term, which matches these records instead of a value.
    ids: Option<Vec<Uuid>>,
    /// The term is another way to match the term before it, either of which
    /// suffices, such as a plain term matching through a label path.
    or_previous: bool,
    /// Set when the path starts by reaching back to the records linking to
    /// the searched ones; `fields` and `levels` then start from those.
    reverse: Option<ReverseHop>,
}

/// How a typed term compares its leaf's column: each bound with its operator,
/// bound as text and cast to the column's type.
#[derive(Clone, Debug)]
struct TypedTermValues {
    column: &'static str,
    column_type: &'static str,
    bounds: Vec<(&'static str, String)>,
}

/// The values of fuzzy-search attributes similar to a term but not containing
/// it. They are found once through the trigram index, which needs a
/// transaction's similarity threshold. Past [`MAX_SIMILAR_VALUES`], each value
/// is compared by its similarity instead.
#[derive(Clone, Debug)]
enum SimilarValues {
    Listed(Vec<String>),
    Compared(String),
}

/// The parameters each text term binds: pattern, attribute, path codes, IDs,
/// similar values, the compared similar term, two typed bounds, the
/// blueprints of each path level, then its reverse hop's.
const TEXT_TERM_PARAMETERS: usize = 8 + MAX_RELATIONSHIP_HOPS + 1 + REVERSE_HOP_PARAMETERS;

/// The parameters a reverse hop binds: its blueprint and relationship code.
/// Every filter and term binds them, with or without a hop, so each has a
/// fixed number of parameters.
const REVERSE_HOP_PARAMETERS: usize = 2;

/// A tree facet's selection: records reaching a selected node or its descendants.
#[derive(Clone, Debug)]
pub struct ResolvedTreeFacet {
    context_id: Uuid,
    selected_target_ids: Vec<Uuid>,
    target_blueprint_id: Uuid,
    hierarchy_field: Option<String>,
    /// The blueprint each hop of the source path starts from, with its field.
    hop_blueprints: Vec<Uuid>,
    hop_fields: Vec<String>,
}

impl ResolvedRecordFilters {
    /// Filters in `context` that nothing has narrowed yet.
    pub fn in_context(context: SearchContext) -> Self {
        Self {
            context,
            filters: Vec::new(),
            relationship_filters: Vec::new(),
            text_terms: Vec::new(),
            tree_facets: Vec::new(),
        }
    }

    /// Filters holding only text terms, which match in any context.
    pub fn for_text_terms(text_terms: Vec<ResolvedTextTerm>) -> Self {
        let context = SearchContext {
            ids: Vec::new(),
            codes: Vec::new(),
        };
        Self {
            text_terms,
            ..Self::in_context(context)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
            && self.relationship_filters.is_empty()
            && self.text_terms.is_empty()
            && self.tree_facets.is_empty()
    }
}

/// Binds the parameters of a [`record_filters_clause`] to any query, after all
/// of the statement's own.
macro_rules! bind_record_filters {
    ($query:expr, $filters:expr, $workspace_id:expr) => {{
        let mut query = $query;
        let filters: Option<&ResolvedRecordFilters> = $filters;
        if let Some(filters) = filters {
            query = query.bind($workspace_id).bind(&filters.context.ids);
            for filter in &filters.filters {
                query = query
                    .bind(&filter.relationship_path)
                    .bind(&filter.leaf_field)
                    .bind(&filter.value)
                    .bind(filter.reverse.as_ref().map(|hop| hop.blueprint_id))
                    .bind(filter.reverse.as_ref().map(|hop| hop.field.as_str()));
            }
            for filter in &filters.relationship_filters {
                query = query.bind(&filter.selected_target_ids);
                for path in &filter.paths {
                    query = query
                        .bind(&path.relationship_path)
                        .bind(path.reverse.as_ref().map(|hop| hop.blueprint_id))
                        .bind(path.reverse.as_ref().map(|hop| hop.field.as_str()));
                }
            }
            for term in &filters.text_terms {
                let (listed, compared) = match &term.similar {
                    Some(SimilarValues::Listed(values)) => (Some(values), None),
                    Some(SimilarValues::Compared(term)) => (None, Some(term)),
                    None => (None, None),
                };
                let bound = |index: usize| {
                    term.typed
                        .as_ref()
                        .and_then(|typed| typed.bounds.get(index))
                        .map(|(_, value)| value)
                };
                query = query
                    .bind(&term.pattern)
                    .bind(&term.attribute)
                    .bind(&term.fields)
                    .bind(&term.ids)
                    .bind(listed)
                    .bind(compared)
                    .bind(bound(0))
                    .bind(bound(1));
                for level in 0..=MAX_RELATIONSHIP_HOPS {
                    query = query.bind(term.levels.get(level).cloned().unwrap_or_default());
                }
                query = query
                    .bind(term.reverse.as_ref().map(|hop| hop.blueprint_id))
                    .bind(term.reverse.as_ref().map(|hop| hop.field.as_str()));
            }
            for facet in &filters.tree_facets {
                query = query
                    .bind(facet.context_id)
                    .bind(&facet.selected_target_ids)
                    .bind(facet.target_blueprint_id)
                    .bind(&facet.hierarchy_field)
                    .bind(&facet.hop_blueprints)
                    .bind(&facet.hop_fields);
            }
        }
        query
    }};
}

/// Which records of a blueprint a search page, count or version scope covers.
#[derive(Clone, Copy)]
pub struct RecordSearchScope<'a> {
    pub blueprint_id: Uuid,
    /// `None` covers every version.
    pub blueprint_version: Option<i64>,
    pub matching: RecordMatching<'a>,
    /// Records must carry every one of these system tags.
    pub system_tags: &'a [String],
    /// Only records on an older version than `current_blueprint_version`.
    pub outdated: bool,
    pub export_status: Option<&'a ExportStatusFilter>,
    pub data_quality: Option<DataQualityFilter>,
    pub current_blueprint_version: i64,
}

#[derive(Clone, Debug)]
pub struct RecordSearchFilter {
    pub field: String,
    /// Set when the path starts by reaching back to the records that link to
    /// the searched ones; `relationship_path` then continues from those.
    pub reverse: Option<ReverseHop>,
    pub reusable: bool,
    pub relationship_path: Vec<String>,
    pub leaf_field: String,
    pub operator: String,
    pub value_type: ValueType,
    pub value: String,
}

/// Format version of [`SortedSearchCursor`]; cursors of other versions are rejected.
const SORTED_SEARCH_CURSOR_VERSION: u8 = 4;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct SortedSearchCursor {
    version: u8,
    field: String,
    descending: bool,
    effective_source_version: Option<i64>,
    #[serde(default)]
    publication_context_id: Option<Uuid>,
    #[serde(default)]
    context_id: Option<Uuid>,
    is_null: bool,
    value: Option<String>,
    target_id: Uuid,
    id: Uuid,
}

#[derive(sqlx::FromRow)]
struct RelationshipTreeNodeRow {
    id: Uuid,
    preview: Value,
    views: Value,
    context_fallback: Value,
}

/// Table cell values by record and column path.
type TableValues = HashMap<Uuid, HashMap<String, Vec<Value>>>;
type TableLinks = HashMap<Uuid, HashMap<String, Vec<TableLink>>>;
/// Suffix path values by record and path.
type SuffixValues = HashMap<Uuid, serde_json::Map<String, Value>>;

#[derive(sqlx::FromRow)]
struct RelatedTablePreviewRow {
    source_id: Uuid,
    attribute_code: String,
    relationship_context_id: Uuid,
    relationship_context_code: String,
    id: Uuid,
    blueprint_id: Uuid,
    blueprint_version: i64,
    is_sample: bool,
    preview: Value,
    blueprint_views: Value,
    blueprint_context_fallback: Value,
}

#[derive(sqlx::FromRow)]
struct RecordLabelRow {
    id: Uuid,
    blueprint_code: String,
    preview: Value,
    blueprint_views: Value,
    blueprint_context_fallback: Value,
}

#[derive(sqlx::FromRow)]
struct IncomingRelationshipRow {
    id: Uuid,
    blueprint_code: String,
    blueprint_version: i64,
    is_sample: bool,
    created_at: DateTime<Utc>,
    preview: Value,
    blueprint_views: Value,
    blueprint_context_fallback: Value,
}

/// The scalar value types `is_set` tests besides a filter's own type.
const PRESENCE_VALUE_TYPES: &str = "'string','number','integer','boolean','date','datetime','time'";

/// How PostgreSQL may run a filter's `EXISTS` subquery.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FilterPlan {
    /// A semi-join, which can start from the value's index. It's far faster when
    /// few records match, but reads every match when many do.
    FromValue,
    /// Once per candidate record, which `OFFSET 0` forces. A page stops as soon
    /// as it's full, and candidates a text query already narrowed stay cheap.
    PerRecord,
}

/// An `EXISTS` subquery over tables with their conditions. A semi-join needs every
/// condition in `WHERE`, because PostgreSQL only considers one when outer references
/// appear nowhere else. Per record, explicit joins keep the walk in path order; left
/// to choose among this many tables, PostgreSQL finds a far slower one.
fn exists_sql(tables: &[(String, String)], condition: &str, plan: FilterPlan) -> String {
    let (first, first_condition) = &tables[0];
    match plan {
        FilterPlan::FromValue => {
            let from = tables
                .iter()
                .map(|(table, _)| table.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let conditions = tables
                .iter()
                .map(|(_, condition)| condition.as_str())
                .collect::<Vec<_>>()
                .join(" AND ");
            format!("EXISTS (SELECT 1 FROM {from} WHERE {conditions} AND {condition})")
        }
        FilterPlan::PerRecord => {
            let joins = tables[1..]
                .iter()
                .map(|(table, on)| format!("JOIN {table} ON {on}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                "EXISTS (SELECT 1 FROM {first} {joins} WHERE {first_condition} AND {condition} OFFSET 0)"
            )
        }
    }
}

/// The tables walking `hops` relationships from `e`, with the alias of the
/// record they reach. Codes come from the array parameter `path`. Each hop reads
/// its source record's pinned blueprint revision and resolves its edges for the
/// context path `context`.
fn relationship_hop_tables(
    hops: usize,
    path: usize,
    workspace: usize,
    context: usize,
) -> (Vec<(String, String)>, String) {
    let mut tables = Vec::with_capacity(hops * 4 + 2);
    let mut source = "e".to_owned();
    for hop in 1..=hops {
        let (relationship, edge, target, blueprint) = (
            format!("relationship_{hop}"),
            format!("edge_{hop}"),
            format!("target_{hop}"),
            format!("target_blueprint_{hop}"),
        );
        tables.push((
            format!("attributes {relationship}"),
            format!(
                "{relationship}.blueprint_id = {source}.blueprint_id \
                 AND {relationship}.blueprint_version = {source}.blueprint_version \
                 AND {relationship}.workspace_id = ${workspace} \
                 AND {relationship}.code = ${path}[{hop}] \
                 AND {relationship}.value_type = 'relationship'"
            ),
        ));
        tables.push((
            format!("attribute_values {edge}"),
            format!(
                "{edge}.record_id = {source}.id AND {edge}.workspace_id = ${workspace} \
                 AND {edge}.attribute_id = {relationship}.id AND {edge}.active \
                 AND {edge}.relationship_target_record_id IS NOT NULL AND {}",
                resolved_context(&edge, &relationship, &format!("${context}"))
            ),
        ));
        tables.push((
            format!("records {target}"),
            format!(
                "{target}.id = {edge}.relationship_target_record_id \
                 AND {target}.workspace_id = ${workspace} AND {target}.deleted_at IS NULL"
            ),
        ));
        tables.push((
            format!("blueprints {blueprint}"),
            format!(
                "{blueprint}.id = {target}.blueprint_id \
                 AND {blueprint}.version = {target}.blueprint_version \
                 AND ({blueprint}.code = {relationship}.target_blueprint_code \
                      OR {blueprint}.code = ANY({relationship}.target_blueprint_codes) \
                      OR ({relationship}.target_blueprint_code IS NULL \
                          AND cardinality({relationship}.target_blueprint_codes) = 0))"
            ),
        ));
        source = target;
    }
    (tables, source)
}

/// One filter's test of the leaf value `av`, against the text parameter `value`.
/// Columns and operators come from closed lists, never from the request.
fn value_comparison(filter: &RecordSearchFilter, value: usize) -> String {
    const NEVER: &str = "FALSE";
    if filter.operator == attricat_validation::saved_search::FILTER_OPERATOR_IS_SET {
        return format!(
            "(a.value_type <> '{file}' OR EXISTS (SELECT 1 FROM attribute_file_references file_reference \
              WHERE file_reference.attribute_value_id = av.id \
                AND file_reference.workspace_id = av.workspace_id))",
            file = ValueType::File.as_str()
        );
    }
    let Ok((column, column_type)) = native_sort_column(filter.value_type) else {
        return NEVER.to_owned();
    };
    let text = filter.value_type == ValueType::String;
    let ordered = !text && filter.value_type != ValueType::Boolean;
    match filter.operator.as_str() {
        "eq" if text => format!("av.{column} = ${value}"),
        "eq" => format!("av.{column} = ${value}::{column_type}"),
        SEARCH_FILTER_EQ_ANY if text => format!("${value}::jsonb ? av.{column}"),
        "contains" if text => format!("strpos(lower(av.{column}), lower(${value})) > 0"),
        "starts_with" if text => {
            format!("left(lower(av.{column}), char_length(${value})) = lower(${value})")
        }
        "gt" if ordered => format!("av.{column} > ${value}::{column_type}"),
        "gte" if ordered => format!("av.{column} >= ${value}::{column_type}"),
        "lt" if ordered => format!("av.{column} < ${value}::{column_type}"),
        "lte" if ordered => format!("av.{column} <= ${value}::{column_type}"),
        _ => NEVER.to_owned(),
    }
}

/// One attribute filter over `e`. Absence is the complement of presence, so it
/// also holds for records with no reached leaf, older revisions without the
/// field, or no attached reusable attribute. An active scalar row counts as
/// present even for empty text, zero or false; a file value is present only
/// while it references at least one file.
fn attribute_filter_sql(
    filter: &RecordSearchFilter,
    workspace: usize,
    context: usize,
    parameter: usize,
    narrowed: bool,
) -> String {
    let (path, leaf_code, value) = (parameter, parameter + 1, parameter + 2);
    let presence = filter.operator == attricat_validation::saved_search::FILTER_OPERATOR_IS_SET;
    let value_type = filter.value_type.as_str();
    let type_matches = if presence {
        format!("(a.value_type = '{value_type}' OR a.value_type IN ({PRESENCE_VALUE_TYPES}))")
    } else {
        format!("a.value_type = '{value_type}'")
    };
    let current_value = |leaf: &str| {
        (
            "attribute_values av".to_owned(),
            format!(
                "av.record_id = {leaf}.id AND av.attribute_id = a.id \
                 AND av.workspace_id = ${workspace} AND av.active \
                 AND av.relationship_target_record_id IS NULL AND {}",
                resolved_context("av", "a", &format!("${context}"))
            ),
        )
    };
    let tables = if filter.reusable {
        vec![
            (
                "attributes a".to_owned(),
                format!(
                    "a.record_id = e.id AND a.code = ${leaf_code} AND {type_matches} \
                     AND a.workspace_id = ${workspace} AND a.deleted_at IS NULL"
                ),
            ),
            (
                "reusable_attribute_revisions revision".to_owned(),
                "revision.id = a.reusable_attribute_revision_id AND revision.searchable".to_owned(),
            ),
            current_value("e"),
        ]
    } else {
        let (mut tables, leaf) =
            relationship_hop_tables(filter.relationship_path.len(), path, workspace, context);
        tables.push((
            "attributes a".to_owned(),
            format!(
                "a.blueprint_id = {leaf}.blueprint_id \
                 AND a.blueprint_version = {leaf}.blueprint_version \
                 AND a.workspace_id = ${workspace} AND a.code = ${leaf_code} \
                 AND a.deleted_at IS NULL AND {type_matches}"
            ),
        ));
        tables.push(current_value(&leaf));
        tables
    };
    let absence = presence && filter.value == "false";
    // An anti-join reads every value, where checking per record stops at the first.
    let plan = if !absence && !narrowed {
        FilterPlan::FromValue
    } else {
        FilterPlan::PerRecord
    };
    let exists = exists_sql(&tables, &value_comparison(filter, value), plan);
    if absence {
        format!("NOT {exists}")
    } else {
        exists
    }
}

/// The parameters of one text term starting at `parameter`, in
/// [`TEXT_TERM_PARAMETERS`] order.
struct TextTermParameters {
    pattern: usize,
    attribute: usize,
    fields: usize,
    ids: usize,
    listed_similar: usize,
    compared_similar: usize,
    bounds: usize,
    levels: usize,
    reverse: usize,
}

impl TextTermParameters {
    const fn new(parameter: usize) -> Self {
        Self {
            pattern: parameter,
            attribute: parameter + 1,
            fields: parameter + 2,
            ids: parameter + 3,
            listed_similar: parameter + 4,
            compared_similar: parameter + 5,
            bounds: parameter + 6,
            levels: parameter + 8,
            reverse: parameter + 8 + MAX_RELATIONSHIP_HOPS + 1,
        }
    }

    /// The parameter holding the blueprints of path level `level`, from 0.
    const fn level(&self, level: usize) -> usize {
        self.levels + level
    }
}

/// One text term over `e`, from parameter `parameter` (see
/// [`TEXT_TERM_PARAMETERS`]). A path walks every active edge, in any context,
/// and each level on the selected blueprint counts as a result.
fn text_term_sql(
    term: &ResolvedTextTerm,
    workspace: usize,
    parameter: usize,
    plan: FilterPlan,
) -> String {
    let parameters = TextTermParameters::new(parameter);
    let branches = term
        .selected_levels
        .iter()
        .map(|&start| {
            let mut tables = Vec::new();
            let mut leaf = "e".to_owned();
            for level in start..term.fields.len() {
                let (edge, relationship, target) = (
                    format!("term_edge_{level}"),
                    format!("term_relationship_{level}"),
                    format!("term_target_{level}"),
                );
                tables.push((
                    format!("attribute_values {edge}"),
                    format!(
                        "{edge}.record_id = {leaf}.id AND {edge}.workspace_id = ${workspace} \
                         AND {edge}.active AND {edge}.relationship_target_record_id IS NOT NULL"
                    ),
                ));
                tables.push((
                    format!("attributes {relationship}"),
                    format!(
                        "{relationship}.id = {edge}.attribute_id \
                         AND {relationship}.workspace_id = ${workspace} \
                         AND {relationship}.deleted_at IS NULL \
                         AND {relationship}.value_type = 'relationship' \
                         AND {relationship}.code = ${}[{}]",
                        parameters.fields,
                        level + 1
                    ),
                ));
                tables.push((
                    format!("records {target}"),
                    format!(
                        "{target}.id = {edge}.relationship_target_record_id \
                         AND {target}.workspace_id = ${workspace} \
                         AND {target}.deleted_at IS NULL \
                         AND {target}.blueprint_id = ANY(${}::uuid[])",
                        parameters.level(level + 1)
                    ),
                ));
                leaf = target;
            }
            if term.ids.is_some() {
                let matches = format!("{leaf}.id = ANY(${}::uuid[])", parameters.ids);
                return if tables.is_empty() {
                    matches
                } else {
                    exists_sql(&tables, &matches, plan)
                };
            }
            if plan == FilterPlan::FromValue && start < term.fields.len() {
                return text_term_from_matches(term, start, workspace, parameter);
            }
            tables.push((
                "attribute_values term_value".to_owned(),
                format!(
                    "term_value.record_id = {leaf}.id AND term_value.workspace_id = ${workspace} \
                     AND term_value.active AND term_value.relationship_target_record_id IS NULL"
                ),
            ));
            tables.push((
                "attributes term_attribute".to_owned(),
                format!(
                    "term_attribute.id = term_value.attribute_id \
                     AND term_attribute.workspace_id = ${workspace} \
                     AND term_attribute.deleted_at IS NULL{}",
                    text_term_attribute(term, &parameters)
                ),
            ));
            exists_sql(&tables, &text_term_value_matches(term, &parameters), plan)
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    let condition = format!("({branches})");
    match &term.reverse {
        // The path from the linking records is walked in any context, as the
        // rest of a term's path is.
        Some(hop) => reverse_hop_sql(hop, &condition, workspace, parameters.reverse, None, plan),
        None => condition,
    }
}

/// `condition`, which tests the records a reverse hop reaches as `e`, turned
/// into a test of the searched records `e`: one of the records linking to them
/// through the hop meets it. Its parameters start at `parameter`, in
/// [`REVERSE_HOP_PARAMETERS`] order. Edges resolve for the context path
/// `context`, or in any context without one. Deleted linking records and
/// inactive edges never count, and a hop the reader may not read through
/// matches nothing.
fn reverse_hop_sql(
    hop: &ReverseHop,
    condition: &str,
    workspace: usize,
    parameter: usize,
    context: Option<usize>,
    plan: FilterPlan,
) -> String {
    if !hop.readable {
        return "FALSE".to_owned();
    }
    let (blueprint, field) = (parameter, parameter + 1);
    let edge_context = context
        .map(|context| {
            format!(
                " AND {}",
                resolved_context(
                    "reverse_edge",
                    "reverse_relationship",
                    &format!("${context}")
                )
            )
        })
        .unwrap_or_default();
    let relationship = |source: &str| {
        format!(
            "reverse_relationship.id = reverse_edge.attribute_id \
             AND reverse_relationship.blueprint_id = {source}.blueprint_id \
             AND reverse_relationship.blueprint_version = {source}.blueprint_version \
             AND reverse_relationship.workspace_id = ${workspace} \
             AND reverse_relationship.deleted_at IS NULL \
             AND reverse_relationship.value_type = 'relationship' \
             AND reverse_relationship.code = ${field}"
        )
    };
    // The linking record is `e` again inside, so the condition reads as it
    // would on the searched blueprint.
    match plan {
        FilterPlan::FromValue => format!(
            "e.id IN (SELECT reverse_edge.relationship_target_record_id FROM records e \
             JOIN attribute_values reverse_edge ON reverse_edge.record_id = e.id \
              AND reverse_edge.workspace_id = ${workspace} AND reverse_edge.active \
              AND reverse_edge.relationship_target_record_id IS NOT NULL \
             JOIN attributes reverse_relationship ON {}{edge_context} \
             WHERE e.workspace_id = ${workspace} AND e.deleted_at IS NULL \
               AND e.blueprint_id = ${blueprint}::uuid AND {condition})",
            relationship("e")
        ),
        FilterPlan::PerRecord => format!(
            "EXISTS (SELECT 1 FROM attribute_values reverse_edge \
             JOIN records reverse_source ON reverse_source.id = reverse_edge.record_id \
              AND reverse_source.workspace_id = ${workspace} \
              AND reverse_source.deleted_at IS NULL \
              AND reverse_source.blueprint_id = ${blueprint}::uuid \
             JOIN attributes reverse_relationship ON {} \
             WHERE reverse_edge.relationship_target_record_id = e.id \
               AND reverse_edge.workspace_id = ${workspace} AND reverse_edge.active{edge_context} \
               AND EXISTS (SELECT 1 FROM records e WHERE e.id = reverse_source.id AND {condition}) \
             OFFSET 0)",
            relationship("reverse_source")
        ),
    }
}

/// The condition limiting a text term to the attribute it names, if any.
fn text_term_attribute(term: &ResolvedTextTerm, parameters: &TextTermParameters) -> String {
    match term.attribute {
        Some(_) => format!(" AND term_attribute.code = ${}", parameters.attribute),
        None => String::new(),
    }
}

/// Whether `term_value`, of `term_attribute`, matches a text term. A typed term
/// compares its leaf's column, so the per-attribute value indexes serve it; the
/// operators come from the parsed bounds, and the bounds are parameters.
fn text_term_value_matches(term: &ResolvedTextTerm, parameters: &TextTermParameters) -> String {
    if let Some(TypedTermValues {
        column,
        column_type,
        bounds,
    }) = &term.typed
    {
        let mut condition = format!("term_value.{column} IS NOT NULL");
        for (index, (operator, _)) in bounds.iter().enumerate() {
            write!(
                condition,
                " AND term_value.{column} {operator} ${}::{column_type}",
                parameters.bounds + index
            )
            .expect("writing to a string");
        }
        return condition;
    }
    let value = if term.text_only {
        "term_value.value_text"
    } else {
        "COALESCE(term_value.value_text, term_value.value_number::text, \
         term_value.value_integer::text, term_value.value_boolean::text, \
         term_value.value_date::text, term_value.value_datetime::text, \
         term_value.value_time::text)"
    };
    let contains = format!("{value} ILIKE ${}", parameters.pattern);
    let similar = match &term.similar {
        None => return contains,
        Some(SimilarValues::Listed(_)) => format!(
            "term_value.value_text = ANY(${}::text[])",
            parameters.listed_similar
        ),
        Some(SimilarValues::Compared(_)) => format!(
            "word_similarity(${}, term_value.value_text) >= {FUZZY_WORD_SIMILARITY}",
            parameters.compared_similar
        ),
    };
    format!("({contains} OR (term_attribute.tags ? '{FUZZY_SEARCH_TAG}' AND {similar}))")
}

/// A text term's path from level `start`, walked backwards from the matching values
/// or listed IDs. PostgreSQL can't estimate a pattern, so left to choose it would
/// start from the far larger set of edges.
fn text_term_from_matches(
    term: &ResolvedTextTerm,
    start: usize,
    workspace: usize,
    parameter: usize,
) -> String {
    let parameters = TextTermParameters::new(parameter);
    let matches = if term.ids.is_some() {
        format!("SELECT unnest(${}::uuid[]) AS record_id", parameters.ids)
    } else {
        format!(
            "SELECT term_value.record_id FROM records term_record \
             JOIN attribute_values term_value ON term_value.record_id = term_record.id \
             JOIN attributes term_attribute ON term_attribute.id = term_value.attribute_id \
              AND term_attribute.workspace_id = ${workspace} AND term_attribute.deleted_at IS NULL{} \
             WHERE term_record.workspace_id = ${workspace} AND term_record.deleted_at IS NULL \
               AND term_record.blueprint_id = ANY(${}::uuid[]) \
               AND term_value.workspace_id = ${workspace} AND term_value.active \
               AND term_value.relationship_target_record_id IS NULL \
               AND {}",
            text_term_attribute(term, &parameters),
            parameters.level(term.fields.len()),
            text_term_value_matches(term, &parameters)
        )
    };
    let mut reached = "term_matches.record_id".to_owned();
    let mut joins = String::new();
    for level in (start..term.fields.len()).rev() {
        let (target, edge, relationship) = (
            format!("term_target_{level}"),
            format!("term_edge_{level}"),
            format!("term_relationship_{level}"),
        );
        write!(
            joins,
            " JOIN records {target} ON {target}.id = {reached} \
              AND {target}.workspace_id = ${workspace} AND {target}.deleted_at IS NULL \
              AND {target}.blueprint_id = ANY(${target_level}::uuid[]) \
             JOIN attribute_values {edge} ON {edge}.relationship_target_record_id = {target}.id \
              AND {edge}.workspace_id = ${workspace} AND {edge}.active \
             JOIN attributes {relationship} ON {relationship}.id = {edge}.attribute_id \
              AND {relationship}.workspace_id = ${workspace} \
              AND {relationship}.deleted_at IS NULL \
              AND {relationship}.value_type = 'relationship' \
              AND {relationship}.code = ${fields}[{field}]",
            target_level = parameters.level(level + 1),
            fields = parameters.fields,
            field = level + 1,
        )
        .expect("writing to a string");
        reached = format!("{edge}.record_id");
    }
    format!(
        "e.id IN (WITH term_matches AS MATERIALIZED ({matches}) \
         SELECT {reached} FROM term_matches{joins})"
    )
}

/// One tree facet selection over `e`, from parameter `parameter`: context, selected
/// nodes, target blueprint, hierarchy field, hop blueprints and hop fields. It walks
/// down from the selection and back along the path through the target-side indexes,
/// so its cost follows the size of the selected subtrees.
fn tree_facet_sql(facet: &ResolvedTreeFacet, parameter: usize) -> String {
    let (context, selected, target, hierarchy, blueprints, fields) = (
        parameter,
        parameter + 1,
        parameter + 2,
        parameter + 3,
        parameter + 4,
        parameter + 5,
    );
    let context_path = FACET_CONTEXT_PATH_SQL.replace("$4", &format!("${context}"));
    let subtree = facet_sources_sql("allowed", &format!("${target}"), &format!("${hierarchy}"));
    let mut reached = "allowed".to_owned();
    let mut hops = String::new();
    for hop in (0..facet.hop_fields.len()).rev() {
        let sources = facet_sources_sql(
            &reached,
            &format!("${blueprints}[{}]", hop + 1),
            &format!("${fields}[{}]", hop + 1),
        );
        write!(hops, ", hop_{hop} AS ({sources})").expect("writing to a string");
        reached = format!("hop_{hop}");
    }
    format!(
        "e.id IN (WITH RECURSIVE {context_path}, allowed AS (\
           SELECT unnest(${selected}::uuid[]) AS id UNION {subtree}\
         ){hops} SELECT id FROM {reached})"
    )
}

/// One `AND` condition per filter restricting `e`, or nothing without filters.
/// Each stays correlated to `e`, so PostgreSQL can start from whichever side is
/// smaller and a page can stop early. Parameters start at `first_parameter`,
/// past the statement's own, and are bound with [`bind_record_filters`]:
/// workspace and context path, then each filter's own in order.
fn record_filters_clause(matching: RecordMatching<'_>, first_parameter: usize) -> String {
    let Some(filters) = matching.filters else {
        return String::new();
    };
    let narrowed = matching.broad
        || matching.ids.is_some()
        || !filters.text_terms.is_empty()
        || !filters.tree_facets.is_empty();
    let (workspace, context) = (first_parameter, first_parameter + 1);
    let mut next = first_parameter + 2;
    let mut conditions = Vec::new();
    let filter_plan = if narrowed {
        FilterPlan::PerRecord
    } else {
        FilterPlan::FromValue
    };
    for filter in &filters.filters {
        let condition = attribute_filter_sql(filter, workspace, context, next, narrowed);
        conditions.push(match &filter.reverse {
            Some(hop) => reverse_hop_sql(
                hop,
                &condition,
                workspace,
                next + 3,
                Some(context),
                filter_plan,
            ),
            None => condition,
        });
        next += 3 + REVERSE_HOP_PARAMETERS;
    }
    for filter in &filters.relationship_filters {
        let selected = next;
        next += 1;
        // Each path's tables and parameters, in the order they are bound.
        let paths: Vec<_> = filter
            .paths
            .iter()
            .map(|path| {
                let first = next;
                next += 1 + REVERSE_HOP_PARAMETERS;
                let (tables, _) = relationship_hop_tables(
                    path.relationship_path.len(),
                    first,
                    workspace,
                    context,
                );
                (path, first, tables)
            })
            .collect();
        // `all` tests each selected record on its own, so through a reverse
        // hop different linking records may cover different ones.
        let targets: Vec<String> = match filter.match_mode {
            RelationshipMatch::Any => vec![format!("= ANY(${selected}::uuid[])")],
            RelationshipMatch::All => (1..=filter.selected_target_ids.len())
                .map(|index| format!("= (${selected}::uuid[])[{index}]"))
                .collect(),
        };
        let condition = targets
            .iter()
            .map(|target| {
                let reached = paths
                    .iter()
                    .map(|(path, first, tables)| {
                        let last_edge = format!("edge_{}", path.relationship_path.len());
                        let reaches = exists_sql(
                            tables,
                            &format!("{last_edge}.relationship_target_record_id {target}"),
                            filter_plan,
                        );
                        match &path.reverse {
                            Some(hop) => reverse_hop_sql(
                                hop,
                                &reaches,
                                workspace,
                                first + 1,
                                Some(context),
                                filter_plan,
                            ),
                            None => reaches,
                        }
                    })
                    .collect::<Vec<_>>();
                if reached.is_empty() {
                    "FALSE".to_owned()
                } else {
                    format!("({})", reached.join(" OR "))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        conditions.push(format!("({condition})"));
    }
    for term in &filters.text_terms {
        let plan = if matching.broad {
            FilterPlan::PerRecord
        } else {
            FilterPlan::FromValue
        };
        let condition = text_term_sql(term, workspace, next, plan);
        match conditions.pop() {
            Some(previous) if term.or_previous => {
                conditions.push(format!("({previous} OR {condition})"));
            }
            previous => {
                conditions.extend(previous);
                conditions.push(condition);
            }
        }
        next += TEXT_TERM_PARAMETERS;
    }
    for facet in &filters.tree_facets {
        conditions.push(tree_facet_sql(facet, next));
        next += 6;
    }
    conditions
        .iter()
        .map(|condition| format!("AND {condition}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The CTEs `{chosen}` and `{edges}(source_id, target_id)` of one relationship field,
/// after a `context_path` CTE. `sources` narrows the sources with a join on
/// `av.record_id`, `version` adds a condition on `source`, and `target` selects
/// targets. Choosing each source's context in one sorted pass, rather than with a
/// per-source LATERAL subquery, keeps this a few index scans and hash joins whose row
/// counts the planner estimates well.
fn resolved_edges_sql(
    [chosen, edges]: [&str; 2],
    blueprint: &str,
    field: &str,
    sources: &str,
    version: &str,
    target: &str,
) -> String {
    format!(
        r#"{chosen} AS (
                    SELECT DISTINCT ON (av.record_id) av.record_id, av.attribute_id, av.context_id
                    FROM attributes a
                    JOIN context_path path ON path.depth = 0 OR a.context_fallback <> 'none'
                    JOIN attribute_values av ON av.attribute_id = a.id AND av.context_id = path.id
                     AND av.active AND av.relationship_target_record_id IS NOT NULL
                    {sources}
                    JOIN records source ON source.id = av.record_id AND source.blueprint_id = {blueprint}
                     AND source.blueprint_version = a.blueprint_version AND source.deleted_at IS NULL
                    WHERE a.blueprint_id = {blueprint} AND a.code = {field}
                      {version}
                    ORDER BY av.record_id, path.depth
                ), {edges}(source_id, target_id) AS (
                    SELECT DISTINCT {chosen}.record_id, av.relationship_target_record_id
                    FROM {chosen}
                    JOIN attribute_values av ON av.record_id = {chosen}.record_id
                     AND av.attribute_id = {chosen}.attribute_id AND av.context_id = {chosen}.context_id
                     AND av.active AND av.relationship_target_record_id IS NOT NULL
                    JOIN records target ON target.id = av.relationship_target_record_id
                    WHERE {target} AND target.deleted_at IS NULL
                )"#
    )
}

/// `(node, member)` pairs of each node and everything under it, once each even when
/// the hierarchy has several parents or a cycle.
fn subtree_pairs(
    nodes: &[Uuid],
    children_by_parent: &HashMap<Uuid, Vec<Uuid>>,
) -> Vec<(Uuid, Uuid)> {
    let mut pairs = Vec::new();
    for &node in nodes {
        let mut visited = HashSet::new();
        let mut pending = vec![node];
        while let Some(member) = pending.pop() {
            if visited.insert(member) {
                pairs.push((node, member));
                pending.extend(children_by_parent.get(&member).into_iter().flatten());
            }
        }
    }
    pairs
}

/// The IDs from a root down to `node`'s parent, along the shortest way up and
/// the lowest parent IDs among equally short ones. A node that reaches no
/// root, because every way up loops, follows its lowest parents until one
/// repeats.
fn ancestor_path(parents_by_child: &HashMap<Uuid, Vec<Uuid>>, node: Uuid) -> Vec<Uuid> {
    let sorted_parents = |child: &Uuid| {
        let mut parents = parents_by_child.get(child).cloned().unwrap_or_default();
        parents.sort_unstable();
        parents
    };
    let mut child_of: HashMap<Uuid, Uuid> = HashMap::new();
    let mut queue = VecDeque::from([node]);
    let mut seen = HashSet::from([node]);
    let mut root = None;
    while let Some(current) = queue.pop_front() {
        if current != node && !parents_by_child.contains_key(&current) {
            root = Some(current);
            break;
        }
        for parent in sorted_parents(&current) {
            if seen.insert(parent) {
                child_of.insert(parent, current);
                queue.push_back(parent);
            }
        }
    }
    let mut path = Vec::new();
    match root {
        Some(root) => {
            let mut current = root;
            while current != node {
                path.push(current);
                current = child_of[&current];
            }
        }
        None => {
            let mut seen = HashSet::from([node]);
            let mut current = node;
            while let Some(&parent) = sorted_parents(&current).first() {
                if !seen.insert(parent) {
                    break;
                }
                path.push(parent);
                current = parent;
            }
            path.reverse();
        }
    }
    path
}

/// Rewrites each `$n` placeholder of `sql` to `$map(n)`.
fn renumber_parameters(sql: &str, map: impl Fn(usize) -> usize) -> String {
    let mut renumbered = String::with_capacity(sql.len() + 16);
    let mut chars = sql.char_indices().peekable();
    while let Some((_, character)) = chars.next() {
        if character != '$' {
            renumbered.push(character);
            continue;
        }
        let mut digits = String::new();
        while let Some((_, digit)) = chars.peek().filter(|(_, next)| next.is_ascii_digit()) {
            digits.push(*digit);
            chars.next();
        }
        match digits.parse::<usize>() {
            Ok(parameter) => {
                renumbered.push('$');
                renumbered.push_str(&map(parameter).to_string());
            }
            Err(_) => {
                renumbered.push('$');
                renumbered.push_str(&digits);
            }
        }
    }
    renumbered
}

impl AttricatRepository {
    /// The [`SearchContext`] of the context `code`, or `None` when it does not exist.
    pub async fn search_context(
        &self,
        code: &str,
    ) -> Result<Option<SearchContext>, RepositoryError> {
        let Some(requested) = self.get_context_by_code(code).await? else {
            return Ok(None);
        };
        let tree = match self.cached_context_tree().await? {
            Some(tree) => tree,
            None => {
                let mut connection = self.pool.acquire().await?;
                std::sync::Arc::new(
                    super::record_values::ContextTree::load(&mut connection, self.workspace_id.0)
                        .await?,
                )
            }
        };
        SearchContext::in_tree(&tree, requested.id).map(Some)
    }

    pub async fn list_previews(
        &self,
        blueprint_code: &str,
        related_from: Uuid,
        relationship: &str,
        limit: i64,
        cursor: Option<Uuid>,
    ) -> Result<RecordPreviewPage, RepositoryError> {
        let context_fallback_target = context_fallback_column("target");
        validate_code(blueprint_code)?;
        validate_code(relationship)?;
        let rows = sqlx::query_as::<_, RecordPreviewRow>(
            AssertSqlSafe(format!(r#"SELECT target.id, target.blueprint_version, ('attricat.sample'=ANY(target.system_tags)) AS is_sample, target.system_tags, target.created_at, target.projections -> 'preview' AS preview,
                      b.views AS blueprint_views,
                      {context_fallback_target} AS blueprint_context_fallback
               FROM attribute_values av
               JOIN records source ON source.id = av.record_id
                AND source.workspace_id = $6 AND source.deleted_at IS NULL
               JOIN attributes a ON a.id = av.attribute_id
                AND a.workspace_id = $6 AND a.deleted_at IS NULL
               JOIN records target ON target.id = av.relationship_target_record_id
               JOIN blueprints b ON b.id = target.blueprint_id AND b.version = target.blueprint_version
               WHERE av.record_id = $1
                 AND av.workspace_id = $6
                 AND a.workspace_id = $6
                 AND a.code = $2
                 AND av.relationship_target_record_id IS NOT NULL
                  AND av.active
                 AND ($3::uuid IS NULL OR av.relationship_target_record_id > $3)
                 AND target.workspace_id = $6 AND target.deleted_at IS NULL
                 AND b.workspace_id = $6 AND b.code = $4
               ORDER BY target.id
               LIMIT $5"#)),
        )
        .bind(related_from)
        .bind(relationship)
        .bind(cursor)
        .bind(blueprint_code)
        .bind(limit + 1)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        let mut items: Vec<_> = rows
            .into_iter()
            .map(|row| record_preview(row, &label_paths))
            .collect();
        let next_cursor = next_page_cursor(&mut items, limit, |item| item.id);
        Ok(RecordPreviewPage { items, next_cursor })
    }

    /// Display labels of the live records among `record_ids`, in ID order.
    /// Callers authorize the IDs first; unknown and deleted IDs are omitted.
    pub async fn record_labels(
        &self,
        record_ids: &[Uuid],
    ) -> Result<Vec<RecordLabel>, RepositoryError> {
        let context_fallback_e = context_fallback_column("e");
        if record_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, RecordLabelRow>(AssertSqlSafe(format!(
            r#"SELECT e.id, b.code AS blueprint_code, e.projections -> 'preview' AS preview,
                      b.views AS blueprint_views,
                      {context_fallback_e} AS blueprint_context_fallback
               FROM records e
               JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                AND b.workspace_id = $2
               WHERE e.workspace_id = $2 AND e.deleted_at IS NULL AND e.id = ANY($1)
               ORDER BY e.id"#
        )))
        .bind(record_ids)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| RecordLabel {
                id: row.id,
                blueprint_code: row.blueprint_code,
                display: super::record_projection::display_labels(
                    &super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
                    &row.blueprint_views,
                    &row.blueprint_context_fallback,
                ),
            })
            .collect())
    }

    /// The relationship fields whose active values on live records target
    /// `record_id`, with the number of distinct source records per field,
    /// so a caller can find every incoming edge without naming selectors.
    pub async fn incoming_relationship_fields(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<IncomingRelationshipField>, RepositoryError> {
        self.get_record(record_id)
            .await?
            .ok_or(RepositoryError::NotFound("record"))?;
        Ok(sqlx::query_as::<_, (String, String, i64)>(
            r#"SELECT b.code, a.code, COUNT(DISTINCT source.id)
               FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id
                AND a.workspace_id = $2 AND a.deleted_at IS NULL
                AND a.value_type = 'relationship'
               JOIN records source ON source.id = av.record_id
                AND source.workspace_id = $2 AND source.deleted_at IS NULL
               JOIN blueprints b ON b.id = source.blueprint_id
                AND b.version = source.blueprint_version AND b.workspace_id = $2
               WHERE av.workspace_id = $2 AND av.active
                 AND av.relationship_target_record_id = $1
               GROUP BY b.code, a.code
               ORDER BY b.code, a.code"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(
            |(source_blueprint, field, source_count)| IncomingRelationshipField {
                source_blueprint,
                field,
                source_count,
            },
        )
        .collect())
    }

    pub async fn incoming_relationships(
        &self,
        record_id: Uuid,
        relationships: Vec<IncomingRelationshipSelector>,
        limit: i64,
        cursor: Option<(DateTime<Utc>, Uuid)>,
    ) -> Result<IncomingRelationshipsPage, RepositoryError> {
        let context_fallback_source = context_fallback_column("source");
        self.get_record(record_id)
            .await?
            .ok_or(RepositoryError::NotFound("record"))?;
        for relationship in &relationships {
            validate_code(&relationship.source_blueprint)?;
            validate_code(&relationship.field)?;
        }
        let selectors = serde_json::to_value(relationships)
            .map_err(|error| RepositoryError::SearchInvariant(error.to_string()))?;
        let (cursor_created_at, cursor_id) = cursor.unzip();
        let rows = sqlx::query_as::<_, IncomingRelationshipRow>(
            AssertSqlSafe(format!(r#"SELECT source.id, b.code AS blueprint_code, source.blueprint_version,
                      ('attricat.sample'=ANY(source.system_tags)) AS is_sample, source.created_at, source.projections -> 'preview' AS preview,
                      b.views AS blueprint_views,
                      {context_fallback_source} AS blueprint_context_fallback
               FROM records source
               JOIN blueprints b ON b.id = source.blueprint_id AND b.version = source.blueprint_version
               WHERE source.workspace_id = $6 AND source.deleted_at IS NULL
                 AND b.workspace_id = $6
                 AND EXISTS (
                     SELECT 1
                     FROM attribute_values av
                     JOIN attributes a ON a.id = av.attribute_id
                      AND a.workspace_id = $6 AND a.deleted_at IS NULL
                     JOIN LATERAL jsonb_to_recordset($2::jsonb)
                         AS selector(source_blueprint text, field text)
                         ON selector.source_blueprint = b.code AND selector.field = a.code
                     WHERE av.record_id = source.id
                       AND av.workspace_id = $6
                       AND av.relationship_target_record_id = $1
                       AND av.active
                       AND a.value_type = 'relationship'
                 )
                 AND ($3::timestamptz IS NULL OR (source.created_at, source.id) > ($3, $4))
               ORDER BY source.created_at, source.id
               LIMIT $5"#)),
        )
        .bind(record_id)
        .bind(selectors)
        .bind(cursor_created_at)
        .bind(cursor_id)
        .bind(limit + 1)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        let mut items: Vec<_> = rows
            .into_iter()
            .map(|row| incoming_relationship_item(row, &label_paths))
            .collect();
        let next_cursor = next_page_cursor(&mut items, limit, |item| {
            encode_search_cursor(item.created_at, item.id)
        });
        // Advance the cursor over the fetched page, including hidden rows, so
        // a scoped reader can continue past a page with no readable sources.
        let ids = items.iter().map(|item| item.id).collect::<Vec<_>>();
        if let Some(readable) = self.actor_readable_record_ids(&ids).await? {
            items.retain(|item| readable.contains(&item.id));
        }
        Ok(IncomingRelationshipsPage {
            items: items
                .into_iter()
                .map(|item| IncomingRelationshipItem {
                    id: item.id,
                    blueprint_code: item.blueprint_code,
                    blueprint_version: item.blueprint_version,
                    is_sample: item.is_sample,
                    display: item.display,
                })
                .collect(),
            next_cursor,
        })
    }

    pub async fn search_record_previews(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
        cursor: Option<(DateTime<Utc>, Uuid)>,
    ) -> Result<(Vec<RecordPreview>, Option<String>), RepositoryError> {
        let context_fallback_e = context_fallback_column("e");
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let export_status_sql = record_filter_clauses(11, export_status, data_quality);
        let filters_sql = record_filters_clause(matching, 12);
        let sql = format!(
            r#"SELECT e.id, e.blueprint_version, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.system_tags, e.created_at, e.projections -> 'preview' AS preview,
                      b.views AS blueprint_views,
                      {context_fallback_e} AS blueprint_context_fallback
                FROM records e
                JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                WHERE e.workspace_id = $10
                  AND e.blueprint_id = $1
                  AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                 AND e.deleted_at IS NULL
                  AND (
                      $3::timestamptz IS NULL
                      OR (e.created_at, e.id) > ($3, $4)
                   )
                  AND ($5::uuid[] IS NULL OR e.id = ANY($5))
                  {filters_sql}
                  AND ($6::text[] IS NULL OR e.system_tags @> $6)
                  {export_status_sql}
                  AND (NOT $7 OR e.blueprint_version <> $8)
                 ORDER BY e.created_at, e.id
                 LIMIT $9"#
        );
        let (cursor_created_at, cursor_id) = cursor.unzip();
        let rows = bind_record_filters!(
            sqlx::query_as::<_, RecordPreviewRow>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(cursor_created_at)
                .bind(cursor_id)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(limit + 1)
                .bind(self.workspace_id.0)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        let mut items: Vec<_> = rows
            .into_iter()
            .map(|row| record_preview(row, &label_paths))
            .collect();
        let next_cursor = next_page_cursor(&mut items, limit, |item| {
            encode_search_cursor(item.created_at, item.id)
        });
        Ok((items, next_cursor))
    }

    /// Counts matching records up to `limit`, so broad searches never scan the entire catalog.
    pub async fn count_record_previews(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
    ) -> Result<i64, RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let (records, matching_sql) = matching_records(matching.ids.is_some(), 3);
        let export_status_sql = record_filter_clauses(9, export_status, data_quality);
        let filters_sql = record_filters_clause(matching, 10);
        let sql = format!(
            r#"SELECT COUNT(*)
                 FROM (
                    SELECT 1
                      FROM {records}
                     WHERE e.workspace_id = $8
                       AND e.blueprint_id = $1
                       AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                       AND e.deleted_at IS NULL
                       {matching_sql}
                       {filters_sql}
                       AND ($4::text[] IS NULL OR e.system_tags @> $4)
                       {export_status_sql}
                       AND (NOT $5 OR e.blueprint_version <> $6)
                     LIMIT $7
                 ) matches"#,
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(limit)
                .bind(self.workspace_id.0)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Counts up to `limit` of a blueprint's matching records, within
    /// [`SCOPE_STATEMENT_TIMEOUT`] for callers without a request's time limit.
    pub async fn count_matching_records(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<i64, RepositoryError> {
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT 1 {} LIMIT $5) matches",
            matching_records_from(matching)
        );
        let mut transaction = self.pool.begin().await?;
        sqlx::query(SCOPE_STATEMENT_TIMEOUT)
            .execute(&mut *transaction)
            .await?;
        let count = bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(count)
    }

    /// How many of a blueprint's first `sample` records match, checked one by one.
    /// It tells a broad search from a narrow one for the cost of a few lookups.
    pub async fn sampled_match_count(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        sample: i64,
    ) -> Result<i64, RepositoryError> {
        let matching = RecordMatching {
            broad: true,
            ..matching
        };
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT e.* FROM records e \
              WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2) \
                AND e.workspace_id = $3 AND e.deleted_at IS NULL LIMIT $4) e \
              WHERE ($5::uuid[] IS NULL OR e.id = ANY($5)) {}",
            record_filters_clause(matching, 6)
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(sample)
                .bind(matching.ids),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Up to `limit` of a blueprint's matching records with their versions, in no
    /// particular order, so a broad search stops as soon as it has them.
    pub async fn first_matching_records(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<Vec<(Uuid, i64)>, RepositoryError> {
        let sql = format!(
            "SELECT e.id, e.blueprint_version {} LIMIT $5",
            matching_records_from(matching)
        );
        Ok(bind_record_filters!(
            // Planned for its values each time: a cached generic plan can't see that a
            // pattern is rare.
            sqlx::query_as::<_, (Uuid, i64)>(AssertSqlSafe(sql.as_str()))
                .persistent(false)
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Up to `limit` of a blueprint's matching records, lowest IDs first.
    pub async fn matching_record_ids(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        limit: i64,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let sql = format!(
            "SELECT e.id {} ORDER BY e.id LIMIT $5",
            matching_records_from(matching)
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, Uuid>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind(self.workspace_id.0)
                .bind(limit),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    async fn search_result_versions(
        &self,
        scope: RecordSearchScope<'_>,
    ) -> Result<Vec<i64>, RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let export_status_sql = record_filter_clauses(8, export_status, data_quality);
        let matches = result_version_matches(matching, &export_status_sql, 9);
        let sql = format!(
            r#"SELECT version.version
                 FROM blueprints version
                WHERE version.id = $1
                  AND ($2::bigint IS NULL OR version.version = $2)
                  AND version.workspace_id = $3
                  AND EXISTS (SELECT 1 {matches} AND e.blueprint_version = version.version)
                ORDER BY version.version DESC
                LIMIT {MAX_RESULT_VERSIONS}"#,
        );
        Ok(bind_record_filters!(
            sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// [`Self::search_result_versions`] and, with `count_limit`,
    /// [`Self::count_record_previews`] over the same matches in one statement,
    /// each stopping as soon as it has its answer.
    pub async fn search_result_versions_and_count(
        &self,
        scope: RecordSearchScope<'_>,
        count_limit: Option<i64>,
    ) -> Result<(Vec<i64>, Option<i64>), RepositoryError> {
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        let Some(count_limit) = count_limit else {
            return Ok((
                self.search_result_versions(RecordSearchScope {
                    blueprint_id,
                    blueprint_version,
                    matching,
                    system_tags,
                    outdated,
                    export_status,
                    data_quality,
                    current_blueprint_version,
                })
                .await?,
                None,
            ));
        };
        validate_system_tag_filter(system_tags)?;
        let export_status_sql = record_filter_clauses(9, export_status, data_quality);
        let matches = result_version_matches(matching, &export_status_sql, 10);
        let sql = format!(
            r#"SELECT ARRAY(
                          SELECT version.version
                            FROM blueprints version
                           WHERE version.id = $1
                             AND ($2::bigint IS NULL OR version.version = $2)
                             AND version.workspace_id = $3
                             AND EXISTS (SELECT 1 {matches} AND e.blueprint_version = version.version)
                           ORDER BY version.version DESC
                           LIMIT {MAX_RESULT_VERSIONS}
                      ),
                      (SELECT COUNT(*) FROM (SELECT 1 {matches} LIMIT $8) capped)"#,
        );
        let (versions, count) = bind_record_filters!(
            sqlx::query_as::<_, (Vec<i64>, i64)>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(self.workspace_id.0)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(count_limit)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&self.pool)
        .await?;
        Ok((versions, Some(count)))
    }

    /// Selects a page by a configured scalar table column without hydrating projections for
    /// every candidate. NULL values sort first ascending and last descending; record IDs make
    /// the ordering stable.
    pub async fn search_record_previews_sorted(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
        cursor: Option<&str>,
        sort: &RecordSearchSort,
    ) -> Result<(Vec<RecordPreview>, Option<String>), RepositoryError> {
        let context_fallback_e = context_fallback_column("e");
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        validate_system_tag_filter(system_tags)?;
        let cursor = cursor.map(decode_sorted_search_cursor).transpose()?;
        if let Some(cursor) = &cursor
            && (cursor.field != sort.field
                || cursor.descending != sort.descending
                || cursor.effective_source_version != sort.effective_source_version
                || cursor.publication_context_id != sort.publication_context_id
                || cursor.context_id != Some(sort.context.requested_id())
                || cursor.version != SORTED_SEARCH_CURSOR_VERSION)
        {
            return Err(RepositoryError::InvalidSearchCursor(
                "page.cursor does not match sort".to_owned(),
            ));
        }
        let cursor_value = cursor.as_ref().and_then(|cursor| cursor.value.clone());
        let cursor_is_null = cursor
            .as_ref()
            .map(|cursor| cursor.is_null)
            .unwrap_or(false);
        let cursor_id = cursor.as_ref().map(|cursor| cursor.id);
        let cursor_target_id = cursor.as_ref().map(|cursor| cursor.target_id);
        if sort.system_tag.is_some()
            || matches!(
                sort.field.as_str(),
                "blueprint_version" | "publication_status"
            )
        {
            return self
                .search_record_previews_sorted_system(
                    RecordSearchScope {
                        blueprint_id,
                        blueprint_version,
                        matching,
                        system_tags,
                        outdated,
                        export_status,
                        data_quality,
                        current_blueprint_version,
                    },
                    limit,
                    sort,
                    cursor.as_ref(),
                )
                .await;
        }
        if !sort.relationship_path.is_empty() {
            return self
                .search_record_previews_sorted_relationship(
                    RecordSearchScope {
                        blueprint_id,
                        blueprint_version,
                        matching,
                        system_tags,
                        outdated,
                        export_status,
                        data_quality,
                        current_blueprint_version,
                    },
                    limit,
                    sort,
                    cursor_value,
                    cursor_is_null,
                    cursor_target_id,
                    cursor_id,
                )
                .await;
        }
        let (column, column_type) = native_sort_column(sort.value_type)?;
        let comparison = if sort.descending { "<" } else { ">" };
        let direction = if sort.descending { "DESC" } else { "ASC" };
        let null_order = if sort.descending { "LAST" } else { "FIRST" };
        let nulls_first = !sort.descending;
        let joins =
            "LEFT JOIN attributes sort_attribute ON sort_attribute.blueprint_id = e.blueprint_id
                    AND sort_attribute.blueprint_version = e.blueprint_version
                    AND sort_attribute.workspace_id = $13
                    AND sort_attribute.code = $10 AND sort_attribute.value_type = $11
                 LEFT JOIN attribute_values sort_value ON sort_value.record_id = e.id
                    AND sort_value.workspace_id = $13
                    AND sort_value.attribute_id = sort_attribute.id
                    AND {value_context}
                    AND sort_value.relationship_target_record_id IS NULL AND sort_value.active"
                .replace(
                    "{value_context}",
                    &resolved_context("sort_value", "sort_attribute", "$14"),
                );
        let export_status_sql = record_filter_clauses(15, export_status, data_quality);
        let filters_sql = record_filters_clause(matching, 16);
        let sql = format!(
            r#"SELECT e.id, e.blueprint_version, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.system_tags, e.created_at, e.projections -> 'preview' AS preview,
                      b.views AS blueprint_views,
                      {context_fallback_e} AS blueprint_context_fallback,
                      sort_value.{column}::text AS sort_value, sort_value.{column} IS NULL AS sort_is_null,
                      e.id AS sort_target_id
                FROM records e
                JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                {joins}
                WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                  AND e.workspace_id = $13 AND e.deleted_at IS NULL
                  AND ($3::uuid[] IS NULL OR e.id = ANY($3))
                  {filters_sql}
                  AND ($4::text[] IS NULL OR e.system_tags @> $4)
                  {export_status_sql}
                  AND (NOT $5 OR e.blueprint_version <> $6)
                  AND ($9::uuid IS NULL
                    OR ({nulls_first} AND (
                      (sort_value.{column} IS NULL AND $8 AND e.id > $9)
                      OR (sort_value.{column} IS NOT NULL AND ($8 OR
                        sort_value.{column} {comparison} $7::{column_type}
                        OR (sort_value.{column} = $7::{column_type} AND e.id > $9)))
                    ))
                    OR (NOT {nulls_first} AND (
                      (sort_value.{column} IS NULL AND NOT $8)
                      OR (sort_value.{column} IS NOT NULL AND NOT $8 AND
                        (sort_value.{column} {comparison} $7::{column_type} OR (sort_value.{column} = $7::{column_type} AND e.id > $9)))
                      OR (sort_value.{column} IS NULL AND $8 AND e.id > $9)
                    )))
                ORDER BY sort_value.{column} {direction} NULLS {null_order}, e.id ASC
                LIMIT $12"#,
            column = column,
            column_type = column_type,
            nulls_first = nulls_first,
            null_order = null_order,
        );
        let mut rows = bind_record_filters!(
            sqlx::query_as::<_, SortedRecordPreviewRow>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(blueprint_version)
                .bind(matching.ids)
                .bind((!system_tags.is_empty()).then_some(system_tags))
                .bind(outdated)
                .bind(current_blueprint_version)
                .bind(cursor_value)
                .bind(cursor_is_null)
                .bind(cursor_id)
                .bind(&sort.leaf_field)
                .bind(sort.value_type.as_str())
                .bind(limit + 1)
                .bind(self.workspace_id.0)
                .bind(&sort.context.ids)
                .bind(export_status_param(export_status)),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&self.pool)
        .await?;
        let next_cursor = next_page_cursor(&mut rows, limit, |row| {
            encode_sorted_search_cursor(sort, row)
        });
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        Ok((
            rows.into_iter()
                .map(|row| sorted_record_preview(row, &label_paths))
                .collect(),
            next_cursor,
        ))
    }

    /// Sort a built-in record property independently of blueprint table columns.
    /// Record ID breaks ties so pagination cannot omit or duplicate rows.
    async fn search_record_previews_sorted_system(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
        sort: &RecordSearchSort,
        cursor: Option<&SortedSearchCursor>,
    ) -> Result<(Vec<RecordPreview>, Option<String>), RepositoryError> {
        let context_fallback_e = context_fallback_column("e");
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        let cursor_version = cursor
            .map(|cursor| {
                if cursor.is_null {
                    return Err(RepositoryError::InvalidSearchCursor(
                        "page.cursor is invalid".to_owned(),
                    ));
                }
                cursor
                    .value
                    .as_deref()
                    .and_then(|value| value.parse::<i64>().ok())
                    .ok_or_else(|| {
                        RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned())
                    })
            })
            .transpose()?;
        let comparison = if sort.descending { "<" } else { ">" };
        let direction = if sort.descending { "DESC" } else { "ASC" };
        let (expression, join) = if sort.system_tag.is_some() {
            (
                "CASE WHEN $12 = ANY(e.system_tags) THEN 1 ELSE 0 END",
                String::new(),
            )
        } else if sort.field == "publication_status" {
            (
                "CASE WHEN p.published_at IS NULL THEN 0 ELSE 1 END",
                "LEFT JOIN record_channel_publications p ON p.workspace_id = e.workspace_id AND p.record_id = e.id AND p.context_id = $12".to_owned(),
            )
        } else {
            ("e.blueprint_version", String::new())
        };
        let export_status_sql = record_filter_clauses(11, export_status, data_quality);
        let binds_sort_parameter = sort.system_tag.is_some() || sort.field == "publication_status";
        let filters_sql =
            record_filters_clause(matching, if binds_sort_parameter { 13 } else { 12 });
        let sql = format!(
            r#"SELECT e.id, e.blueprint_version, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.system_tags, e.created_at, e.projections -> 'preview' AS preview,
                         b.views AS blueprint_views,
                         {context_fallback_e} AS blueprint_context_fallback,
                         ({expression})::text AS sort_value, false AS sort_is_null, e.id AS sort_target_id
                  FROM records e
                  JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                  {join}
                  WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                    AND e.workspace_id = $10 AND e.deleted_at IS NULL
                    AND ($3::uuid[] IS NULL OR e.id = ANY($3))
                    {filters_sql}
                    AND ($4::text[] IS NULL OR e.system_tags @> $4)
                    {export_status_sql}
                    AND (NOT $5 OR e.blueprint_version <> $6)
                    AND ($8::uuid IS NULL OR ({expression}) {comparison} $7::bigint
                         OR (({expression}) = $7 AND e.id > $8))
                  ORDER BY {expression} {direction}, e.id ASC
                  LIMIT $9"#
        );
        let query = sqlx::query_as::<_, SortedRecordPreviewRow>(AssertSqlSafe(sql.as_str()))
            .bind(blueprint_id)
            .bind(blueprint_version)
            .bind(matching.ids)
            .bind((!system_tags.is_empty()).then_some(system_tags))
            .bind(outdated)
            .bind(current_blueprint_version)
            .bind(cursor_version)
            .bind(cursor.map(|cursor| cursor.id))
            .bind(limit + 1)
            .bind(self.workspace_id.0)
            .bind(export_status_param(export_status));
        let mut rows = if let Some(tag) = &sort.system_tag {
            bind_record_filters!(query.bind(tag), matching.filters, self.workspace_id.0)
                .fetch_all(&self.pool)
                .await?
        } else if sort.field == "publication_status" {
            bind_record_filters!(
                query.bind(sort.publication_context_id),
                matching.filters,
                self.workspace_id.0
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            bind_record_filters!(query, matching.filters, self.workspace_id.0)
                .fetch_all(&self.pool)
                .await?
        };
        let next_cursor = next_page_cursor(&mut rows, limit, |row| {
            encode_sorted_search_cursor(sort, row)
        });
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        Ok((
            rows.into_iter()
                .map(|row| sorted_record_preview(row, &label_paths))
                .collect(),
            next_cursor,
        ))
    }

    /// Sorts a single-valued relationship path from its indexed scalar leaf back to
    /// source records. Non-null values are paged first; missing/incompatible paths
    /// use a separate source-ID phase so they do not force a full mixed-value sort.
    #[allow(clippy::too_many_arguments)]
    async fn search_record_previews_sorted_relationship(
        &self,
        scope: RecordSearchScope<'_>,
        limit: i64,
        sort: &RecordSearchSort,
        cursor_value: Option<String>,
        cursor_is_null: bool,
        cursor_target_id: Option<Uuid>,
        cursor_id: Option<Uuid>,
    ) -> Result<(Vec<RecordPreview>, Option<String>), RepositoryError> {
        let context_fallback_e = context_fallback_column("e");
        let RecordSearchScope {
            blueprint_id,
            blueprint_version,
            matching,
            system_tags,
            outdated,
            export_status,
            data_quality,
            current_blueprint_version,
        } = scope;
        let (column, column_type) = native_sort_column(sort.value_type)?;
        let comparison = if sort.descending { "<" } else { ">" };
        let direction = if sort.descending { "DESC" } else { "ASC" };
        let workspace_id = self.workspace_id.0;
        let leaf_attribute_ids = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM attributes WHERE workspace_id = $1 AND blueprint_id = ANY($2) AND code = $3 AND value_type = $4 AND deleted_at IS NULL",
        )
        .bind(workspace_id)
        .bind(&sort.leaf_blueprint_ids)
        .bind(&sort.leaf_field)
        .bind(sort.value_type.as_str())
        .fetch_all(&self.pool)
        .await?;
        let mut rows = Vec::new();
        let leaf_export_status = record_filter_clauses(18, export_status, data_quality);
        let null_export_status = record_filter_clauses(16, export_status, data_quality);
        let leaf_filters = record_filters_clause(matching, 19);
        let null_filters = record_filters_clause(matching, 18);

        if !cursor_is_null {
            let reverse_joins = relationship_sort_reverse_joins(sort.relationship_path.len())?;
            let leaf_context = resolved_context("leaf", "leaf_attribute", "$15");
            let sql = format!(
                r#"SELECT e.id, e.blueprint_version, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.system_tags, e.created_at, e.projections -> 'preview' AS preview,
                          b.views AS blueprint_views,
                          {context_fallback_e} AS blueprint_context_fallback,
                          sort_value.{column}::text AS sort_value, false AS sort_is_null,
                          sort_value.record_id AS sort_target_id
                     FROM (
                         SELECT leaf.record_id, leaf.{column}
                           FROM attribute_values leaf
                           JOIN attributes leaf_attribute ON leaf_attribute.id = leaf.attribute_id
                          WHERE leaf.workspace_id = $14 AND {leaf_context}
                            AND leaf.active AND leaf.relationship_target_record_id IS NULL
                            AND leaf.attribute_id = ANY($17) AND leaf.{column} IS NOT NULL
                            AND ($9::uuid IS NULL OR leaf.{column} {comparison} $7::{column_type}
                                 OR (leaf.{column} = $7::{column_type} AND leaf.record_id >= $16))
                          ORDER BY leaf.{column} {direction}, leaf.record_id
                          OFFSET 0
                     ) sort_value
                     {reverse_joins}
                     JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                    WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                      AND e.workspace_id = $14 AND e.deleted_at IS NULL
                      AND ($3::uuid[] IS NULL OR e.id = ANY($3))
                      {leaf_filters}
                      AND ($4::text[] IS NULL OR e.system_tags @> $4)
                      {leaf_export_status}
                      AND (NOT $5 OR e.blueprint_version <> $6)
                      AND NOT $8
                      AND ($9::uuid IS NULL OR sort_value.{column} {comparison} $7::{column_type}
                           OR (sort_value.{column} = $7::{column_type}
                               AND (sort_value.record_id > $16
                                    OR (sort_value.record_id = $16 AND e.id > $9))))
                    ORDER BY sort_value.{column} {direction}, sort_value.record_id ASC, e.id ASC
                    LIMIT $13"#,
            );
            rows = bind_record_filters!(
                sqlx::query_as::<_, SortedRecordPreviewRow>(AssertSqlSafe(sql.as_str()))
                    .bind(blueprint_id)
                    .bind(blueprint_version)
                    .bind(matching.ids)
                    .bind((!system_tags.is_empty()).then_some(system_tags))
                    .bind(outdated)
                    .bind(current_blueprint_version)
                    .bind(cursor_value.as_deref())
                    .bind(false)
                    .bind(cursor_id)
                    .bind(&sort.relationship_path)
                    .bind(&sort.leaf_field)
                    .bind(sort.value_type.as_str())
                    .bind(limit + 1)
                    .bind(workspace_id)
                    .bind(&sort.context.ids)
                    .bind(cursor_target_id)
                    .bind(&leaf_attribute_ids)
                    .bind(export_status_param(export_status)),
                matching.filters,
                workspace_id
            )
            .fetch_all(&self.pool)
            .await?;
        }

        if rows.len() <= limit as usize {
            let remaining = limit + 1 - rows.len() as i64;
            let forward_joins = relationship_sort_forward_joins(sort.relationship_path.len())?;
            let null_cursor_id = cursor_is_null.then_some(cursor_id).flatten();
            let sql = format!(
                r#"SELECT e.id, e.blueprint_version, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.system_tags, e.created_at, e.projections -> 'preview' AS preview,
                          b.views AS blueprint_views,
                          {context_fallback_e} AS blueprint_context_fallback,
                          NULL::text AS sort_value, true AS sort_is_null,
                          e.id AS sort_target_id
                     FROM records e
                     JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                     {forward_joins}
                    WHERE e.blueprint_id = $1 AND ($2::bigint IS NULL OR e.blueprint_version = $2)
                      AND e.workspace_id = $14 AND e.deleted_at IS NULL
                      AND sort_value.id IS NULL
                      AND ($3::uuid[] IS NULL OR e.id = ANY($3))
                      {null_filters}
                      AND ($4::text[] IS NULL OR e.system_tags @> $4)
                      {null_export_status}
                      AND (NOT $5 OR e.blueprint_version <> $6)
                      AND $7::text IS NULL AND $8
                      AND ($9::uuid IS NULL OR e.id > $9)
                    ORDER BY e.id ASC
                    LIMIT $13"#,
            );
            let mut null_rows = bind_record_filters!(
                sqlx::query_as::<_, SortedRecordPreviewRow>(AssertSqlSafe(sql.as_str()))
                    .bind(blueprint_id)
                    .bind(blueprint_version)
                    .bind(matching.ids)
                    .bind((!system_tags.is_empty()).then_some(system_tags))
                    .bind(outdated)
                    .bind(current_blueprint_version)
                    .bind(Option::<String>::None)
                    .bind(true)
                    .bind(null_cursor_id)
                    .bind(&sort.relationship_path)
                    .bind(&sort.leaf_field)
                    .bind(sort.value_type.as_str())
                    .bind(remaining)
                    .bind(workspace_id)
                    .bind(&sort.context.ids)
                    .bind(export_status_param(export_status))
                    // The leaf attributes the value phase sorts by, so each
                    // record lands in exactly one phase.
                    .bind(&leaf_attribute_ids),
                matching.filters,
                workspace_id
            )
            .fetch_all(&self.pool)
            .await?;
            rows.append(&mut null_rows);
        }

        let next_cursor = next_page_cursor(&mut rows, limit, |row| {
            encode_sorted_search_cursor(sort, row)
        });
        let label_paths = self
            .label_path_values(rows.iter().map(|row| (row.id, &row.blueprint_views)))
            .await?;
        Ok((
            rows.into_iter()
                .map(|row| sorted_record_preview(row, &label_paths))
                .collect(),
            next_cursor,
        ))
    }

    /// Fills the table cells of a page: configured table paths and direct
    /// relationship targets, resolved concurrently for `context`. The
    /// relationship paths in `linked` also record which record each value
    /// came from, and `suffix_paths` fill each item's `suffix_values`.
    pub async fn hydrate_table_values(
        &self,
        items: &mut [RecordPreview],
        paths: &HashMap<String, ValueType>,
        linked: &HashSet<String>,
        suffix_paths: &HashSet<String>,
        relationships: &HashMap<String, Vec<String>>,
        context: &SearchContext,
    ) -> Result<(), RepositoryError> {
        let ((mut values, mut links, mut suffixes), related) = tokio::try_join!(
            self.table_path_values(items, paths, linked, suffix_paths, context),
            self.related_table_previews(items, relationships, context),
        )?;
        for item in items.iter_mut() {
            item.table_values = values.remove(&item.id).unwrap_or_default();
            item.table_links = links.remove(&item.id).unwrap_or_default();
            item.suffix_values = suffixes.remove(&item.id).unwrap_or_default();
        }
        if let Some(mut related) = related {
            for item in items.iter_mut() {
                item.related = related.remove(&item.id).unwrap_or_default();
            }
        }
        Ok(())
    }

    /// The records each root links to through the relationship columns
    /// `codes`, as relationship values `{items: [{id, display}], truncated}`
    /// with each target's label in `context`. A cell lists at most
    /// `MAX_TABLE_RELATIONSHIP_ITEMS` targets, of any blueprint.
    async fn table_relationship_values(
        &self,
        roots: &[Uuid],
        codes: &[&str],
        context: &SearchContext,
    ) -> Result<Vec<(Uuid, String, Value)>, RepositoryError> {
        let edges = sqlx::query_as::<_, (Uuid, String, Uuid)>(AssertSqlSafe(
            r#"WITH edges AS (
                   SELECT av.record_id AS source_id, a.code, target.id AS target_id,
                          ROW_NUMBER() OVER (
                              PARTITION BY av.record_id, a.code ORDER BY target.id
                          ) AS position
                     FROM attribute_values av
                     JOIN records source ON source.id = av.record_id
                      AND source.workspace_id = $3 AND source.deleted_at IS NULL
                     JOIN attributes a ON a.id = av.attribute_id
                      AND a.blueprint_id = source.blueprint_id
                      AND a.blueprint_version = source.blueprint_version
                      AND a.workspace_id = $3
                      AND a.code = ANY($2) AND a.value_type = 'relationship'
                     JOIN records target ON target.id = av.relationship_target_record_id
                      AND target.workspace_id = $3 AND target.deleted_at IS NULL
                    WHERE av.record_id = ANY($1) AND av.workspace_id = $3 AND av.active
                      AND av.relationship_target_record_id IS NOT NULL
                      AND {edge_context}
               )
               SELECT source_id, code, target_id FROM edges
                WHERE position <= $5
                ORDER BY source_id, code, position"#
                .replace("{edge_context}", &resolved_context("av", "a", "$4")),
        ))
        .bind(roots)
        .bind(codes)
        .bind(self.workspace_id.0)
        .bind(&context.ids)
        // One more than shown tells a full cell from a truncated one.
        .bind(MAX_TABLE_RELATIONSHIP_ITEMS as i64 + 1)
        .fetch_all(&self.pool)
        .await?;
        let target_ids: Vec<Uuid> = edges
            .iter()
            .map(|(_, _, target)| *target)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        // A reader sees only the targets they may read; `record_labels`
        // leaves authorizing them to its callers, so unreadable labels are
        // dropped below.
        let (readable, labels) = tokio::try_join!(
            self.actor_readable_record_ids(&target_ids),
            self.record_labels(&target_ids),
        )?;
        let labels: HashMap<Uuid, String> = labels
            .into_iter()
            .filter(|label| Self::actor_may_read(&readable, &label.id))
            .map(|label| {
                let text = context
                    .codes
                    .iter()
                    .map(String::as_str)
                    .chain(std::iter::once(DEFAULT_CONTEXT_CODE))
                    .find_map(|code| label.display.get(code).and_then(Value::as_str))
                    .map(str::to_owned)
                    .unwrap_or_else(|| label.id.to_string());
                (label.id, text)
            })
            .collect();
        // Each cell's items and whether it hid a target the reader may not read.
        let mut cells: Vec<(Uuid, String, Vec<Value>, bool)> = Vec::new();
        for (source, code, target) in edges {
            if !matches!(cells.last(), Some((last_source, last_code, _, _)) if *last_source == source && *last_code == code)
            {
                cells.push((source, code, Vec::new(), false));
            }
            let cell = cells.last_mut().expect("a cell was pushed");
            if !Self::actor_may_read(&readable, &target) {
                // Hidden, and the cell does not claim to be complete.
                cell.3 = true;
                continue;
            }
            cell.2.push(serde_json::json!({
                "id": target,
                "display": labels.get(&target),
            }));
        }
        Ok(cells
            .into_iter()
            .map(|(source, code, mut items, hidden)| {
                let truncated = hidden || items.len() > MAX_TABLE_RELATIONSHIP_ITEMS;
                items.truncate(MAX_TABLE_RELATIONSHIP_ITEMS);
                (
                    source,
                    code,
                    serde_json::json!({ "items": items, "truncated": truncated }),
                )
            })
            .collect())
    }

    /// Resolves configured table paths in bounded, page-level batches. Relationship
    /// metadata is selected from every record's pinned blueprint revision and scalar
    /// leaves come from preview projections. Every hop and leaf is resolved for `context`,
    /// and a path stops at a linked record the reader may not read. Paths in
    /// `linked` also pair each value with the record that holds it. The
    /// first value of each of `suffix_paths` is read in the same walk.
    async fn table_path_values(
        &self,
        items: &[RecordPreview],
        paths: &HashMap<String, ValueType>,
        linked: &HashSet<String>,
        suffix_paths: &HashSet<String>,
        context: &SearchContext,
    ) -> Result<(TableValues, TableLinks, SuffixValues), RepositoryError> {
        let mut values_by_root = TableValues::new();
        let mut links_by_root = TableLinks::new();
        if items.is_empty() {
            return Ok((values_by_root, links_by_root, SuffixValues::new()));
        }
        let roots: Vec<_> = items.iter().map(|item| item.id).collect();
        // Direct columns of every type are resolved with one query for file
        // columns and one for scalar columns; dotted paths walk per hop.
        let direct_files: Vec<&str> = paths
            .iter()
            .filter(|(path, leaf_type)| !path.contains('.') && **leaf_type == ValueType::File)
            .map(|(path, _)| path.as_str())
            .collect();
        let direct_relationships: Vec<&str> = paths
            .iter()
            .filter(|(path, leaf_type)| {
                !path.contains('.') && **leaf_type == ValueType::Relationship
            })
            .map(|(path, _)| path.as_str())
            .collect();
        let (direct_codes, direct_types): (Vec<&str>, Vec<&str>) = paths
            .iter()
            .filter(|(path, leaf_type)| {
                !path.contains('.')
                    && !matches!(**leaf_type, ValueType::File | ValueType::Relationship)
            })
            .map(|(path, leaf_type)| (path.as_str(), leaf_type.as_str()))
            .unzip();
        // The three kinds of direct column are independent queries.
        let relationship_cells = async {
            if direct_relationships.is_empty() {
                return Ok(Vec::new());
            }
            self.table_relationship_values(&roots, &direct_relationships, context)
                .await
        };
        let files = async {
            if direct_files.is_empty() {
                return Ok(Vec::new());
            }
            sqlx::query_as::<_, (Uuid, String, Value)>(AssertSqlSafe(
                r#"SELECT av.record_id, a.code,
                          jsonb_build_object(
                            'id', f.id,
                            'filename', f.display_filename,
                            'mime_type', f.mime_type,
                            'byte_size', f.byte_size,
                            'sha256', f.sha256,
                            'status', f.status,
                            'variants', COALESCE(
                              jsonb_agg(jsonb_build_object(
                                'kind', fv.kind,
                                'mime_type', fv.mime_type,
                                'width', fv.width,
                                'height', fv.height,
                                'byte_size', fv.byte_size,
                                'sha256', fv.sha256
                              ) ORDER BY fv.kind) FILTER (WHERE fv.id IS NOT NULL),
                              '[]'::jsonb
                            )
                          )
                   FROM attribute_values av
                   JOIN attributes a ON a.id = av.attribute_id
                    AND a.workspace_id = $3 AND a.deleted_at IS NULL
                    AND a.code = ANY($2) AND a.value_type = 'file'
                   JOIN attribute_file_references r ON r.attribute_value_id = av.id
                    AND r.workspace_id = $3
                   JOIN files f ON f.id = r.file_id
                    AND f.workspace_id = $3 AND f.deleted_at IS NULL
                   LEFT JOIN file_variants fv ON fv.file_id = f.id AND fv.workspace_id = $3
                  WHERE av.record_id = ANY($1) AND av.workspace_id = $3 AND av.active
                    AND {value_context}
                  GROUP BY av.record_id, a.code, f.id, f.display_filename, f.mime_type, f.byte_size,
                           f.sha256, f.status, r.position
                  ORDER BY av.record_id, a.code, r.position"#
                    .replace("{value_context}", &resolved_context("av", "a", "$4")),
            ))
            .bind(&roots)
            .bind(&direct_files)
            .bind(self.workspace_id.0)
            .bind(&context.ids)
            .fetch_all(&self.pool)
            .await
            .map_err(RepositoryError::from)
        };
        let compatible = async {
            if direct_codes.is_empty() {
                return Ok(HashMap::new());
            }
            Ok::<_, RepositoryError>(
                sqlx::query_as::<_, (Uuid, String, bool)>(
                    r#"SELECT e.id, a.code, a.context_fallback <> 'none'
                     FROM records e
                     JOIN attributes a ON a.blueprint_id = e.blueprint_id
                      AND a.blueprint_version = e.blueprint_version
                      AND a.workspace_id = $3
                     JOIN UNNEST($2::text[], $4::text[]) AS column_(code, value_type)
                       ON column_.code = a.code AND column_.value_type = a.value_type
                    WHERE e.id = ANY($1) AND e.workspace_id = $3 AND e.deleted_at IS NULL"#,
                )
                .bind(&roots)
                .bind(&direct_codes)
                .bind(self.workspace_id.0)
                .bind(&direct_types)
                .fetch_all(&self.pool)
                .await?
                .into_iter()
                .map(|(id, code, inherit)| ((id, code), inherit))
                .collect::<HashMap<(Uuid, String), bool>>(),
            )
        };
        let (relationship_cells, files, compatible) =
            tokio::try_join!(relationship_cells, files, compatible)?;
        for (record_id, code, value) in relationship_cells {
            values_by_root
                .entry(record_id)
                .or_default()
                .insert(code, vec![value]);
        }
        for (record_id, code, file) in files {
            values_by_root
                .entry(record_id)
                .or_default()
                .entry(code)
                .or_default()
                .push(file);
        }
        for item in items.iter() {
            for code in &direct_codes {
                let Some(inherit) = compatible.get(&(item.id, (*code).to_owned())) else {
                    continue;
                };
                if let Some(value) = context.resolve_preview(&item.preview, code, *inherit) {
                    values_by_root
                        .entry(item.id)
                        .or_default()
                        .insert((*code).to_owned(), vec![value.clone()]);
                }
            }
        }
        // Relationship columns and suffix paths are walked together, so they
        // share hops and the page's queries. A path that is both keeps the
        // column's leaf type.
        let mut walked: HashMap<String, Option<ValueType>> = suffix_paths
            .iter()
            .map(|path| (path.clone(), None))
            .collect();
        walked.extend(
            paths
                .iter()
                .filter(|(path, _)| path.contains(FIELD_PATH_SEPARATOR))
                .map(|(path, leaf_type)| (path.clone(), Some(*leaf_type))),
        );
        let mut path_values = self.path_values(&roots, &walked, context).await?;
        let mut suffixes_by_root = SuffixValues::new();
        for (root, mut found) in path_values.drain() {
            for path in suffix_paths {
                if let Some((_, value)) = found.get(path).and_then(|values| values.first()) {
                    suffixes_by_root
                        .entry(root)
                        .or_default()
                        .insert(path.clone(), value.clone());
                }
            }
            for path in paths
                .keys()
                .filter(|path| path.contains(FIELD_PATH_SEPARATOR))
            {
                let Some(pairs) = found.remove(path) else {
                    continue;
                };
                let values = values_by_root
                    .entry(root)
                    .or_default()
                    .entry(path.clone())
                    .or_default();
                for (_, value) in &pairs {
                    if !values.contains(value) {
                        values.push(value.clone());
                    }
                }
                if linked.contains(path) {
                    links_by_root.entry(root).or_default().insert(
                        path.clone(),
                        pairs
                            .into_iter()
                            .map(|(id, value)| TableLink { id, value })
                            .collect(),
                    );
                }
            }
        }
        Ok((values_by_root, links_by_root, suffixes_by_root))
    }

    /// Adds direct relationship targets used by table columns in one query for the entire page.
    /// The requested target code is matched against the pinned source attribute, so an older
    /// source revision with removed or incompatible relationship metadata gets an empty cell.
    /// Relationship values are resolved for `context`.
    /// `None` leaves the items' `related` maps untouched.
    async fn related_table_previews(
        &self,
        items: &[RecordPreview],
        relationships: &HashMap<String, Vec<String>>,
        context: &SearchContext,
    ) -> Result<Option<HashMap<Uuid, HashMap<String, Vec<RelatedRecordPreview>>>>, RepositoryError>
    {
        let context_fallback_target = context_fallback_column("target");
        if items.is_empty() || relationships.is_empty() {
            return Ok(None);
        }
        let mut related: HashMap<Uuid, HashMap<String, Vec<RelatedRecordPreview>>> = items
            .iter()
            .map(|item| {
                let targets = relationships
                    .keys()
                    .cloned()
                    .map(|code| (code, Vec::new()))
                    .collect();
                (item.id, targets)
            })
            .collect();
        let requested = serde_json::to_value(
            relationships
                .iter()
                .map(|(attribute_code, target_blueprint_codes)| {
                    serde_json::json!({
                        "attribute_code": attribute_code,
                        "target_blueprint_codes": target_blueprint_codes,
                    })
                })
                .collect::<Vec<_>>(),
        )
        .map_err(|error| RepositoryError::SearchInvariant(error.to_string()))?;
        let rows = sqlx::query_as::<_, RelatedTablePreviewRow>(
            AssertSqlSafe(format!(r#"SELECT source.id AS source_id, a.code AS attribute_code,
                      context.id AS relationship_context_id,
                      context.code AS relationship_context_code,
                      target.id, target.blueprint_id, target.blueprint_version, ('attricat.sample'=ANY(target.system_tags)) AS is_sample,
                      target.projections -> 'preview' AS preview,
                      target_blueprint.views AS blueprint_views,
                      {context_fallback_target} AS blueprint_context_fallback
                 FROM records source
                 JOIN attribute_values av ON av.record_id = source.id
                  AND av.workspace_id = $4 AND av.active
                  AND av.relationship_target_record_id IS NOT NULL
                 JOIN attributes a ON a.id = av.attribute_id
                  AND a.workspace_id = $4
                  AND a.blueprint_id = source.blueprint_id
                  AND a.blueprint_version = source.blueprint_version
                  AND a.deleted_at IS NULL
                  AND {{edge_context}}
                 JOIN LATERAL jsonb_to_recordset($2::jsonb)
                    AS requested(attribute_code text, target_blueprint_codes jsonb)
                    ON requested.attribute_code = a.code
                 JOIN attribute_contexts context ON context.id = av.context_id
                  AND context.workspace_id = $4
                 JOIN records target ON target.id = av.relationship_target_record_id
                  AND target.workspace_id = $4 AND target.deleted_at IS NULL
                 JOIN blueprints target_blueprint ON target_blueprint.id = target.blueprint_id
                  AND target_blueprint.workspace_id = $4
                  AND target_blueprint.version = target.blueprint_version
                  AND requested.target_blueprint_codes ? target_blueprint.code
                WHERE source.id = ANY($1)
                  AND source.workspace_id = $4 AND source.deleted_at IS NULL
                ORDER BY source.id, a.code, context.code, av.id"#)
                .replace("{edge_context}", &resolved_context("av", "a", "$3"))),
        )
        .bind(items.iter().map(|item| item.id).collect::<Vec<_>>())
        .bind(requested)
        .bind(&context.ids)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        // A reader sees only the related records they may read.
        let readable = self
            .actor_readable_record_ids(&rows.iter().map(|row| row.id).collect::<Vec<_>>())
            .await?;
        let label_paths = self
            .label_path_values(
                rows.iter()
                    .filter(|row| Self::actor_may_read(&readable, &row.id))
                    .map(|row| (row.id, &row.blueprint_views)),
            )
            .await?;
        for row in rows {
            if !Self::actor_may_read(&readable, &row.id) {
                continue;
            }
            if let Some(targets) = related
                .get_mut(&row.source_id)
                .and_then(|item| item.get_mut(&row.attribute_code))
            {
                targets.push(RelatedRecordPreview {
                    id: row.id,
                    blueprint_id: row.blueprint_id,
                    blueprint_version: row.blueprint_version,
                    is_sample: row.is_sample,
                    relationship_context_id: row.relationship_context_id,
                    relationship_context_code: row.relationship_context_code,
                    display: super::record_projection::display_labels(
                        &super::label_paths::labelled_preview(
                            &row.preview,
                            label_paths.get(&row.id),
                        ),
                        &row.blueprint_views,
                        &row.blueprint_context_fallback,
                    ),
                    preview: row.preview,
                });
            }
        }
        Ok(Some(related))
    }

    /// Checks a tree facet's selection, or `None` without one. With an empty
    /// `source_path`, the nodes are the source blueprint's own records and each
    /// record is attached to itself, so a selection matches the selected nodes and
    /// their descendants.
    pub async fn resolve_tree_facet_selection(
        &self,
        source_blueprint_id: Uuid,
        source_path: &[RelationshipFacetHop],
        target_blueprint_ids: &[Uuid],
        hierarchy_field: Option<&str>,
        context_id: Uuid,
        selected_target_ids: &[Uuid],
    ) -> Result<Option<ResolvedTreeFacet>, RepositoryError> {
        if self.get_context_by_id(context_id).await?.is_none() {
            return Err(RepositoryError::InvalidContext);
        }
        if selected_target_ids.is_empty() {
            return Ok(None);
        }
        let selected: Vec<_> = selected_target_ids
            .iter()
            .copied()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let selected_nodes: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM records WHERE blueprint_id = ANY($1) AND id = ANY($2) AND deleted_at IS NULL",
        )
.bind(target_blueprint_ids)
        .bind(&selected)
        .fetch_one(&self.pool)
        .await?;
        if selected_nodes as usize != selected.len() {
            return Err(RepositoryError::RelationshipTargetTypeMismatch);
        }
        Ok(Some(ResolvedTreeFacet {
            context_id,
            selected_target_ids: selected,
            target_blueprint_id: hierarchy_blueprint(target_blueprint_ids),
            hierarchy_field: hierarchy_field.map(str::to_owned),
            hop_blueprints: std::iter::once(source_blueprint_id)
                .chain(source_path.iter().map(RelationshipFacetHop::next_source))
                .take(source_path.len())
                .collect(),
            hop_fields: source_path.iter().map(|hop| hop.field.clone()).collect(),
        }))
    }

    /// One page of a tree facet's roots, or of `parent_id`'s children, with
    /// the distinct sources attached to each node or its descendants through
    /// `source_path`. With an empty path, each source record is its own node;
    /// see [`Self::resolve_tree_facet_selection`].
    // Facet traversal inputs are explicit to keep query scope auditable.
    #[allow(clippy::too_many_arguments)]
    pub async fn relationship_tree_facet_children(
        &self,
        source_blueprint_id: Uuid,
        source_blueprint_version: Option<i64>,
        matching: Option<RecordMatching<'_>>,
        source_path: &[RelationshipFacetHop],
        target_blueprint_ids: &[Uuid],
        hierarchy_field: Option<&str>,
        context_id: Uuid,
        parent_id: Option<Uuid>,
        cursor: Option<Uuid>,
        selected_target_ids: &[Uuid],
        include_ids: &[Uuid],
        limit: i64,
    ) -> Result<RelationshipTreeFacetChildrenResponse, RepositoryError> {
        let requested_context = self
            .get_context_by_id(context_id)
            .await?
            .ok_or(RepositoryError::InvalidContext)?;
        // The tree's shape is always read fresh, so added or moved nodes show
        // at once. Without a search term, counts come from a cache shared by
        // the workspace (see [`Self::cached_tree_facet_counts`]); with one,
        // the matching sources are counted for the requested page only.
        // Counting on a cache miss needs the same edges; whichever starts
        // first resolves them for both.
        let hierarchy_edges = OnceCell::new();
        // A hierarchy belongs to the single blueprint of a tree facet; a flat
        // facet may list the records of several blueprints.
        let parents = self.hierarchy_edges(
            &hierarchy_edges,
            hierarchy_blueprint(target_blueprint_ids),
            hierarchy_field,
            context_id,
        );
        let roots = async {
            if parent_id.is_some() {
                return Ok(Vec::new());
            }
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM records WHERE blueprint_id = ANY($1) AND deleted_at IS NULL ORDER BY id",
            )
            .bind(target_blueprint_ids)
            .fetch_all(&self.pool)
            .await
            .map_err(RepositoryError::from)
        };
        let cached_counts = async {
            if matching.is_some() {
                return Ok(None);
            }
            self.cached_tree_facet_counts(
                source_blueprint_id,
                source_blueprint_version,
                source_path,
                target_blueprint_ids,
                hierarchy_field,
                context_id,
                &hierarchy_edges,
            )
            .await
            .map(Some)
        };
        let (parents, nodes, cached_counts) = tokio::try_join!(parents, roots, cached_counts)?;

        let mut children_by_parent: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        let mut parents_by_child: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for &(child, parent) in parents {
            children_by_parent.entry(parent).or_default().push(child);
            parents_by_child.entry(child).or_default().push(parent);
        }
        let mut selected_ids: Vec<_> = selected_target_ids.to_vec();
        selected_ids.sort_unstable();
        selected_ids.dedup();
        let selected_paths: Vec<Vec<Uuid>> = selected_ids
            .iter()
            .map(|&id| {
                let mut path = ancestor_path(&parents_by_child, id);
                path.push(id);
                path
            })
            .collect();
        let mut page: Vec<Uuid> = match parent_id {
            Some(parent) => {
                let mut children = children_by_parent.get(&parent).cloned().unwrap_or_default();
                children.sort_unstable();
                children.dedup();
                children
            }
            None => nodes
                .into_iter()
                .filter(|id| !parents_by_child.contains_key(id))
                .collect(),
        };
        // Requested nodes of this level outside the page, and those on the way
        // to a selected node, follow it without moving the cursor, so paging
        // on still reaches every node once.
        let level: HashSet<_> = page.iter().copied().collect();
        // UUIDs order bytewise in both PostgreSQL and Rust, so cursors carry over.
        page.retain(|id| cursor.is_none_or(|cursor| *id > cursor));
        page.truncate(limit as usize + 1);
        let next_cursor = next_page_cursor(&mut page, limit, |id| *id);
        let mut included: Vec<_> = include_ids
            .iter()
            .chain(selected_paths.iter().flatten())
            .copied()
            .filter(|id| level.contains(id) && !page.contains(id))
            .collect();
        included.sort_unstable();
        included.dedup();
        page.extend(included);

        let selected: HashSet<_> = selected_target_ids.iter().copied().collect();
        let labeled: HashSet<_> = page.iter().chain(&selected).copied().collect();
        let nodes = sqlx::query_as::<_, RelationshipTreeNodeRow>(
            r#"SELECT record.id, record.projections -> 'preview' AS preview,
                      blueprint.views,
                      (SELECT COALESCE(jsonb_object_agg(attribute.code, attribute.context_fallback), '{}'::jsonb)
                         FROM attributes attribute
                        WHERE attribute.blueprint_id = record.blueprint_id
                          AND attribute.blueprint_version = record.blueprint_version
                          AND attribute.deleted_at IS NULL) AS context_fallback
                 FROM records record
                 JOIN blueprints blueprint ON blueprint.id = record.blueprint_id
                  AND blueprint.version = record.blueprint_version
                WHERE record.blueprint_id = ANY($1)
                  AND record.id = ANY($2)
                  AND record.deleted_at IS NULL"#,
        )
        .bind(target_blueprint_ids)
        .bind(labeled.into_iter().collect::<Vec<_>>())
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(nodes.iter().map(|row| (row.id, &row.views)))
            .await?;
        let labels: HashMap<_, _> = nodes
            .into_iter()
            .map(|row| {
                let display = display_label(
                    &super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
                    &row.views,
                    &row.context_fallback,
                    &requested_context.code,
                )
                .as_str()
                .unwrap_or_default()
                .to_owned();
                (row.id, display)
            })
            .collect();
        if selected.iter().any(|id| !labels.contains_key(id)) {
            return Err(RepositoryError::RelationshipTargetTypeMismatch);
        }

        let searched_counts = match (&cached_counts, matching) {
            (None, Some(matching)) => {
                let members = subtree_pairs(&page, &children_by_parent);
                // A broad search skips loading matches it would only discard.
                let broad = self
                    .sampled_match_count(
                        source_blueprint_id,
                        source_blueprint_version,
                        matching,
                        SEARCH_MATCH_SAMPLE,
                    )
                    .await?
                    >= BROAD_SEARCH_SAMPLE_MATCHES;
                let sources = if broad {
                    Vec::new()
                } else {
                    self.first_matching_records(
                        source_blueprint_id,
                        source_blueprint_version,
                        matching,
                        MAX_LOADED_FILTER_MATCHES + 1,
                    )
                    .await?
                };
                if broad || sources.len() as i64 > MAX_LOADED_FILTER_MATCHES {
                    self.tree_node_source_counts(
                        &members,
                        source_blueprint_id,
                        source_blueprint_version,
                        source_path,
                        context_id,
                        matching,
                    )
                    .await?
                } else {
                    let sources: Vec<_> = sources.into_iter().map(|(id, _)| id).collect();
                    self.listed_tree_node_counts(
                        &members,
                        &sources,
                        source_blueprint_id,
                        source_blueprint_version,
                        source_path,
                        context_id,
                    )
                    .await?
                }
            }
            _ => HashMap::new(),
        };
        let counts = cached_counts.as_deref().unwrap_or(&searched_counts);
        let items = page
            .into_iter()
            .map(|id| RelationshipTreeFacetChildItem {
                id,
                display: labels.get(&id).cloned().unwrap_or_default(),
                count: counts.get(&id).copied().unwrap_or_default(),
                has_children: children_by_parent.contains_key(&id),
            })
            .collect();
        let mut selected_items: Vec<_> = selected
            .into_iter()
            .map(|id| RecordHierarchyItem {
                display: labels[&id].clone(),
                id,
            })
            .collect();
        selected_items.sort_unstable_by_key(|item| item.id);
        Ok(RelationshipTreeFacetChildrenResponse {
            items,
            selected_items,
            selected_paths,
            next_cursor,
        })
    }

    /// The `(child, parent)` edges of a tree facet's hierarchy, resolved once
    /// into `edges` however many callers ask for them.
    async fn hierarchy_edges<'cell>(
        &self,
        edges: &'cell OnceCell<Vec<(Uuid, Uuid)>>,
        target_blueprint_id: Uuid,
        hierarchy_field: Option<&str>,
        context_id: Uuid,
    ) -> Result<&'cell [(Uuid, Uuid)], RepositoryError> {
        edges
            .get_or_try_init(|| async {
                match hierarchy_field {
                    Some(field) => {
                        self.resolved_relationship_edges(target_blueprint_id, field, context_id)
                            .await
                    }
                    None => Ok(Vec::new()),
                }
            })
            .await
            .map(Vec::as_slice)
    }

    /// Distinct sources per node for a short list of them, followed one hop after
    /// another. Each hop reads only the records the one before reached, so the cost
    /// follows the sources rather than the size of a large middle hop.
    async fn listed_tree_node_counts(
        &self,
        members: &[(Uuid, Uuid)],
        sources: &[Uuid],
        source_blueprint_id: Uuid,
        source_blueprint_version: Option<i64>,
        source_path: &[RelationshipFacetHop],
        context_id: Uuid,
    ) -> Result<HashMap<Uuid, i64>, RepositoryError> {
        let mut pairs: Vec<(Uuid, Uuid)> = sources.iter().map(|&id| (id, id)).collect();
        let mut hop_source = source_blueprint_id;
        for (index, hop) in source_path.iter().enumerate() {
            let reached: Vec<_> = pairs
                .iter()
                .map(|(_, reached)| *reached)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if reached.is_empty() {
                break;
            }
            let edges = self
                .listed_relationship_edges(
                    hop_source,
                    // Only the searched records are limited to one revision.
                    source_blueprint_version.filter(|_| index == 0),
                    &reached,
                    &hop.field,
                    &hop.target_blueprint_ids,
                    context_id,
                )
                .await?;
            let mut targets: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
            for (source, target) in edges {
                targets.entry(source).or_default().push(target);
            }
            pairs = pairs
                .into_iter()
                .flat_map(|(source, reached)| {
                    targets
                        .get(&reached)
                        .into_iter()
                        .flatten()
                        .map(move |target| (source, *target))
                        .collect::<Vec<_>>()
                })
                .collect();
            hop_source = hop.next_source();
        }
        let mut sources_by_member: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (source, member) in pairs {
            sources_by_member.entry(member).or_default().push(source);
        }
        let mut counted: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
        for (node, member) in members {
            counted
                .entry(*node)
                .or_default()
                .extend(sources_by_member.get(member).into_iter().flatten());
        }
        Ok(counted
            .into_iter()
            .map(|(node, sources)| (node, sources.len() as i64))
            .collect())
    }

    /// `(source, target)` pairs of one relationship field for the listed sources, read
    /// through the source-side index, as [`Self::resolved_relationship_edges`] resolves
    /// them.
    async fn listed_relationship_edges(
        &self,
        source_blueprint_id: Uuid,
        source_blueprint_version: Option<i64>,
        sources: &[Uuid],
        field: &str,
        target_blueprint_ids: &[Uuid],
        context_id: Uuid,
    ) -> Result<Vec<(Uuid, Uuid)>, RepositoryError> {
        let query = format!(
            "WITH RECURSIVE {FACET_CONTEXT_PATH_SQL}, {} SELECT source_id, target_id FROM edges",
            resolved_edges_sql(
                ["chosen", "edges"],
                "$1",
                "$2",
                "JOIN unnest($6::uuid[]) AS listed(id) ON listed.id = av.record_id",
                "AND ($5::bigint IS NULL OR source.blueprint_version = $5)",
                "target.blueprint_id = ANY($3)",
            )
        );
        Ok(
            sqlx::query_as::<_, (Uuid, Uuid)>(AssertSqlSafe(query.as_str()))
                .bind(source_blueprint_id)
                .bind(field)
                .bind(target_blueprint_ids)
                .bind(context_id)
                .bind(source_blueprint_version)
                .bind(sources)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Distinct matching sources per node, for `(node, member)` pairs naming the tree
    /// nodes each node covers. A source counts once per node even when it reaches
    /// several members or one through several parents. This suits many sources: each
    /// hop reads its whole relationship and hash joins it, because PostgreSQL has no
    /// estimate for the records a hop before reached and picks nested loops that scan
    /// the relationship repeatedly. With an empty `source_path`, each source record is
    /// its own node.
    async fn tree_node_source_counts(
        &self,
        members: &[(Uuid, Uuid)],
        source_blueprint_id: Uuid,
        source_blueprint_version: Option<i64>,
        source_path: &[RelationshipFacetHop],
        context_id: Uuid,
        matching: RecordMatching<'_>,
    ) -> Result<HashMap<Uuid, i64>, RepositoryError> {
        let (nodes, member_ids): (Vec<_>, Vec<_>) = members.iter().copied().unzip();
        let hop_blueprints: Vec<_> = std::iter::once(source_blueprint_id)
            .chain(source_path.iter().map(RelationshipFacetHop::next_source))
            .take(source_path.len())
            .collect();
        let hop_fields: Vec<_> = source_path.iter().map(|hop| hop.field.as_str()).collect();
        // Each hop's targets, flattened with the number of their hop, as the last
        // hop may reach several blueprints.
        let (hop_targets, target_hops): (Vec<Uuid>, Vec<i32>) = source_path
            .iter()
            .zip(1..)
            .flat_map(|(hop, number)| {
                hop.target_blueprint_ids
                    .iter()
                    .map(move |&target| (target, number))
            })
            .unzip();
        let mut reached = "sources".to_owned();
        let mut hops = String::new();
        for hop in 0..source_path.len() {
            let number = hop + 1;
            let (chosen, edges, next) = (
                format!("chosen_{hop}"),
                format!("edges_{hop}"),
                format!("reached_{hop}"),
            );
            let hop_edges = resolved_edges_sql(
                [&chosen, &edges],
                &format!("$4[{number}]"),
                &format!("$5[{number}]"),
                "",
                "",
                &format!(
                    "target.blueprint_id IN (SELECT hop_target.id \
                       FROM unnest($10::uuid[], $11::int[]) AS hop_target(id, hop) \
                      WHERE hop_target.hop = {number})"
                ),
            );
            write!(
                hops,
                ", {hop_edges}, {next}(source_id, id) AS (\
                   SELECT {reached}.source_id, {edges}.target_id FROM {reached} \
                   JOIN {edges} ON {edges}.source_id = {reached}.id)"
            )
            .expect("writing to a string");
            reached = next;
        }
        let context_path = FACET_CONTEXT_PATH_SQL.replace("$4", "$3");
        let filters_sql = record_filters_clause(matching, 12);
        let sql = format!(
            r#"WITH RECURSIVE {context_path},
                    sources(source_id, id) AS MATERIALIZED (
                        SELECT e.id, e.id
                          FROM records e
                         WHERE e.blueprint_id = $6
                           AND ($7::bigint IS NULL OR e.blueprint_version = $7)
                           AND e.workspace_id = $8 AND e.deleted_at IS NULL
                           AND ($9::uuid[] IS NULL OR e.id = ANY($9))
                           {filters_sql}
                    ){hops}
               SELECT node, COUNT(*)
                 FROM (
                     SELECT DISTINCT members.node, {reached}.source_id
                       FROM {reached}
                       JOIN unnest($1::uuid[], $2::uuid[]) AS members(node, id)
                         ON members.id = {reached}.id
                 ) counted
                GROUP BY node"#
        );
        let mut transaction = self.pool.begin().await?;
        sqlx::query(HASH_JOINS_ONLY)
            .execute(&mut *transaction)
            .await?;
        let counts = bind_record_filters!(
            sqlx::query_as::<_, (Uuid, i64)>(AssertSqlSafe(sql.as_str()))
                .bind(&nodes)
                .bind(&member_ids)
                .bind(context_id)
                .bind(&hop_blueprints)
                .bind(&hop_fields)
                .bind(source_blueprint_id)
                .bind(source_blueprint_version)
                .bind(self.workspace_id.0)
                .bind(matching.ids)
                .bind(&hop_targets)
                .bind(&target_hops),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(counts.into_iter().collect())
    }

    /// Distinct sources per tree node, including the node's descendants, for
    /// every node with any. Resolving every edge of a large relationship takes
    /// a noticeable fraction of a second, and Browse rail pages for one tree
    /// arrive in bursts, so counts are shared by the workspace and may lag
    /// writes by up to [`TREE_FACET_COUNTS_FRESH`]. The next request after
    /// that reloads them; requests arriving during the reload keep the
    /// previous counts.
    #[allow(clippy::too_many_arguments)]
    async fn cached_tree_facet_counts(
        &self,
        source_blueprint_id: Uuid,
        source_blueprint_version: Option<i64>,
        source_path: &[RelationshipFacetHop],
        target_blueprint_ids: &[Uuid],
        hierarchy_field: Option<&str>,
        context_id: Uuid,
        hierarchy_edges: &OnceCell<Vec<(Uuid, Uuid)>>,
    ) -> Result<Arc<HashMap<Uuid, i64>>, RepositoryError> {
        let targets_key = target_blueprint_ids
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let key = CacheKey::new(
            "tree_facet_counts",
            &[
                &self.workspace_id.0,
                &source_blueprint_id,
                &source_blueprint_version.map_or_else(|| "all".to_owned(), |v| v.to_string()),
                &facet_path_key(source_path),
                &targets_key,
                &hierarchy_field.unwrap_or("-"),
                &context_id,
            ],
        );
        let policy = Policy::Ttl {
            fresh: TREE_FACET_COUNTS_FRESH,
            stale: TREE_FACET_COUNTS_STALE,
        };
        self.cache
            .fetch(key, &[], policy, || async {
                let parents = self.hierarchy_edges(
                    hierarchy_edges,
                    hierarchy_blueprint(target_blueprint_ids),
                    hierarchy_field,
                    context_id,
                );
                let nodes = async {
                    sqlx::query_scalar::<_, Uuid>(
                        "SELECT id FROM records WHERE blueprint_id = ANY($1) AND deleted_at IS NULL",
                    )
                    .bind(target_blueprint_ids)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(RepositoryError::from)
                };
                let (parents, nodes) = tokio::try_join!(parents, nodes)?;
                let mut children_by_parent: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
                for &(child, parent) in parents {
                    children_by_parent.entry(parent).or_default().push(child);
                }
                let counts = self
                    .tree_node_source_counts(
                        &subtree_pairs(&nodes, &children_by_parent),
                        source_blueprint_id,
                        source_blueprint_version,
                        source_path,
                        context_id,
                        RecordMatching::ALL,
                    )
                    .await?;
                Ok::<_, RepositoryError>(counts)
            })
            .await
    }

    /// A blueprint's matching records per target of one relationship field, as
    /// resolved in `context_id`, within [`SCOPE_STATEMENT_TIMEOUT`]. Holds the
    /// first `group_limit` targets `user_id` may read, largest first; `linked`
    /// still counts the records linking only to targets they may not.
    #[allow(clippy::too_many_arguments)]
    pub async fn relationship_target_groups(
        &self,
        blueprint_id: Uuid,
        blueprint_version: Option<i64>,
        matching: RecordMatching<'_>,
        field: &str,
        target_blueprint_ids: &[Uuid],
        context_id: Uuid,
        user_id: Uuid,
        workspace_id: Uuid,
        group_limit: i64,
    ) -> Result<RelationshipTargetGroups, RepositoryError> {
        let codes = GrantCodes::Permission(Permission::RecordsRead);
        let grants = renumber_parameters(&codes.grant_set_sql(), |parameter| match parameter {
            1 => 8,
            2 => 9,
            3 => 10,
            _ => unreachable!("the grant set has three parameters"),
        });
        // The owner chain runs once per target and, under
        // [`HASH_JOINS_ONLY`], scans the workspace's records each time, so it
        // is left out unless a target blueprint's records can be owned.
        let targets_owned: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM attributes oa
                 JOIN blueprints b ON b.workspace_id = oa.workspace_id AND b.code = oa.owned_blueprint_code
                 WHERE oa.workspace_id = $1 AND oa.value_type = 'owned_records' AND oa.deleted_at IS NULL
                   AND b.id = ANY($2))"#,
        )
        .bind(self.workspace_id.0)
        .bind(target_blueprint_ids)
        .fetch_one(&self.pool)
        .await?;
        let granted = if targets_owned {
            RECORD_GRANTED_SQL.as_str()
        } else {
            RECORD_DIRECTLY_GRANTED_SQL
        }
        .replace("$2", "$9");
        let (records, matching_sql) = matching_records(matching.ids.is_some(), 11);
        let filters_sql = record_filters_clause(matching, 12);
        let edges = resolved_edges_sql(
            ["chosen", "edges"],
            "$1",
            "$2",
            "JOIN matched ON matched.id = av.record_id",
            "",
            "target.blueprint_id = ANY($3)",
        );
        let context_path = FACET_CONTEXT_PATH_SQL;
        let sql = format!(
            r#"WITH RECURSIVE {grants}, {context_path}, matched AS MATERIALIZED (
                    SELECT e.id
                      FROM {records}
                     WHERE e.blueprint_id = $1
                       AND ($5::bigint IS NULL OR e.blueprint_version = $5)
                       AND e.workspace_id = $7 AND e.deleted_at IS NULL
                       {matching_sql}
                       {filters_sql}
                ), {edges}, readable AS (
                    SELECT counted.target_id, counted.sources
                      FROM (SELECT target_id, COUNT(*) AS sources FROM edges GROUP BY target_id) counted
                      JOIN records e ON e.id = counted.target_id AND e.workspace_id = $7
                     WHERE {granted}
                     ORDER BY counted.sources DESC, counted.target_id
                     LIMIT $6::bigint
                )
                SELECT (SELECT COUNT(*) FROM matched),
                       (SELECT COUNT(DISTINCT source_id) FROM edges),
                       ARRAY(SELECT target_id FROM readable ORDER BY sources DESC, target_id),
                       ARRAY(SELECT sources FROM readable ORDER BY sources DESC, target_id)"#
        );
        let mut transaction = self.pool.begin().await?;
        sqlx::query(SCOPE_STATEMENT_TIMEOUT)
            .execute(&mut *transaction)
            .await?;
        sqlx::query(HASH_JOINS_ONLY)
            .execute(&mut *transaction)
            .await?;
        let (total, linked, targets, counts) = bind_record_filters!(
            sqlx::query_as::<_, (i64, i64, Vec<Uuid>, Vec<i64>)>(AssertSqlSafe(sql.as_str()))
                .bind(blueprint_id)
                .bind(field)
                .bind(target_blueprint_ids)
                .bind(context_id)
                .bind(blueprint_version)
                .bind(group_limit + 1)
                .bind(self.workspace_id.0)
                .bind(user_id)
                .bind(workspace_id)
                .bind(codes.codes())
                .bind(matching.ids),
            matching.filters,
            self.workspace_id.0
        )
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        let mut groups: Vec<_> = targets.into_iter().zip(counts).collect();
        let truncated = groups.len() as i64 > group_limit;
        groups.truncate(group_limit as usize);
        Ok(RelationshipTargetGroups {
            total,
            linked,
            groups,
            truncated,
        })
    }

    /// `(source, target)` pairs of a blueprint's self-referencing relationship field
    /// as resolved in `context_id`: each source reads its values from the nearest
    /// context on the path to the root that has any, unless the field has no fallback.
    async fn resolved_relationship_edges(
        &self,
        blueprint_id: Uuid,
        field: &str,
        context_id: Uuid,
    ) -> Result<Vec<(Uuid, Uuid)>, RepositoryError> {
        let query = format!(
            "WITH RECURSIVE {}, {} SELECT source_id, target_id FROM edges",
            FACET_CONTEXT_PATH_SQL.replace("$4", "$3"),
            resolved_edges_sql(
                ["chosen", "edges"],
                "$1",
                "$2",
                "",
                "",
                "target.blueprint_id = $1",
            )
        );
        Ok(
            sqlx::query_as::<_, (Uuid, Uuid)>(AssertSqlSafe(query.as_str()))
                .bind(blueprint_id)
                .bind(field)
                .bind(context_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Up to `limit` of the records of `selected` matching a text query, lowest IDs
    /// first.
    pub async fn text_query_record_ids(
        &self,
        selected: &BlueprintWithAttributes,
        selected_version: Option<i64>,
        query: &str,
        limit: i64,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let (text_terms, global_ids) = self
            .resolve_text_query(selected, selected_version, query)
            .await?;
        let filters = ResolvedRecordFilters::for_text_terms(text_terms);
        let ids = global_ids.map(|ids| ids.into_iter().collect::<Vec<_>>());
        self.matching_record_ids(
            selected.blueprint.id,
            selected_version,
            RecordMatching {
                ids: ids.as_deref(),
                filters: (!filters.is_empty()).then_some(&filters),
                broad: false,
            },
            limit,
        )
        .await
    }

    /// Compiles a text query into the terms statements test themselves, and the
    /// records its global `*:` terms reach, which traverse under a shared budget.
    pub async fn resolve_text_query(
        &self,
        selected: &BlueprintWithAttributes,
        selected_version: Option<i64>,
        query: &str,
    ) -> Result<(Vec<ResolvedTextTerm>, Option<HashSet<Uuid>>), RepositoryError> {
        let terms = parse_search_terms(query)?;
        let mut text_terms = Vec::with_capacity(terms.len());
        let mut global_ids: Option<HashSet<Uuid>> = None;
        // Global `*:` terms share one request budget.
        let mut global_budget = GlobalSearchBudget::default();
        // Every plain term walks the same label paths; ask once per path
        // whether the reader reads all of its blueprints.
        let mut label_path_reads = HashMap::new();
        // And the relationships of the records that are part of these, read
        // once a plain term needs them.
        let mut owned_selectors: Option<Vec<String>> = None;
        let mut owned_reads = HashMap::new();
        for term in terms {
            let plan = self.compile_search_term(selected, &term).await?;
            if !matches!(plan, TermPlan::Reachable) {
                let plain = matches!(plan, TermPlan::Any);
                let similar = self.similar_search_values(&term, &plan).await?;
                text_terms.push(resolved_text_term(
                    selected.blueprint.id,
                    &term,
                    plan,
                    similar,
                ));
                // A plain term also finds records by what their label shows
                // of the records they link to, such as a product's name.
                if plain {
                    text_terms.extend(
                        self.label_path_terms(selected, &term, &mut label_path_reads)
                            .await?,
                    );
                    // And by what the records that are part of them link
                    // to, such as the items on an order's lines.
                    let selectors = match &owned_selectors {
                        Some(selectors) => selectors,
                        None => {
                            owned_selectors.insert(self.owned_record_selectors(selected).await?)
                        }
                    };
                    text_terms.extend(
                        self.owned_record_terms(selected, &term, selectors, &mut owned_reads)
                            .await?,
                    );
                }
                continue;
            }
            let result = self
                .resolve_global_search_term(selected, selected_version, term, &mut global_budget)
                .await;
            match &result {
                Ok(_) => metrics::counter!(GLOBAL_SEARCH_TOTAL_METRIC, "outcome" => "success")
                    .increment(1),
                Err(RepositoryError::RelationshipSearchBudgetExceeded { dimension }) => {
                    metrics::counter!(GLOBAL_SEARCH_TOTAL_METRIC, "outcome" => "budget_exceeded", "dimension" => *dimension).increment(1);
                    tracing::warn!(dimension, "global relationship search budget exceeded");
                }
                Err(RepositoryError::RelationshipSearchTimedOut) => {
                    metrics::counter!(GLOBAL_SEARCH_TOTAL_METRIC, "outcome" => "timed_out")
                        .increment(1);
                    tracing::warn!("global relationship search statement timed out");
                }
                Err(_) => metrics::counter!(GLOBAL_SEARCH_TOTAL_METRIC, "outcome" => "failed")
                    .increment(1),
            }
            let ids = result?;
            global_ids = Some(match global_ids {
                Some(existing) => existing.intersection(&ids).copied().collect(),
                None => ids,
            });
        }
        Ok((text_terms, global_ids))
    }

    /// The values of [`FUZZY_SEARCH_TAG`] attributes similar to a term without
    /// containing it, through the trigram index, or `None` when the term
    /// can't match by similarity. Past [`MAX_SIMILAR_VALUES`] of them,
    /// statements compare each value instead.
    async fn similar_search_values(
        &self,
        term: &SearchTerm,
        plan: &TermPlan,
    ) -> Result<Option<SimilarValues>, RepositoryError> {
        let leaf = match plan {
            TermPlan::Any => None,
            TermPlan::SelectedAttribute(leaf)
            | TermPlan::Relationship {
                attribute: leaf, ..
            } => leaf.as_ref(),
            TermPlan::Reachable | TermPlan::Ids { .. } => return Ok(None),
        };
        let Some(fuzzy) = fuzzy_search_term(term) else {
            return Ok(None);
        };
        if leaf.is_some_and(|leaf| leaf.typed.is_some()) {
            return Ok(None);
        }
        let mut transaction = self.pool.begin().await?;
        // `<%` matches at the word similarity threshold of this transaction.
        sqlx::query("SELECT set_config('pg_trgm.word_similarity_threshold', $1, true)")
            .bind(FUZZY_WORD_SIMILARITY.to_string())
            .execute(&mut *transaction)
            .await?;
        let values = sqlx::query_scalar::<_, String>(
            r#"SELECT DISTINCT av.value_text
                 FROM attribute_values av
                 JOIN attributes a ON a.id = av.attribute_id
                  AND a.workspace_id = $1 AND a.deleted_at IS NULL AND a.tags ? $2
                  AND ($3::text IS NULL OR a.code = $3)
                WHERE av.workspace_id = $1 AND av.active
                  AND av.relationship_target_record_id IS NULL
                  AND $4 <% av.value_text AND av.value_text NOT ILIKE $5
                LIMIT $6"#,
        )
        .bind(self.workspace_id.0)
        .bind(FUZZY_SEARCH_TAG)
        .bind(leaf.map(|leaf| leaf.code.as_str()))
        .bind(fuzzy)
        .bind(search_pattern(term))
        .bind(MAX_SIMILAR_VALUES as i64 + 1)
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(Some(if values.len() > MAX_SIMILAR_VALUES {
            SimilarValues::Compared(fuzzy.to_owned())
        } else {
            SimilarValues::Listed(values)
        }))
    }

    /// The terms that let a plain term match through the relationship paths
    /// of the selected blueprint's `dropdown_option` label, each an
    /// alternative to the term before it. A path that no longer resolves, or
    /// that the term cannot compare, such as text on a number, adds nothing.
    /// A reader who may not read every record of the blueprints on a path
    /// matches only the linked records they may read, at most
    /// [`MAX_LABEL_PATH_MATCHES`] of them, so search never reveals a value of
    /// a record its label hides.
    async fn label_path_terms(
        &self,
        selected: &BlueprintWithAttributes,
        term: &SearchTerm,
        reads: &mut HashMap<String, bool>,
    ) -> Result<Vec<ResolvedTextTerm>, RepositoryError> {
        let mut terms = Vec::new();
        for path in super::label_paths::label_paths(&selected.blueprint.views) {
            let path_term = SearchTerm {
                selector: Some(path.to_owned()),
                ..term.clone()
            };
            let plan = match self.compile_search_term(selected, &path_term).await {
                // A label path names relationships of the blueprint, never a
                // reverse hop.
                Ok(plan @ TermPlan::Relationship { reverse: None, .. }) => plan,
                Ok(_)
                | Err(
                    RepositoryError::InvalidSearchQuery(_)
                    | RepositoryError::RelationshipPathConflict(_)
                    | RepositoryError::AmbiguousReverseRelationship { .. },
                ) => continue,
                Err(error) => return Err(error),
            };
            let TermPlan::Relationship {
                fields,
                source_blueprint_ids,
                target_blueprint_ids,
                attribute,
                reverse: None,
            } = plan
            else {
                unreachable!("matched a relationship plan above");
            };
            // The blueprints of the records the path passes through and ends on.
            let hop_blueprints: Vec<Uuid> = source_blueprint_ids
                .iter()
                .skip(1)
                .flatten()
                .copied()
                .collect();
            let reads_all = match reads.get(path) {
                Some(reads_all) => *reads_all,
                None => {
                    let reads_all = self
                        .actor_reads_blueprints(hop_blueprints.iter().chain(&target_blueprint_ids))
                        .await?;
                    reads.insert(path.to_owned(), reads_all);
                    reads_all
                }
            };
            let plan = if reads_all {
                TermPlan::Relationship {
                    fields,
                    source_blueprint_ids,
                    target_blueprint_ids,
                    attribute,
                    reverse: None,
                }
            } else {
                // Through blueprints the reader reads only in part, a path
                // matches the readable records it ends on; one through
                // records they may not all read matches nothing.
                let Some(leaf) = attribute.filter(|_| hop_blueprints.is_empty()) else {
                    continue;
                };
                let ids = self
                    .readable_label_path_matches(&path_term, &leaf.code, &target_blueprint_ids)
                    .await?;
                if ids.is_empty() {
                    continue;
                }
                TermPlan::Ids {
                    fields,
                    source_blueprint_ids,
                    target_blueprint_ids,
                    ids,
                    reverse: None,
                }
            };
            let similar = self.similar_search_values(&path_term, &plan).await?;
            let mut resolved = resolved_text_term(selected.blueprint.id, &path_term, plan, similar);
            resolved.or_previous = true;
            terms.push(resolved);
        }
        Ok(terms)
    }

    /// The selectors a plain term also matches through: each relationship of
    /// the records that are part of the selected ones, through the
    /// `owned_records` attribute that owns them, such as `lines.item`
    /// searching orders, leaving out those back to the selected blueprint,
    /// the `back_link` among them.
    async fn owned_record_selectors(
        &self,
        selected: &BlueprintWithAttributes,
    ) -> Result<Vec<String>, RepositoryError> {
        let code = &selected.blueprint.code;
        Ok(self
            .owned_links(code)
            .await?
            .iter()
            .flat_map(|link| {
                super::reverse_hops::contained_relationships(&link.source, code).map(|attribute| {
                    format!("{}{FIELD_PATH_SEPARATOR}{}", link.attribute, attribute.code)
                })
            })
            .collect())
    }

    /// The terms that let a plain term match free text on the records that
    /// the records part of the selected ones link to, each an alternative to
    /// the term before it: an order by the items on its lines. A selector
    /// that no longer resolves as a reverse hop, such as one whose blueprint
    /// is named like a relationship of the selected blueprint, adds nothing,
    /// and so does one through blueprints the reader may not read every
    /// record of, so search never reveals what a hidden record holds.
    async fn owned_record_terms(
        &self,
        selected: &BlueprintWithAttributes,
        term: &SearchTerm,
        selectors: &[String],
        reads: &mut HashMap<String, bool>,
    ) -> Result<Vec<ResolvedTextTerm>, RepositoryError> {
        let mut terms = Vec::new();
        for selector in selectors {
            if reads.get(selector) == Some(&false) {
                continue;
            }
            let path_term = SearchTerm {
                selector: Some(selector.clone()),
                ..term.clone()
            };
            let plan = match self.compile_search_term(selected, &path_term).await {
                Ok(
                    plan @ TermPlan::Relationship {
                        reverse: Some(_),
                        attribute: None,
                        ..
                    },
                ) => plan,
                Ok(_)
                | Err(
                    RepositoryError::InvalidSearchQuery(_)
                    | RepositoryError::RelationshipPathConflict(_)
                    | RepositoryError::AmbiguousReverseRelationship { .. },
                ) => {
                    reads.insert(selector.clone(), false);
                    continue;
                }
                Err(error) => return Err(error),
            };
            let TermPlan::Relationship {
                target_blueprint_ids,
                reverse: Some(hop),
                ..
            } = &plan
            else {
                unreachable!("matched a reverse relationship plan above");
            };
            let readable = match reads.get(selector) {
                Some(readable) => *readable,
                None => {
                    let readable = hop.readable
                        && self
                            .actor_reads_blueprints(target_blueprint_ids.iter())
                            .await?;
                    reads.insert(selector.clone(), readable);
                    readable
                }
            };
            if !readable {
                continue;
            }
            let similar = self.similar_search_values(&path_term, &plan).await?;
            let mut resolved = resolved_text_term(selected.blueprint.id, &path_term, plan, similar);
            resolved.or_previous = true;
            terms.push(resolved);
        }
        Ok(terms)
    }

    /// Whether the actor may read every record of each of `blueprints`:
    /// through a workspace or blueprint-family grant, and a token that
    /// allows reading. Without an actor, the caller authorized the read.
    pub(super) async fn actor_reads_blueprints(
        &self,
        blueprints: impl Iterator<Item = &Uuid>,
    ) -> Result<bool, RepositoryError> {
        let Some(actor) = self.authorization_actor else {
            return Ok(true);
        };
        let blueprints: Vec<Uuid> = blueprints
            .copied()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if !self
            .principal_token_permits(actor, self.workspace_id.0, Permission::RecordsRead)
            .await?
        {
            return Ok(false);
        }
        let granted = self
            .authorized_target_ids(
                actor.user_id,
                self.workspace_id.0,
                Permission::RecordsRead,
                super::authorization::AuthorizationTargetKind::Blueprint,
                &blueprints,
            )
            .await?;
        Ok(blueprints
            .iter()
            .all(|blueprint| granted.contains(blueprint)))
    }

    /// The records of `blueprints` whose `leaf` value contains a term, as a
    /// plain term matches values, that the actor may read: at most
    /// [`MAX_LABEL_PATH_MATCHES`], lowest IDs first.
    async fn readable_label_path_matches(
        &self,
        term: &SearchTerm,
        leaf: &str,
        blueprints: &[Uuid],
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let value = if text_only_search(&term.value) {
            "av.value_text"
        } else {
            "COALESCE(av.value_text, av.value_number::text, av.value_integer::text, \
             av.value_boolean::text, av.value_date::text, av.value_datetime::text, \
             av.value_time::text)"
        };
        // Readability is checked per page of matches, so unreadable records
        // cannot crowd every readable one out of the limit.
        let sql = format!(
            r#"SELECT DISTINCT e.id FROM records e
               JOIN attribute_values av ON av.record_id = e.id AND av.workspace_id = $1
                AND av.active AND av.relationship_target_record_id IS NULL
               JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = $1
                AND a.deleted_at IS NULL AND a.code = $3
               WHERE e.workspace_id = $1 AND e.deleted_at IS NULL AND e.blueprint_id = ANY($2)
                 AND {value} ILIKE $4 AND ($6::uuid IS NULL OR e.id > $6)
               ORDER BY e.id LIMIT $5"#
        );
        let mut matches = Vec::new();
        let mut after: Option<Uuid> = None;
        for page in 1..=MAX_LABEL_PATH_MATCH_PAGES {
            let ids: Vec<Uuid> = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
                .bind(self.workspace_id.0)
                .bind(blueprints)
                .bind(leaf)
                .bind(search_pattern(term))
                .bind(MAX_LABEL_PATH_MATCHES)
                .bind(after)
                .fetch_all(&self.pool)
                .await?;
            let exhausted = ids.len() < MAX_LABEL_PATH_MATCHES as usize;
            after = ids.last().copied();
            let readable = self.actor_readable_record_ids(&ids).await?;
            matches.extend(
                ids.into_iter()
                    .filter(|id| Self::actor_may_read(&readable, id)),
            );
            if exhausted
                || matches.len() >= MAX_LABEL_PATH_MATCHES as usize
                || page == MAX_LABEL_PATH_MATCH_PAGES
            {
                break;
            }
        }
        matches.truncate(MAX_LABEL_PATH_MATCHES as usize);
        Ok(matches)
    }

    async fn compile_search_term(
        &self,
        selected: &BlueprintWithAttributes,
        term: &SearchTerm,
    ) -> Result<TermPlan, RepositoryError> {
        let alias = |name: &str| {
            name.eq_ignore_ascii_case(&selected.blueprint.code)
                || name.eq_ignore_ascii_case(&selected.blueprint.name)
        };
        let Some(selector) = &term.selector else {
            return Ok(TermPlan::Any);
        };
        if selector == "*" {
            return Ok(TermPlan::Reachable);
        }
        let parts: Vec<_> = selector.split('.').collect();
        if parts.len() > MAX_RELATIONSHIP_HOPS + 1 || parts.iter().any(|part| part.is_empty()) {
            return Err(RepositoryError::InvalidSearchQuery(
                "search selector may contain at most three relationship hops and a scalar leaf"
                    .into(),
            ));
        }
        if let Some((leaf, path)) = parts.split_last()
            && leaf.eq_ignore_ascii_case(ID_SELECTOR)
        {
            let ids = parse_search_ids(term)?;
            let path = match path {
                [name] if alias(name) => {
                    self.ensure_unambiguous_name(name, selected).await?;
                    &[][..]
                }
                path => path,
            };
            let (reverse, source, path) = self.search_path_start(selected, selector, path).await?;
            let (fields, source_blueprint_ids, targets) =
                self.search_relationship_path(&source, path).await?;
            return Ok(TermPlan::Ids {
                fields,
                source_blueprint_ids,
                target_blueprint_ids: targets.iter().map(|target| target.id).collect(),
                ids,
                reverse,
            });
        }
        if parts.len() == 1 && alias(parts[0]) {
            self.ensure_unambiguous_name(parts[0], selected).await?;
            return Ok(TermPlan::SelectedAttribute(None));
        }
        if parts.len() == 2 && alias(parts[0]) {
            self.ensure_unambiguous_name(parts[0], selected).await?;
            let attribute = selected
                .attributes
                .iter()
                .find(|a| {
                    a.code.eq_ignore_ascii_case(parts[1]) && a.value_type != ValueType::Relationship
                })
                .ok_or_else(|| {
                    RepositoryError::InvalidSearchQuery(format!(
                        "unknown selected-blueprint attribute '{}'",
                        parts[1]
                    ))
                })?;
            return Ok(TermPlan::SelectedAttribute(Some(SearchLeaf::new(
                term,
                &attribute.code,
                attribute.value_type,
            )?)));
        }
        if parts.len() == 1 {
            if let Some(attribute) = selected.attributes.iter().find(|a| {
                a.code.eq_ignore_ascii_case(parts[0]) && a.value_type != ValueType::Relationship
            }) {
                return Ok(TermPlan::SelectedAttribute(Some(SearchLeaf::new(
                    term,
                    &attribute.code,
                    attribute.value_type,
                )?)));
            }
            let (reverse, source, path) =
                self.search_path_start(selected, selector, &parts).await?;
            if reverse.is_none()
                && !selected.attributes.iter().any(|a| {
                    a.code.eq_ignore_ascii_case(parts[0]) && a.value_type == ValueType::Relationship
                })
            {
                return Err(RepositoryError::InvalidSearchQuery(format!(
                    "unknown search selector '{}'",
                    parts[0]
                )));
            }
            let (fields, source_blueprint_ids, targets) =
                self.search_relationship_path(&source, path).await?;
            return Ok(TermPlan::Relationship {
                fields,
                source_blueprint_ids,
                target_blueprint_ids: targets.iter().map(|target| target.id).collect(),
                attribute: None,
                reverse,
            });
        }
        let (reverse, source, path) = self
            .search_path_start(selected, selector, &parts[..parts.len() - 1])
            .await?;
        let (fields, source_blueprint_ids, targets) =
            self.search_relationship_path(&source, path).await?;
        let leaf = parts[parts.len() - 1];
        let unknown_leaf = || {
            RepositoryError::InvalidSearchQuery(format!("unknown scalar search-path leaf '{leaf}'"))
        };
        // With several target blueprints the term matches on those that have
        // the attribute, such as `item.sku` on products but not materials.
        // They declare it with one value type, so one comparison suits all.
        let segment = resolve_in(
            selector,
            leaf,
            targets
                .iter()
                .map(|target| (target.code.as_str(), &*target.attributes)),
            CodeMatch::IgnoreCase,
        )
        .map_err(|error| RepositoryError::from_path_error(error, |_| unknown_leaf()))?;
        // `order_line.item:widget` is `item:widget` on the linking records:
        // free text on the records their relationship reaches.
        if reverse.is_some() && path.is_empty() && segment.value_type == ValueType::Relationship {
            let (fields, source_blueprint_ids, targets) =
                self.search_relationship_path(&source, &[leaf]).await?;
            return Ok(TermPlan::Relationship {
                fields,
                source_blueprint_ids,
                target_blueprint_ids: targets.iter().map(|target| target.id).collect(),
                attribute: None,
                reverse,
            });
        }
        if !segment.value_type.is_scalar() {
            return Err(unknown_leaf());
        }
        let leaf = SearchLeaf::new(term, &segment.first().code, segment.value_type)?;
        Ok(TermPlan::Relationship {
            fields,
            source_blueprint_ids,
            target_blueprint_ids: targets
                .iter()
                .filter(|target| {
                    segment
                        .declarations
                        .iter()
                        .any(|(blueprint, _)| *blueprint == target.code)
                })
                .map(|target| target.id)
                .collect(),
            attribute: Some(leaf),
            reverse,
        })
    }

    /// Where the hops of a selector `path` start: from the selected blueprint,
    /// or, when the first part names neither one of its relationships nor the
    /// blueprint itself but a blueprint linking to it, from that blueprint
    /// through a reverse hop. Returns the hop, the blueprint the remaining
    /// hops start from, and those hops.
    async fn search_path_start<'p>(
        &self,
        selected: &BlueprintWithAttributes,
        selector: &str,
        path: &'p [&'p str],
    ) -> Result<(Option<ReverseHop>, PathBlueprint, &'p [&'p str]), RepositoryError> {
        let own = || PathBlueprint {
            id: selected.blueprint.id,
            code: selected.blueprint.code.clone(),
            name: Some(selected.blueprint.name.clone()),
            attributes: selected.attributes.as_slice().into(),
        };
        let Some((first, rest)) = path.split_first() else {
            return Ok((None, own(), path));
        };
        let names_selected = first.eq_ignore_ascii_case(&selected.blueprint.code)
            || first.eq_ignore_ascii_case(&selected.blueprint.name);
        let names_relationship = selected.attributes.iter().any(|attribute| {
            attribute.code.eq_ignore_ascii_case(first)
                && attribute.value_type == ValueType::Relationship
        });
        if names_selected || names_relationship {
            return Ok((None, own(), path));
        }
        match self
            .resolve_reverse_hop(&selected.blueprint.code, selector, first)
            .await?
        {
            Some(resolved) => Ok((Some(resolved.hop), resolved.source, rest)),
            None => Ok((None, own(), path)),
        }
    }

    /// Walks named relationships from `source`, the selected blueprint or the
    /// blueprint a reverse hop reaches, matching their
    /// codes without regard to case, by the rule in
    /// [`attricat_validation::relationship_path`]. Returns the relationship
    /// codes, the blueprints each hop starts from, and the blueprints the path
    /// ends on.
    async fn search_relationship_path(
        &self,
        source: &PathBlueprint,
        path: &[&str],
    ) -> Result<(Vec<String>, Vec<Vec<Uuid>>, Vec<PathBlueprint>), RepositoryError> {
        if path.is_empty() {
            return Ok((Vec::new(), Vec::new(), vec![source.clone()]));
        }
        let selector = path.join(FIELD_PATH_SEPARATOR);
        let walked = walk_hops(
            &selector,
            path,
            (source.code.as_str(), &*source.attributes),
            CodeMatch::IgnoreCase,
            self,
        )
        .await
        .map_err(|error| {
            error.into_repository(|error| {
                RepositoryError::InvalidSearchQuery(format!("search path '{selector}' {error}"))
            })
        })?;
        // Each hop starts from the source, then from the targets of the hop
        // before it.
        let source_blueprint_ids = std::iter::once(vec![source.id])
            .chain(
                walked.frontiers[..walked.frontiers.len() - 1]
                    .iter()
                    .map(|frontier| frontier.iter().map(|target| target.id).collect()),
            )
            .collect();
        let WalkedHops {
            relationships,
            mut frontiers,
            ..
        } = walked;
        let targets = frontiers.pop().unwrap_or_default();
        Ok((relationships, source_blueprint_ids, targets))
    }

    async fn ensure_unambiguous_name(
        &self,
        name: &str,
        selected: &BlueprintWithAttributes,
    ) -> Result<(), RepositoryError> {
        if !name.eq_ignore_ascii_case(&selected.blueprint.name) {
            return Ok(());
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(DISTINCT code) FROM blueprints WHERE lower(name) = lower($1) AND status = 'published' AND workspace_id = $2 AND deleted_at IS NULL")
            .bind(name).bind(self.workspace_id.0).fetch_one(&self.pool).await?;
        if count > 1 {
            return Err(RepositoryError::InvalidSearchQuery(format!(
                "blueprint name '{}' is ambiguous; use its code",
                name
            )));
        }
        Ok(())
    }

    /// Global traversal is deliberately isolated from qualified selector search:
    /// it has a request-shared cardinality budget and runs every read under a
    /// short transaction-local PostgreSQL timeout. A rejected traversal returns
    /// before any result page or facet is computed.
    async fn resolve_global_search_term(
        &self,
        selected: &BlueprintWithAttributes,
        selected_version: Option<i64>,
        term: SearchTerm,
        budget: &mut GlobalSearchBudget,
    ) -> Result<HashSet<Uuid>, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("SET LOCAL statement_timeout = '250ms'")
            .execute(&mut *transaction)
            .await
            .map_err(global_search_error)?;
        let pattern = search_pattern(&term);
        let sql = if text_only_search(&term.value) {
            r#"WITH matching_values AS MATERIALIZED (
                    SELECT record_id, attribute_id FROM attribute_values
                    WHERE workspace_id = $2 AND active AND relationship_target_record_id IS NULL
                      AND value_text ILIKE $1
                )
                SELECT DISTINCT e.id, a.code FROM matching_values av
                JOIN attributes a ON a.id = av.attribute_id AND a.deleted_at IS NULL
                JOIN records e ON e.id = av.record_id
                WHERE e.deleted_at IS NULL AND e.workspace_id = $2 AND a.workspace_id = $2
                ORDER BY e.id, a.code LIMIT $3"#
        } else {
            r#"SELECT DISTINCT e.id, a.code FROM records e
                JOIN attribute_values av ON av.record_id = e.id
                JOIN attributes a ON a.id = av.attribute_id AND a.deleted_at IS NULL
                WHERE e.deleted_at IS NULL AND e.workspace_id = $2 AND av.workspace_id = $2
                  AND a.workspace_id = $2 AND av.active AND av.relationship_target_record_id IS NULL
                  AND COALESCE(av.value_text, av.value_number::text, av.value_integer::text,
                      av.value_boolean::text, av.value_date::text, av.value_datetime::text,
                      av.value_time::text) ILIKE $1
                ORDER BY e.id, a.code LIMIT $3"#
        };
        let rows = sqlx::query_as::<_, (Uuid, String)>(sql)
            .bind(pattern)
            .bind(self.workspace_id.0)
            .bind(budget.remaining_matches_plus_one()? as i64)
            .fetch_all(&mut *transaction)
            .await
            .map_err(global_search_error)?;
        budget.consume_matches(rows.len())?;

        let mut visited = HashSet::new();
        let mut frontier = VecDeque::new();
        for (id, _) in rows {
            if visited.insert(id) {
                budget.consume_records(1)?;
                frontier.push_back(id);
            }
        }

        // Each level is read as one ordered batch, so the budgets stop at the
        // same edge every time.
        for _ in 1..=MAX_RELATIONSHIP_HOPS {
            let level: Vec<_> = frontier.drain(..).collect();
            if level.is_empty() {
                break;
            }
            budget.consume_frontier(level.len())?;
            let edges = sqlx::query_as::<_, (Uuid, String, Uuid)>(
                r#"SELECT DISTINCT source.id, a.code, av.relationship_target_record_id
                FROM records source JOIN attribute_values av ON av.record_id = source.id
                JOIN attributes a ON a.id = av.attribute_id AND a.deleted_at IS NULL
                JOIN records target ON target.id = av.relationship_target_record_id
                WHERE source.deleted_at IS NULL AND target.deleted_at IS NULL AND av.active
                  AND source.workspace_id = $2 AND target.workspace_id = $2
                  AND av.workspace_id = $2 AND a.workspace_id = $2
                  AND av.relationship_target_record_id = ANY($1) AND a.value_type = 'relationship'
                ORDER BY source.id, a.code, av.relationship_target_record_id LIMIT $3"#,
            )
            .bind(&level)
            .bind(self.workspace_id.0)
            .bind(budget.remaining_edges_plus_one()? as i64)
            .fetch_all(&mut *transaction)
            .await
            .map_err(global_search_error)?;
            budget.consume_edges(edges.len())?;
            // Check the next BFS layer before admitting its nodes to the
            // visited set. Otherwise the equal-sized visited cap can mask an
            // oversized frontier and make that independent guard unreachable.
            let next_frontier: HashSet<_> = edges
                .iter()
                .filter_map(|(source, _, _)| (!visited.contains(source)).then_some(*source))
                .collect();
            budget.consume_frontier(next_frontier.len())?;
            for (source, _, _) in edges {
                if visited.insert(source) {
                    budget.consume_records(1)?;
                    frontier.push_back(source);
                }
            }
        }
        let selected_ids = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM records WHERE blueprint_id = $1 AND ($2::bigint IS NULL OR blueprint_version = $2) AND deleted_at IS NULL AND id = ANY($3) AND workspace_id = $4",
        )
        .bind(selected.blueprint.id).bind(selected_version).bind(visited.into_iter().collect::<Vec<_>>())
        .bind(self.workspace_id.0)
        .fetch_all(&mut *transaction).await.map_err(global_search_error)?;
        transaction.commit().await.map_err(global_search_error)?;
        metrics::histogram!("attricat_global_relationship_search_matches")
            .record(budget.matches as f64);
        metrics::histogram!("attricat_global_relationship_search_records")
            .record(budget.records as f64);
        metrics::histogram!("attricat_global_relationship_search_edges")
            .record(budget.edges as f64);
        tracing::info!(
            matches = budget.matches,
            records = budget.records,
            edges = budget.edges,
            "global relationship search resolved"
        );
        Ok(selected_ids.into_iter().collect())
    }
}

const MAX_GLOBAL_SEARCH_MATCHES: usize = 1_000;
const MAX_GLOBAL_SEARCH_RECORDS: usize = 5_000;
const MAX_GLOBAL_SEARCH_EDGES: usize = 10_000;
const MAX_GLOBAL_SEARCH_FRONTIER: usize = 5_000;
const GLOBAL_SEARCH_TOTAL_METRIC: &str = "attricat_global_relationship_search_total";
/// Budget dimensions reported by [`RepositoryError::RelationshipSearchBudgetExceeded`].
const MATCHES_DIMENSION: &str = "matching_values";
const RECORDS_DIMENSION: &str = "records";
const EDGES_DIMENSION: &str = "relationship_edges";
const FRONTIER_DIMENSION: &str = "frontier";

#[derive(Default)]
struct GlobalSearchBudget {
    matches: usize,
    records: usize,
    edges: usize,
}

impl GlobalSearchBudget {
    fn remaining_matches_plus_one(&self) -> Result<usize, RepositoryError> {
        Self::remaining(MAX_GLOBAL_SEARCH_MATCHES, self.matches, MATCHES_DIMENSION)
    }
    fn remaining_edges_plus_one(&self) -> Result<usize, RepositoryError> {
        Self::remaining(MAX_GLOBAL_SEARCH_EDGES, self.edges, EDGES_DIMENSION)
    }
    fn remaining(
        limit: usize,
        used: usize,
        dimension: &'static str,
    ) -> Result<usize, RepositoryError> {
        limit
            .checked_sub(used)
            .and_then(|remaining| remaining.checked_add(1))
            .ok_or(RepositoryError::RelationshipSearchBudgetExceeded { dimension })
    }
    fn consume_matches(&mut self, count: usize) -> Result<(), RepositoryError> {
        self.matches += count;
        self.check(self.matches, MAX_GLOBAL_SEARCH_MATCHES, MATCHES_DIMENSION)
    }
    fn consume_frontier(&mut self, count: usize) -> Result<(), RepositoryError> {
        self.check(count, MAX_GLOBAL_SEARCH_FRONTIER, FRONTIER_DIMENSION)
    }
    fn consume_records(&mut self, count: usize) -> Result<(), RepositoryError> {
        self.records += count;
        self.check(self.records, MAX_GLOBAL_SEARCH_RECORDS, RECORDS_DIMENSION)
    }
    fn consume_edges(&mut self, count: usize) -> Result<(), RepositoryError> {
        self.edges += count;
        self.check(self.edges, MAX_GLOBAL_SEARCH_EDGES, EDGES_DIMENSION)
    }
    fn check(
        &self,
        actual: usize,
        limit: usize,
        dimension: &'static str,
    ) -> Result<(), RepositoryError> {
        if actual > limit {
            Err(RepositoryError::RelationshipSearchBudgetExceeded { dimension })
        } else {
            Ok(())
        }
    }
}

/// PostgreSQL `query_canceled`, raised when `statement_timeout` expires.
const QUERY_CANCELED_SQLSTATE: &str = "57014";

fn global_search_error(error: sqlx::Error) -> RepositoryError {
    if error
        .as_database_error()
        .is_some_and(|database| database.code().as_deref() == Some(QUERY_CANCELED_SQLSTATE))
    {
        RepositoryError::RelationshipSearchTimedOut
    } else {
        RepositoryError::Database(error)
    }
}

#[derive(Clone)]
struct SearchTerm {
    original: String,
    selector: Option<String>,
    value: String,
    prefix: bool,
}

/// The attribute a qualified term matches on.
#[derive(Clone, Debug)]
struct SearchLeaf {
    code: String,
    /// How the term compares the leaf's values; `None` matches their text.
    typed: Option<TypedMatch>,
}

impl SearchLeaf {
    /// The leaf `code` of `value_type`, as `term` compares it.
    fn new(term: &SearchTerm, code: &str, value_type: ValueType) -> Result<Self, RepositoryError> {
        let typed = match value_type {
            ValueType::Number => Some(parse_number_term(term, NumberColumn::Number)?),
            ValueType::Integer => Some(parse_number_term(term, NumberColumn::Integer)?),
            ValueType::Boolean => Some(parse_boolean_term(term)?),
            _ => None,
        };
        Ok(Self {
            code: code.to_owned(),
            typed,
        })
    }
}

/// A term compared by value instead of by text.
#[derive(Clone, Debug, PartialEq)]
enum TypedMatch {
    /// A `number` or `integer` leaf: values within the bounds.
    Number {
        column: NumberColumn,
        lower: Option<NumberBound>,
        upper: Option<NumberBound>,
    },
    /// A `boolean` leaf: exactly `true` or `false`.
    Boolean(bool),
}

/// The `attribute_values` column a numeric leaf stores its values in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum NumberColumn {
    Number,
    Integer,
}

impl NumberColumn {
    const fn sql(self) -> &'static str {
        match self {
            Self::Number => "value_number",
            Self::Integer => "value_integer",
        }
    }

    const fn sql_type(self) -> &'static str {
        match self {
            Self::Number => "numeric",
            Self::Integer => "bigint",
        }
    }
}

/// One end of a numeric term's range.
#[derive(Clone, Copy, Debug, PartialEq)]
struct NumberBound {
    value: Decimal,
    inclusive: bool,
}

/// Which end of a range a comparison bounds.
#[derive(Clone, Copy)]
enum BoundSide {
    Lower,
    Upper,
}

/// Separates the ends of a closed numeric range, as in `width_mm:40..60`.
const NUMBER_RANGE_SEPARATOR: &str = "..";
/// An optional prefix of an exact numeric term, as in `width_mm:=4`.
const NUMBER_EQUALS: char = '=';
/// Leading comparison operators of a numeric term with the end they bound
/// and whether it is included, longest first so `>=` is not read as `>`.
const NUMBER_COMPARISONS: [(&str, BoundSide, bool); 4] = [
    (">=", BoundSide::Lower, true),
    ("<=", BoundSide::Upper, true),
    (">", BoundSide::Lower, false),
    ("<", BoundSide::Upper, false),
];

/// The canonical spellings of a boolean term.
const TRUE_TERM: &str = "true";
const FALSE_TERM: &str = "false";

/// A term on a number or integer leaf: `4` (or `=4`), `>4`, `>=4`, `<4`,
/// `<=4` or `40..60`, with a decimal point or comma. An integer leaf takes
/// whole numbers only.
fn parse_number_term(
    term: &SearchTerm,
    column: NumberColumn,
) -> Result<TypedMatch, RepositoryError> {
    if term.prefix {
        return Err(RepositoryError::InvalidSearchQuery(format!(
            "wildcards are not allowed in a number search term: '{}'",
            term.original
        )));
    }
    let number = |text: &str| parse_search_number(text, column, term);
    let between = |lower, upper| TypedMatch::Number {
        column,
        lower,
        upper,
    };
    let value = term.value.as_str();
    if let Some((operator, side, inclusive)) = NUMBER_COMPARISONS
        .iter()
        .find(|(operator, ..)| value.starts_with(operator))
    {
        let bound = Some(NumberBound {
            value: number(&value[operator.len()..])?,
            inclusive: *inclusive,
        });
        return Ok(match side {
            BoundSide::Lower => between(bound, None),
            BoundSide::Upper => between(None, bound),
        });
    }
    let value = value.strip_prefix(NUMBER_EQUALS).unwrap_or(value);
    let (from, to) = match value.split_once(NUMBER_RANGE_SEPARATOR) {
        Some((from, to)) => (number(from)?, number(to)?),
        None => {
            let exact = number(value)?;
            (exact, exact)
        }
    };
    if from > to {
        return Err(RepositoryError::InvalidSearchQuery(format!(
            "the range in search term '{}' starts after it ends",
            term.original
        )));
    }
    let inclusive = |value| {
        Some(NumberBound {
            value,
            inclusive: true,
        })
    };
    Ok(between(inclusive(from), inclusive(to)))
}

/// A plain decimal number: an optional sign, digits, and optionally a
/// decimal point or comma followed by more digits. Exponents, `inf` and
/// `NaN` are not numbers here.
fn parse_search_number(
    text: &str,
    column: NumberColumn,
    term: &SearchTerm,
) -> Result<Decimal, RepositoryError> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (whole, fraction) = match digits.split_once(['.', ',']) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let not_a_number = || {
        RepositoryError::InvalidSearchQuery(format!(
            "'{text}' is not a number in search term '{}'",
            term.original
        ))
    };
    if !all_digits(whole) || !fraction.is_none_or(all_digits) {
        return Err(not_a_number());
    }
    let value: Decimal = text.replace(',', ".").parse().map_err(|_| not_a_number())?;
    if column == NumberColumn::Integer && (!value.fract().is_zero() || value.to_i64().is_none()) {
        return Err(RepositoryError::InvalidSearchQuery(format!(
            "'{text}' is not a whole number in search term '{}', whose attribute holds integers",
            term.original
        )));
    }
    Ok(value.normalize())
}

/// A term on a boolean leaf: `true` or `false`, in any case.
fn parse_boolean_term(term: &SearchTerm) -> Result<TypedMatch, RepositoryError> {
    if !term.prefix {
        if term.value.eq_ignore_ascii_case(TRUE_TERM) {
            return Ok(TypedMatch::Boolean(true));
        }
        if term.value.eq_ignore_ascii_case(FALSE_TERM) {
            return Ok(TypedMatch::Boolean(false));
        }
    }
    Err(RepositoryError::InvalidSearchQuery(format!(
        "search term '{}' must be {TRUE_TERM} or {FALSE_TERM}",
        term.original
    )))
}
enum TermPlan {
    Any,
    Reachable,
    SelectedAttribute(Option<SearchLeaf>),
    /// A term matched on the records a relationship path reaches. The last
    /// hop may link to several blueprints; `target_blueprint_ids` are those
    /// the term is matched on (with `attribute`, the ones that have it).
    Relationship {
        fields: Vec<String>,
        /// The blueprints each hop starts from.
        source_blueprint_ids: Vec<Vec<Uuid>>,
        target_blueprint_ids: Vec<Uuid>,
        attribute: Option<SearchLeaf>,
        /// The path starts by reaching back to the records linking to the
        /// selected ones, and `fields` continue from those.
        reverse: Option<ReverseHop>,
    },
    /// `@id:a,b` or `relationship.@id:a,b`: records with one of the listed IDs,
    /// on the selected blueprint or reached through the relationship path.
    Ids {
        fields: Vec<String>,
        source_blueprint_ids: Vec<Vec<Uuid>>,
        target_blueprint_ids: Vec<Uuid>,
        ids: Vec<Uuid>,
        reverse: Option<ReverseHop>,
    },
}
/// Linked records one relationship cell of a table lists.
const MAX_TABLE_RELATIONSHIP_ITEMS: usize = 5;
/// Linked records a plain term matches through one label path for a reader
/// who may read only some of the path's records. A term matching more finds
/// the records linked to the first of them, by ID.
const MAX_LABEL_PATH_MATCHES: i64 = 200;
/// How many pages of [`MAX_LABEL_PATH_MATCHES`] candidates a plain term scans
/// for records the reader may read, so one term stays a bounded number of
/// queries however many records it matches.
const MAX_LABEL_PATH_MATCH_PAGES: usize = 10;
/// Path leaf that matches records by ID instead of by attribute value.
const ID_SELECTOR: &str = "@id";
/// Bounds one `@id` term; saved-view queries are length-limited as well.
const MAX_SEARCH_IDS: usize = 100;
fn parse_search_ids(term: &SearchTerm) -> Result<Vec<Uuid>, RepositoryError> {
    if term.prefix {
        return Err(RepositoryError::InvalidSearchQuery(format!(
            "wildcards are not allowed in an ID search term: '{}'",
            term.original
        )));
    }
    let mut ids = term
        .value
        .split(',')
        .map(|id| {
            Uuid::parse_str(id).map_err(|_| {
                RepositoryError::InvalidSearchQuery(format!(
                    "'{id}' is not a record ID in search term '{}'",
                    term.original
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > MAX_SEARCH_IDS {
        return Err(RepositoryError::InvalidSearchQuery(format!(
            "an ID search term may list at most {MAX_SEARCH_IDS} records"
        )));
    }
    Ok(ids)
}
fn parse_search_terms(query: &str) -> Result<Vec<SearchTerm>, RepositoryError> {
    query
        .split_whitespace()
        .map(|raw| {
            let (selector, value) = match raw.split_once(':') {
                Some((s, v)) if !s.is_empty() && !v.is_empty() && !v.contains(':') => {
                    (Some(s.to_owned()), v)
                }
                Some(_) => {
                    return Err(RepositoryError::InvalidSearchQuery(format!(
                        "malformed search term '{raw}'"
                    )));
                }
                None => (None, raw),
            };
            let prefix = value.ends_with('*');
            let value = value.strip_suffix('*').unwrap_or(value);
            if value.is_empty() || value.contains('*') {
                return Err(RepositoryError::InvalidSearchQuery(format!(
                    "wildcard is only allowed at the end of a search term: '{raw}'"
                )));
            }
            Ok(SearchTerm {
                original: raw.to_owned(),
                selector,
                value: value.to_owned(),
                prefix,
            })
        })
        .collect()
}
/// The ILIKE pattern of a term: its text is literal, so `%` and `_` in it are
/// ordinary characters.
fn search_pattern(term: &SearchTerm) -> String {
    let literal = term
        .value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    if term.prefix {
        format!("{literal}%")
    } else {
        format!("%{literal}%")
    }
}

/// The attribute tag that makes search also match values similar to a term,
/// such as another inflection of the same word.
pub const FUZZY_SEARCH_TAG: &str = "search:fuzzy";
/// Shorter terms are too short to compare by trigrams without noise.
const MIN_FUZZY_TERM_CHARS: usize = 4;
/// The trigram word similarity a value needs to match a term: "tarcze"
/// matches "tarcza" (0.56) and other inflections, and most typos that drop
/// or add a letter, but not swapped letters such as "tracza".
const FUZZY_WORD_SIMILARITY: f32 = 0.5;
/// The most similar values a fuzzy term lists for statements to look up.
const MAX_SIMILAR_VALUES: usize = 1_000;

/// The term to match values similar to: a whole alphabetic word or phrase of
/// at least [`MIN_FUZZY_TERM_CHARS`] characters. Prefix terms stay exact.
fn fuzzy_search_term(term: &SearchTerm) -> Option<&str> {
    (!term.prefix
        && text_only_search(&term.value)
        && term.value.chars().count() >= MIN_FUZZY_TERM_CHARS)
        .then_some(term.value.as_str())
}

/// A compiled term other than a global one, for statements to test, with the
/// similar values it matches when they are listed.
fn resolved_text_term(
    selected: Uuid,
    term: &SearchTerm,
    plan: TermPlan,
    similar: Option<SimilarValues>,
) -> ResolvedTextTerm {
    let (fields, sources, targets, leaf, ids, reverse) = match plan {
        TermPlan::Any | TermPlan::Reachable => {
            (Vec::new(), Vec::new(), vec![selected], None, None, None)
        }
        TermPlan::SelectedAttribute(leaf) => {
            (Vec::new(), Vec::new(), vec![selected], leaf, None, None)
        }
        TermPlan::Relationship {
            fields,
            source_blueprint_ids,
            target_blueprint_ids,
            attribute,
            reverse,
        } => (
            fields,
            source_blueprint_ids,
            target_blueprint_ids,
            attribute,
            None,
            reverse,
        ),
        TermPlan::Ids {
            fields,
            source_blueprint_ids,
            target_blueprint_ids,
            ids,
            reverse,
        } => (
            fields,
            source_blueprint_ids,
            target_blueprint_ids,
            None,
            Some(ids),
            reverse,
        ),
    };
    let levels: Vec<Vec<Uuid>> = sources.into_iter().chain([targets]).collect();
    let (attribute, typed) = match leaf {
        Some(SearchLeaf { code, typed }) => (Some(code), typed.map(typed_term_values)),
        None => (None, None),
    };
    ResolvedTextTerm {
        pattern: search_pattern(term),
        text_only: text_only_search(&term.value),
        attribute,
        similar: similar.filter(|_| typed.is_none()),
        typed,
        fields,
        // Through a reverse hop the path starts on the linking records only.
        selected_levels: if reverse.is_some() {
            vec![0]
        } else {
            (0..levels.len())
                .filter(|&level| levels[level].contains(&selected))
                .collect()
        },
        levels,
        ids,
        or_previous: false,
        reverse,
    }
}

/// The column, operators and bounds a typed term compares.
fn typed_term_values(typed: TypedMatch) -> TypedTermValues {
    match typed {
        TypedMatch::Number {
            column,
            lower,
            upper,
        } => TypedTermValues {
            column: column.sql(),
            column_type: column.sql_type(),
            bounds: [(lower, ">=", ">"), (upper, "<=", "<")]
                .into_iter()
                .filter_map(|(bound, inclusive, exclusive)| {
                    bound.map(|bound| {
                        let value = match column {
                            // The parser keeps integer bounds whole and in range.
                            NumberColumn::Integer => bound.value.trunc().normalize().to_string(),
                            NumberColumn::Number => bound.value.to_string(),
                        };
                        (
                            if bound.inclusive {
                                inclusive
                            } else {
                                exclusive
                            },
                            value,
                        )
                    })
                })
                .collect(),
        },
        TypedMatch::Boolean(value) => TypedTermValues {
            column: "value_boolean",
            column_type: "boolean",
            bounds: vec![("=", value.to_string())],
        },
    }
}

fn text_only_search(value: &str) -> bool {
    !value.eq_ignore_ascii_case(TRUE_TERM)
        && !value.eq_ignore_ascii_case(FALSE_TERM)
        && value.chars().any(|character| character.is_alphabetic())
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod global_search_budget_tests {
    use super::*;

    #[test]
    fn renumbers_placeholders_without_touching_other_dollars() {
        assert_eq!(
            renumber_parameters("a = $1 AND b = $12 AND $3[x] AND '$' AND $", |n| n + 10),
            "a = $11 AND b = $22 AND $13[x] AND '$' AND $"
        );
    }

    #[test]
    fn walks_from_a_root_to_a_nodes_parent() {
        let [a, b, c, e] = [1, 2, 3, 5].map(Uuid::from_u128);
        // Equally short ways up take the lowest parent: e → b → a.
        let parents = HashMap::from([(e, vec![c, b]), (c, vec![a]), (b, vec![a])]);
        assert_eq!(ancestor_path(&parents, e), vec![a, b]);
        assert_eq!(ancestor_path(&HashMap::new(), a), Vec::<Uuid>::new());
    }

    #[test]
    fn reaches_a_root_past_a_lowest_parent_that_loops() {
        let [a, b, c, d, root] = [1, 2, 3, 4, 5].map(Uuid::from_u128);
        // d's lowest parent b loops back through a; c leads to the root.
        let parents = HashMap::from([(d, vec![c, b]), (b, vec![a]), (a, vec![d]), (c, vec![root])]);
        assert_eq!(ancestor_path(&parents, d), vec![root, c]);
    }

    #[test]
    fn stops_where_a_path_without_a_root_repeats() {
        let [a, b, d] = [1, 2, 4].map(Uuid::from_u128);
        let parents = HashMap::from([(d, vec![b]), (b, vec![a]), (a, vec![d])]);
        assert_eq!(ancestor_path(&parents, d), vec![a, b]);
    }

    #[test]
    fn bounds_each_global_search_dimension_without_partial_results() {
        let mut budget = GlobalSearchBudget::default();
        budget.consume_matches(MAX_GLOBAL_SEARCH_MATCHES).unwrap();
        assert!(matches!(
            budget.consume_matches(1),
            Err(RepositoryError::RelationshipSearchBudgetExceeded {
                dimension: MATCHES_DIMENSION
            })
        ));

        let mut budget = GlobalSearchBudget::default();
        budget.consume_records(MAX_GLOBAL_SEARCH_RECORDS).unwrap();
        assert!(matches!(
            budget.consume_records(1),
            Err(RepositoryError::RelationshipSearchBudgetExceeded {
                dimension: RECORDS_DIMENSION
            })
        ));

        let mut budget = GlobalSearchBudget::default();
        budget.consume_edges(MAX_GLOBAL_SEARCH_EDGES).unwrap();
        assert!(matches!(
            budget.consume_edges(1),
            Err(RepositoryError::RelationshipSearchBudgetExceeded {
                dimension: EDGES_DIMENSION
            })
        ));
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod typed_search_term_tests {
    use super::*;

    fn term(raw: &str) -> SearchTerm {
        parse_search_terms(raw).unwrap().remove(0)
    }

    fn number(raw: &str, column: NumberColumn) -> Result<TypedMatch, RepositoryError> {
        parse_number_term(&term(raw), column)
    }

    fn parsed(raw: &str, column: NumberColumn) -> TypedMatch {
        number(raw, column).unwrap()
    }

    fn bounds(lower: Option<(&str, bool)>, upper: Option<(&str, bool)>) -> TypedMatch {
        bounds_in(NumberColumn::Number, lower, upper)
    }

    fn bounds_in(
        column: NumberColumn,
        lower: Option<(&str, bool)>,
        upper: Option<(&str, bool)>,
    ) -> TypedMatch {
        let bound = |(value, inclusive): (&str, bool)| NumberBound {
            value: value.parse().unwrap(),
            inclusive,
        };
        TypedMatch::Number {
            column,
            lower: lower.map(bound),
            upper: upper.map(bound),
        }
    }

    fn message(result: Result<TypedMatch, RepositoryError>) -> String {
        match result {
            Err(RepositoryError::InvalidSearchQuery(message)) => message,
            other => panic!("expected an invalid search query, got {other:?}"),
        }
    }

    #[test]
    fn an_exact_number_is_both_ends_of_a_closed_range() {
        let four = bounds(Some(("4", true)), Some(("4", true)));
        assert_eq!(parsed("width_mm:4", NumberColumn::Number), four);
        assert_eq!(parsed("width_mm:=4", NumberColumn::Number), four);
        assert_eq!(parsed("width_mm:4.00", NumberColumn::Number), four);
        assert_eq!(
            parsed("width_mm:-4", NumberColumn::Number),
            bounds(Some(("-4", true)), Some(("-4", true)))
        );
    }

    #[test]
    fn comparisons_bound_one_end() {
        assert_eq!(
            parsed("w:>4", NumberColumn::Number),
            bounds(Some(("4", false)), None)
        );
        assert_eq!(
            parsed("w:>=4", NumberColumn::Number),
            bounds(Some(("4", true)), None)
        );
        assert_eq!(
            parsed("w:<4", NumberColumn::Number),
            bounds(None, Some(("4", false)))
        );
        assert_eq!(
            parsed("w:<=4", NumberColumn::Number),
            bounds(None, Some(("4", true)))
        );
        assert_eq!(
            parsed("w:>-0.5", NumberColumn::Number),
            bounds(Some(("-0.5", false)), None)
        );
    }

    #[test]
    fn a_range_includes_both_ends() {
        assert_eq!(
            parsed("w:40..60", NumberColumn::Number),
            bounds(Some(("40", true)), Some(("60", true)))
        );
        assert_eq!(
            parsed("w:-1,5..2.5", NumberColumn::Number),
            bounds(Some(("-1.5", true)), Some(("2.5", true)))
        );
        assert_eq!(
            parsed("w:4..4", NumberColumn::Number),
            bounds(Some(("4", true)), Some(("4", true)))
        );
        assert!(message(number("w:60..40", NumberColumn::Number)).contains("starts after it ends"));
    }

    #[test]
    fn a_decimal_comma_reads_as_a_point() {
        assert_eq!(
            parsed("w:2,5", NumberColumn::Number),
            parsed("w:2.5", NumberColumn::Number)
        );
        assert_eq!(
            parsed("w:<=2,5", NumberColumn::Number),
            bounds(None, Some(("2.5", true)))
        );
    }

    #[test]
    fn other_text_is_not_a_number() {
        for raw in [
            "w:abc", "w:4mm", "w:1e3", "w:NaN", "w:inf", "w:.5", "w:5.", "w:1.2.3", "w:>", "w:>>4",
            "w:4..", "w:..4", "w:1...5", "w:--4", "w:4-",
        ] {
            assert!(
                message(number(raw, NumberColumn::Number)).contains("is not a number"),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_number_term_takes_no_wildcard() {
        assert!(
            message(number("w:4*", NumberColumn::Number)).contains("wildcards are not allowed")
        );
    }

    #[test]
    fn an_integer_leaf_takes_whole_numbers_only() {
        let integer = NumberColumn::Integer;
        assert_eq!(
            parsed("qty:4,0", integer),
            bounds_in(integer, Some(("4", true)), Some(("4", true)))
        );
        assert_eq!(
            parsed("qty:>=-2", integer),
            bounds_in(integer, Some(("-2", true)), None)
        );
        assert!(message(number("qty:4,5", integer)).contains("is not a whole number"));
        assert!(message(number("qty:1..2.5", integer)).contains("is not a whole number"));
        assert!(
            message(number("qty:99999999999999999999", integer)).contains("is not a whole number")
        );
    }

    #[test]
    fn a_boolean_term_is_true_or_false() {
        assert_eq!(
            parse_boolean_term(&term("active:TRUE")).unwrap(),
            TypedMatch::Boolean(true)
        );
        assert_eq!(
            parse_boolean_term(&term("active:false")).unwrap(),
            TypedMatch::Boolean(false)
        );
        for raw in ["active:yes", "active:t", "active:tr*", "active:1"] {
            assert!(
                message(parse_boolean_term(&term(raw))).contains("must be true or false"),
                "{raw}"
            );
        }
    }

    #[test]
    fn other_leaves_keep_text_matching() {
        for value_type in [ValueType::String, ValueType::Date, ValueType::Datetime] {
            let leaf = SearchLeaf::new(&term("code:4*"), "code", value_type).unwrap();
            assert_eq!(leaf.typed, None);
        }
        assert_eq!(search_pattern(&term("code:4")), "%4%");
    }
}

fn relationship_sort_reverse_joins(depth: usize) -> Result<String, RepositoryError> {
    if !(1..=MAX_RELATIONSHIP_HOPS).contains(&depth) {
        return Err(RepositoryError::SearchInvariant(
            "relationship sort path must contain one to three hops".to_owned(),
        ));
    }

    // The correlated lateral boundary keeps the ordered leaf scan outside the
    // reverse traversal. PostgreSQL can then use an incremental sort for source
    // ties instead of sorting the complete source candidate set before LIMIT.
    let mut sql =
        format!("JOIN LATERAL (SELECT path_source.id AS source_id FROM records target_{depth}");
    for level in (1..=depth).rev() {
        sql.push_str(&format!(
            " JOIN attribute_values edge_{level} ON edge_{level}.relationship_target_record_id = target_{level}.id \
             AND edge_{level}.workspace_id = $14 AND edge_{level}.active \
             JOIN attributes path_attribute_{level} ON path_attribute_{level}.id = edge_{level}.attribute_id \
             AND path_attribute_{level}.workspace_id = $14 AND path_attribute_{level}.code = $10[{level}] \
             AND path_attribute_{level}.value_type = 'relationship' \
             AND path_attribute_{level}.cardinality = 'one' AND path_attribute_{level}.deleted_at IS NULL \
             AND {context}",
            context = resolved_context(
                &format!("edge_{level}"),
                &format!("path_attribute_{level}"),
                "$15"
            ),
        ));
        if level == 1 {
            sql.push_str(
                " JOIN records path_source ON path_source.id = edge_1.record_id \
                 AND path_source.blueprint_id = path_attribute_1.blueprint_id \
                 AND path_source.blueprint_version = path_attribute_1.blueprint_version",
            );
        } else {
            let next = level - 1;
            sql.push_str(&format!(
                " JOIN records target_{next} ON target_{next}.id = edge_{level}.record_id \
                 AND target_{next}.workspace_id = $14 AND target_{next}.deleted_at IS NULL \
                 AND target_{next}.blueprint_id = path_attribute_{level}.blueprint_id \
                 AND target_{next}.blueprint_version = path_attribute_{level}.blueprint_version"
            ));
        }
    }
    sql.push_str(&format!(
        " WHERE target_{depth}.id = sort_value.record_id AND target_{depth}.deleted_at IS NULL ORDER BY path_source.id) resolved_source ON true \
         JOIN records e ON e.id = resolved_source.source_id AND e.workspace_id = $14 AND e.deleted_at IS NULL"
    ));
    Ok(sql)
}

fn relationship_sort_forward_joins(depth: usize) -> Result<String, RepositoryError> {
    if !(1..=MAX_RELATIONSHIP_HOPS).contains(&depth) {
        return Err(RepositoryError::SearchInvariant(
            "relationship sort path must contain one to three hops".to_owned(),
        ));
    }
    let mut sql = String::new();
    let mut source = String::from("e");
    for level in 1..=depth {
        sql.push_str(&format!(
            " LEFT JOIN attributes path_attribute_{level} ON path_attribute_{level}.blueprint_id = {source}.blueprint_id \
             AND path_attribute_{level}.blueprint_version = {source}.blueprint_version \
             AND path_attribute_{level}.workspace_id = $14 AND path_attribute_{level}.code = $10[{level}] \
             AND path_attribute_{level}.value_type = 'relationship' \
             AND path_attribute_{level}.cardinality = 'one' AND path_attribute_{level}.deleted_at IS NULL \
             LEFT JOIN attribute_values edge_{level} ON edge_{level}.record_id = {source}.id \
             AND edge_{level}.workspace_id = $14 AND edge_{level}.attribute_id = path_attribute_{level}.id \
             AND edge_{level}.active AND edge_{level}.relationship_target_record_id IS NOT NULL \
             AND {context} \
             LEFT JOIN records target_{level} ON target_{level}.id = edge_{level}.relationship_target_record_id \
             AND target_{level}.workspace_id = $14 AND target_{level}.deleted_at IS NULL",
            context = resolved_context(
                &format!("edge_{level}"),
                &format!("path_attribute_{level}"),
                "$15"
            ),
        ));
        source = format!("target_{level}");
    }
    sql.push_str(&format!(
        " LEFT JOIN attributes sort_attribute ON sort_attribute.blueprint_id = {source}.blueprint_id \
         AND sort_attribute.blueprint_version = {source}.blueprint_version \
         AND sort_attribute.workspace_id = $14 AND sort_attribute.code = $11 \
         AND sort_attribute.value_type = $12 AND sort_attribute.deleted_at IS NULL \
         AND sort_attribute.id = ANY($17) \
         LEFT JOIN attribute_values sort_value ON sort_value.record_id = {source}.id \
         AND sort_value.workspace_id = $14 AND sort_value.attribute_id = sort_attribute.id \
         AND sort_value.active AND sort_value.relationship_target_record_id IS NULL \
         AND {context}",
        context = resolved_context("sort_value", "sort_attribute", "$15"),
    ));
    Ok(sql)
}

/// Drops the extra row a page query fetched to detect a next page, and
/// returns the cursor of the last row kept when there is one.
pub(super) fn next_page_cursor<T, C>(
    rows: &mut Vec<T>,
    limit: i64,
    cursor: impl FnOnce(&T) -> C,
) -> Option<C> {
    let limit = limit as usize;
    if rows.len() <= limit {
        return None;
    }
    rows.truncate(limit);
    rows.last().map(cursor)
}

/// The revision's `{code: context_fallback}` map for the record aliased
/// `record`, as a select-list expression.
fn context_fallback_column(record: &str) -> String {
    format!(
        "(SELECT COALESCE(jsonb_object_agg(fallback.code, fallback.context_fallback), '{{}}'::jsonb) \
           FROM attributes fallback \
          WHERE fallback.workspace_id = {record}.workspace_id \
            AND fallback.blueprint_id = {record}.blueprint_id \
            AND fallback.blueprint_version = {record}.blueprint_version \
            AND fallback.deleted_at IS NULL)"
    )
}

/// The `attribute_values` column a sortable value type is stored in, and the
/// SQL type its cursor value is cast to.
fn native_sort_column(
    value_type: ValueType,
) -> Result<(&'static str, &'static str), RepositoryError> {
    match value_type {
        ValueType::String => Ok(("value_text", "text")),
        ValueType::Number => Ok(("value_number", "numeric")),
        ValueType::Integer => Ok(("value_integer", "bigint")),
        ValueType::Boolean => Ok(("value_boolean", "boolean")),
        ValueType::Date => Ok(("value_date", "date")),
        ValueType::Datetime => Ok(("value_datetime", "timestamptz")),
        ValueType::Time => Ok(("value_time", "time")),
        _ => Err(RepositoryError::SearchInvariant(format!(
            "{value_type} is not sortable"
        ))),
    }
}

fn decode_sorted_search_cursor(cursor: &str) -> Result<SortedSearchCursor, RepositoryError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))
}

fn encode_sorted_search_cursor(sort: &RecordSearchSort, row: &SortedRecordPreviewRow) -> String {
    let cursor = SortedSearchCursor {
        version: SORTED_SEARCH_CURSOR_VERSION,
        field: sort.field.clone(),
        descending: sort.descending,
        effective_source_version: sort.effective_source_version,
        publication_context_id: sort.publication_context_id,
        context_id: Some(sort.context.requested_id()),
        is_null: row.sort_is_null,
        value: row.sort_value.clone(),
        target_id: row.sort_target_id,
        id: row.id,
    };
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(&cursor).expect("cursor serializes"))
}

/// How long cached tree facet counts are served before a reload.
const TREE_FACET_COUNTS_FRESH: Duration = Duration::from_secs(30);
/// How long expired counts are kept after that, so requests arriving while
/// one request reloads them get the previous counts instead of waiting.
const TREE_FACET_COUNTS_STALE: Duration = Duration::from_secs(10 * 60);

/// The predicate of an optional [`ExportStatusFilter`] bound as JSON at
/// `parameter`, over the records aliased `e`.
fn export_status_clause(parameter: usize, filter: Option<&ExportStatusFilter>) -> String {
    // Equality or IS NULL, unlike IS NOT DISTINCT FROM, can use the mapping
    // indexes.
    let connection = if filter.is_some_and(|filter| filter.connection.is_some()) {
        format!("export_mapping.connection = ${parameter}->>'connection'")
    } else {
        "export_mapping.connection IS NULL".to_owned()
    };
    format!(
        "AND (${parameter}::jsonb IS NULL OR EXISTS (SELECT 1 FROM extension_export_mappings export_mapping \
         WHERE export_mapping.workspace_id = e.workspace_id AND export_mapping.record_id = e.id \
           AND export_mapping.extension_id = ${parameter}->>'extension_id' \
           AND {connection} AND {current} \
           AND export_mapping.status = ${parameter}->>'status'))",
        current = super::extension_export_state::current_destination("export_mapping")
    )
}

/// The export status and data quality predicates of a search scope.
/// `parameter` is the export status filter's bind position.
fn record_filter_clauses(
    parameter: usize,
    export_status: Option<&ExportStatusFilter>,
    data_quality: Option<DataQualityFilter>,
) -> String {
    format!(
        "{} {}",
        export_status_clause(parameter, export_status),
        data_quality_clause(data_quality)
    )
}

/// Restricts `e` to the records in `filter`. The clause binds nothing: its
/// codes come from closed enums. Open findings are read from the
/// needs-attention tag, which the tags index serves.
fn data_quality_clause(filter: Option<DataQualityFilter>) -> String {
    let findings = |state: &str| {
        format!(
            "EXISTS (SELECT 1 FROM rule_findings data_quality_finding \
              WHERE data_quality_finding.workspace_id = e.workspace_id \
                AND data_quality_finding.record_id = e.id \
                AND data_quality_finding.state {state})"
        )
    };
    let open = format!("e.system_tags @> ARRAY['{NEEDS_ATTENTION_SYSTEM_TAG}']");
    match filter {
        None => String::new(),
        Some(DataQualityFilter::Open) => format!("AND {open}"),
        Some(DataQualityFilter::Acknowledged) => format!(
            "AND {} AND NOT {open}",
            findings(&format!("= '{}'", RuleFindingState::Acknowledged.as_str()))
        ),
        Some(DataQualityFilter::Clean) => format!(
            "AND NOT {}",
            findings(&format!("<> '{}'", RuleFindingState::Resolved.as_str()))
        ),
    }
}

/// The JSON bound for [`export_status_clause`].
fn export_status_param(filter: Option<&ExportStatusFilter>) -> Option<Value> {
    filter.map(|filter| {
        serde_json::json!({
            "extension_id": filter.extension_id,
            "connection": filter.connection,
            "status": filter.status,
        })
    })
}

/// The `records e` source and filter of a query over every search match, for
/// matching IDs bound at `$parameter`. The ID list drives the join: with an
/// `e.id = ANY(...)` filter, a cached generic plan scans every record of the
/// blueprint and compares each one against the whole list.
fn matching_records(matching: bool, parameter: usize) -> (String, String) {
    if matching {
        (
            format!(
                "(SELECT DISTINCT unnest(${parameter}::uuid[]) AS id) matching JOIN records e ON e.id = matching.id"
            ),
            String::new(),
        )
    } else {
        (
            "records e".to_owned(),
            format!("AND ${parameter}::uuid[] IS NULL"),
        )
    }
}

/// Result version scopes tell one version from several, so two is enough.
const MAX_RESULT_VERSIONS: i64 = 2;

/// `FROM ... WHERE` over a page's matches for the version and total statements:
/// `$1` blueprint, `$2` optional version, `$3` workspace, `$4` matching IDs, `$5`
/// system tags, `$6` outdated, `$7` current version.
fn result_version_matches(
    matching: RecordMatching<'_>,
    export_status_sql: &str,
    filters_parameter: usize,
) -> String {
    let (records, matching_sql) = matching_records(matching.ids.is_some(), 4);
    let filters_sql = record_filters_clause(matching, filters_parameter);
    format!(
        "FROM {records}
          WHERE e.blueprint_id = $1
            AND ($2::bigint IS NULL OR e.blueprint_version = $2)
            AND e.workspace_id = $3
            AND e.deleted_at IS NULL
            {matching_sql}
            {filters_sql}
            AND ($5::text[] IS NULL OR e.system_tags @> $5)
            {export_status_sql}
            AND (NOT $6 OR e.blueprint_version <> $7)"
    )
}

/// `FROM ... WHERE` over a blueprint's matching records: `$1` blueprint, `$2`
/// optional version, `$3` matching IDs, `$4` workspace. `$5` is left for the
/// statement's limit, and [`record_filters_clause`] follows it.
fn matching_records_from(matching: RecordMatching<'_>) -> String {
    let (records, matching_sql) = matching_records(matching.ids.is_some(), 3);
    let filters_sql = record_filters_clause(matching, 6);
    format!(
        "FROM {records}
          WHERE e.blueprint_id = $1
            AND ($2::bigint IS NULL OR e.blueprint_version = $2)
            AND e.workspace_id = $4 AND e.deleted_at IS NULL
            {matching_sql}
            {filters_sql}"
    )
}

pub fn decode_search_cursor(cursor: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let decoded = URL_SAFE_NO_PAD.decode(cursor).ok()?;
    let value = String::from_utf8(decoded).ok()?;
    let (created_at, id) = value.rsplit_once('\0')?;
    Some((created_at.parse().ok()?, id.parse().ok()?))
}

fn encode_search_cursor(created_at: DateTime<Utc>, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}\0{}", created_at.to_rfc3339(), id))
}

pub(super) fn empty_preview() -> Value {
    Value::Object(Map::from_iter([(
        String::from(DEFAULT_CONTEXT_CODE),
        Value::Object(Map::new()),
    )]))
}

pub(super) fn empty_projections() -> Value {
    Value::Object(Map::from_iter([(String::from("preview"), empty_preview())]))
}

fn sorted_record_preview(
    row: SortedRecordPreviewRow,
    label_paths: &super::label_paths::LabelPathValues,
) -> RecordPreview {
    record_preview(
        RecordPreviewRow {
            id: row.id,
            blueprint_version: row.blueprint_version,
            is_sample: row.is_sample,
            system_tags: row.system_tags,
            created_at: row.created_at,
            preview: row.preview,
            blueprint_views: row.blueprint_views,
            blueprint_context_fallback: row.blueprint_context_fallback,
        },
        label_paths,
    )
}

/// A page row as its preview, labelled with its label path values.
fn record_preview(
    row: RecordPreviewRow,
    label_paths: &super::label_paths::LabelPathValues,
) -> RecordPreview {
    RecordPreview {
        id: row.id,
        blueprint_version: row.blueprint_version,
        schema_outdated: false,
        is_sample: row.is_sample,
        system_tags: row.system_tags,
        created_at: row.created_at,
        display: super::record_projection::display_labels(
            &super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
            &row.blueprint_views,
            &row.blueprint_context_fallback,
        ),
        preview: row.preview,
        table_values: HashMap::new(),
        table_links: HashMap::new(),
        suffix_values: serde_json::Map::new(),
        related: HashMap::new(),
    }
}

struct IncomingRelationshipPreview {
    id: Uuid,
    blueprint_code: String,
    blueprint_version: i64,
    is_sample: bool,
    created_at: DateTime<Utc>,
    display: Value,
}

fn incoming_relationship_item(
    row: IncomingRelationshipRow,
    label_paths: &super::label_paths::LabelPathValues,
) -> IncomingRelationshipPreview {
    IncomingRelationshipPreview {
        id: row.id,
        blueprint_code: row.blueprint_code,
        blueprint_version: row.blueprint_version,
        is_sample: row.is_sample,
        created_at: row.created_at,
        display: super::record_projection::display_labels(
            &super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
            &row.blueprint_views,
            &row.blueprint_context_fallback,
        ),
    }
}

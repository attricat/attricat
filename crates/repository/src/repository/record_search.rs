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

use filter_sql::*;
use global_search::*;
use previews::*;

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
        // no-workspace-filter: a fragment: `{allowed}` is the caller's workspace-scoped record set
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

/// Applied to the statements resolving one global search term; a term that
/// takes longer fails as `RelationshipSearchTimedOut`.
const GLOBAL_SEARCH_TERM_STATEMENT_TIMEOUT: &str = "SET LOCAL statement_timeout = '250ms'";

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
/// The parameters each tree facet binds: context, selected nodes, target
/// blueprint, hierarchy field, hop blueprints and hop fields.
const TREE_FACET_PARAMETERS: usize = 6;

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

// Declared after `bind_record_filters!` so the child modules can use it.
mod filter_sql;
mod global_search;
mod previews;
mod text_query;
mod tree_facets;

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

/// How long cached tree facet counts are served before a reload.
const TREE_FACET_COUNTS_FRESH: Duration = Duration::from_secs(30);
/// How long expired counts are kept after that, so requests arriving while
/// one request reloads them get the previous counts instead of waiting.
const TREE_FACET_COUNTS_STALE: Duration = Duration::from_secs(10 * 60);

/// Result version scopes tell one version from several, so two is enough.
const MAX_RESULT_VERSIONS: i64 = 2;

pub fn decode_search_cursor(cursor: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let decoded = URL_SAFE_NO_PAD.decode(cursor).ok()?;
    let value = String::from_utf8(decoded).ok()?;
    let (created_at, id) = value.rsplit_once('\0')?;
    Some((created_at.parse().ok()?, id.parse().ok()?))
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

struct IncomingRelationshipPreview {
    id: Uuid,
    blueprint_code: String,
    blueprint_version: i64,
    is_sample: bool,
    created_at: DateTime<Utc>,
    display: Value,
}

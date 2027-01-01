//! One page of record search results for a resolved [`SearchScope`], shared
//! by the records API and the agent's search tool: version scoping, the
//! capped totals, sort and cursor resolution, the page itself and table
//! value hydration.
use std::{
    collections::{BTreeSet, HashMap},
    time::Instant,
};

use tracing::Instrument;

use super::{
    AttricatRepository, RecordMatching, RecordSearchScope, RepositoryError, SearchScope,
    SearchScopeError, decode_search_cursor,
    search_scope::{has_extension_table_renderer, invalid},
    table_linked_paths, table_relationship_targets, table_suffix_paths, table_value_paths,
};
use crate::model::{
    ExportStatusFilter, RecordSearchResponse, SearchResultVersionScope, SearchSort,
};
use attricat_domain::states::DataQualityFilter;
pub use attricat_validation::saved_search::MAX_SYSTEM_TAG_FILTERS;
use attricat_validation::saved_search::{FIELD_PATH_SEPARATOR, is_system_sort_field};

/// Totals and hidden-outdated counts stop at this many records.
pub const SEARCH_TOTAL_COUNT_CAP: i64 = 500;

/// Matches a search page loads. A search matching no more than this scans once and
/// every statement of the page reads those IDs, about 320 KB at most. One matching
/// more runs inside each statement, per record, and stops once it has enough.
pub const MAX_LOADED_FILTER_MATCHES: i64 = 20_000;

/// Records a search page checks one by one to tell how broad it is.
pub(super) const SEARCH_MATCH_SAMPLE: i64 = 100;
/// Sampled matches from which a search counts as broad, 5% of the sample. A page and
/// its capped total then stop within about 10,000 records.
pub(super) const BROAD_SEARCH_SAMPLE_MATCHES: i64 = 5;

pub struct SearchPageRequest<'a> {
    /// The blueprint code the scope was resolved for.
    pub code: &'a str,
    pub system_tags: &'a [String],
    pub outdated: bool,
    pub export_status: Option<&'a ExportStatusFilter>,
    pub data_quality: Option<DataQualityFilter>,
    pub sort: Option<&'a SearchSort>,
    pub cursor: Option<&'a str>,
    pub limit: i64,
    /// Filter matches to load; see [`MAX_LOADED_FILTER_MATCHES`].
    pub loaded_filter_matches: i64,
    /// Count the matching records, up to [`SEARCH_TOTAL_COUNT_CAP`]. Cursor
    /// pages never count; clients keep the first page's total.
    pub include_total: bool,
    /// Hydrate the related records table columns traverse into each row's
    /// preview. Tables with an extension renderer always get them.
    pub include_previews: bool,
}

/// A phase of a search page that has just ended, for request timings.
pub enum SearchPhase {
    /// Candidate records, version scope and sort are resolved.
    Candidates,
    /// The page queries ran from the given instant.
    Page(Instant),
    /// Table values were hydrated from the given instant.
    Related(Instant),
}

impl AttricatRepository {
    /// One page of `scope`'s records. The response always includes the
    /// blueprint revision the rows were shaped by.
    pub async fn search_page(
        &self,
        scope: &SearchScope,
        request: SearchPageRequest<'_>,
        on_phase: &(dyn Fn(SearchPhase) + Sync),
    ) -> Result<RecordSearchResponse, SearchScopeError> {
        // Each tag is its own condition on every candidate record.
        if request.system_tags.len() > MAX_SYSTEM_TAG_FILTERS {
            return Err(invalid(format!(
                "system_tags must contain at most {MAX_SYSTEM_TAG_FILTERS} items"
            )));
        }
        let SearchScope {
            current,
            selected,
            search_blueprint,
            context,
            ..
        } = scope;
        let selected = *selected;
        let limit = request.loaded_filter_matches;
        // A selected facet costs the same however few records are checked.
        let sampled = scope
            .filters
            .as_ref()
            .is_some_and(|filters| filters.tree_facets.is_empty());
        let broad = limit > 0
            && sampled
            && self
                .sampled_match_count(
                    current.blueprint.id,
                    selected,
                    scope.matching(),
                    SEARCH_MATCH_SAMPLE,
                )
                .instrument(tracing::info_span!(
                    "sql.operation",
                    label = "attribute-filter"
                ))
                .await?
                >= BROAD_SEARCH_SAMPLE_MATCHES;
        let loaded = if scope.filters.is_some() && limit > 0 && !broad {
            let records = self
                .first_matching_records(current.blueprint.id, selected, scope.matching(), limit + 1)
                .instrument(tracing::info_span!(
                    "sql.operation",
                    label = "attribute-filter"
                ))
                .await?;
            (records.len() as i64 <= limit).then_some(records)
        } else {
            None
        };
        let loaded_ids: Option<Vec<_>> = loaded
            .as_ref()
            .map(|records| records.iter().map(|(id, _)| *id).collect());
        let matching = match &loaded_ids {
            Some(ids) => RecordMatching {
                ids: Some(ids),
                filters: None,
                broad: false,
            },
            None => RecordMatching {
                broad: limit > 0 && scope.filters.is_some(),
                ..scope.matching()
            },
        };
        let records = RecordSearchScope {
            blueprint_id: current.blueprint.id,
            blueprint_version: selected,
            matching,
            system_tags: request.system_tags,
            outdated: request.outdated,
            export_status: request.export_status,
            data_quality: request.data_quality,
            current_blueprint_version: current.blueprint.version,
        };
        let include_total = request.include_total && request.cursor.is_none();
        // Loaded matches already answer the version scope and the total, unless
        // something narrows them further.
        let unnarrowed = request.system_tags.is_empty()
            && !request.outdated
            && request.export_status.is_none()
            && request.data_quality.is_none();
        let (matching_versions, total_count) = match loaded.as_ref().filter(|_| unnarrowed) {
            Some(loaded) => {
                let versions: BTreeSet<i64> = loaded.iter().map(|(_, version)| *version).collect();
                (
                    versions.into_iter().rev().take(2).collect(),
                    include_total.then_some(loaded.len() as i64),
                )
            }
            None => {
                self.search_result_versions_and_count(
                    records,
                    include_total.then_some(SEARCH_TOTAL_COUNT_CAP + 1),
                )
                .instrument(tracing::info_span!(
                    "sql.operation",
                    label = "result-version-scope"
                ))
                .await?
            }
        };
        let effective_source_version = match matching_versions.as_slice() {
            [version] => Some(*version),
            _ => selected,
        };
        // A system tag may contain the separator too, as `attricat.sample` does.
        let sort_uses_relationship = request.sort.is_some_and(|sort| {
            !is_system_sort_field(&sort.field) && sort.field.contains(FIELD_PATH_SEPARATOR)
        });
        if selected.is_none() && sort_uses_relationship && matching_versions.len() > 1 {
            return Err(SearchScopeError::RelationshipSortRequiresSingleVersion);
        }
        let result_blueprint = match effective_source_version {
            Some(version)
                if version != current.blueprint.version
                    && version != search_blueprint.blueprint.version =>
            {
                self.get_published_blueprint_by_code_and_version(request.code, version)
                    .await?
                    .ok_or(RepositoryError::NotFound("blueprint"))?
            }
            _ => search_blueprint.clone(),
        };
        let sort = self
            .resolve_search_sort(
                &result_blueprint,
                request.sort,
                sort_uses_relationship
                    .then_some(effective_source_version)
                    .flatten(),
                context,
            )
            .instrument(tracing::info_span!(
                "sql.operation",
                label = "table-sort-resolve"
            ))
            .await?;
        let cursor = match (sort.is_some(), request.cursor) {
            (true, _) | (false, None) => None,
            (false, Some(cursor)) => Some(
                decode_search_cursor(cursor).ok_or_else(|| invalid("page.cursor is invalid"))?,
            ),
        };
        on_phase(SearchPhase::Candidates);
        let page_started = Instant::now();
        let page = async {
            match sort.as_ref() {
                Some(sort) => {
                    // A sort reads every match, so nothing can stop early, except one
                    // through a relationship, which walks its indexed leaves in order.
                    let page_scope = RecordSearchScope {
                        matching: RecordMatching {
                            broad: matching.broad && sort_uses_relationship,
                            ..matching
                        },
                        blueprint_version: if sort_uses_relationship {
                            effective_source_version
                        } else {
                            selected
                        },
                        ..records
                    };
                    self.search_record_previews_sorted(
                        page_scope,
                        request.limit,
                        request.cursor,
                        sort,
                    )
                    .instrument(tracing::info_span!("sql.operation", label = "records-page"))
                    .await
                }
                None => {
                    self.search_record_previews(records, request.limit, cursor)
                        .instrument(tracing::info_span!("sql.operation", label = "records-page"))
                        .await
                }
            }
        };
        let hidden_outdated = async {
            if selected != Some(current.blueprint.version) || request.cursor.is_some() {
                return Ok(None);
            }
            self.count_record_previews(
                RecordSearchScope {
                    blueprint_version: None,
                    matching: RecordMatching::ALL,
                    system_tags: &[],
                    outdated: true,
                    export_status: None,
                    data_quality: None,
                    ..records
                },
                SEARCH_TOTAL_COUNT_CAP + 1,
            )
            .await
            .map(Some)
        };
        let ((mut items, next_cursor), hidden_outdated_count) =
            tokio::try_join!(page, hidden_outdated)?;
        on_phase(SearchPhase::Page(page_started));
        for item in &mut items {
            item.schema_outdated = item.blueprint_version != current.blueprint.version;
        }
        let related_started = Instant::now();
        let previews = request.include_previews || has_extension_table_renderer(&result_blueprint);
        let relationships = if previews {
            table_relationship_targets(&result_blueprint)
        } else {
            HashMap::new()
        };
        self.hydrate_table_values(
            &mut items,
            &table_value_paths(&result_blueprint),
            &table_linked_paths(&result_blueprint),
            &table_suffix_paths(&result_blueprint),
            &relationships,
            context,
        )
        .instrument(tracing::info_span!(
            "sql.operation",
            label = "table-values-hydrate"
        ))
        .await?;
        on_phase(SearchPhase::Related(related_started));
        if !previews {
            for item in &mut items {
                item.preview = serde_json::Value::Null;
            }
        }
        let capped = |count: Option<i64>| {
            (
                count.map(|count| count.min(SEARCH_TOTAL_COUNT_CAP)),
                count.is_some_and(|count| count > SEARCH_TOTAL_COUNT_CAP),
            )
        };
        let (total_count, total_count_capped) = capped(total_count);
        let (hidden_outdated_count, hidden_outdated_count_capped) = capped(hidden_outdated_count);
        Ok(RecordSearchResponse {
            blueprint: Some(result_blueprint),
            items,
            next_cursor,
            total_count,
            total_count_capped,
            result_version_scope: match matching_versions.as_slice() {
                [] => SearchResultVersionScope::Empty,
                [version] => SearchResultVersionScope::Single { version: *version },
                _ => SearchResultVersionScope::Multiple,
            },
            hidden_outdated_count,
            hidden_outdated_count_capped,
        })
    }
}

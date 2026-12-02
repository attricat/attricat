//! Listing, counting and sorting record previews, and hydrating their table values.

use super::*;

pub(super) fn relationship_sort_forward_joins(depth: usize) -> Result<String, RepositoryError> {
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

/// The revision's `{code: context_fallback}` map for the record aliased
/// `record`, as a select-list expression.
pub(super) fn context_fallback_column(record: &str) -> String {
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
pub(super) fn native_sort_column(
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

pub(super) fn decode_sorted_search_cursor(
    cursor: &str,
) -> Result<SortedSearchCursor, RepositoryError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))
}

pub(super) fn encode_sorted_search_cursor(
    sort: &RecordSearchSort,
    row: &SortedRecordPreviewRow,
) -> String {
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

pub(super) fn encode_search_cursor(created_at: DateTime<Utc>, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}\0{}", created_at.to_rfc3339(), id))
}

pub(super) fn sorted_record_preview(
    row: SortedRecordPreviewRow,
    label_paths: &super::super::label_paths::LabelPathValues,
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
pub(super) fn record_preview(
    row: RecordPreviewRow,
    label_paths: &super::super::label_paths::LabelPathValues,
) -> RecordPreview {
    RecordPreview {
        id: row.id,
        blueprint_version: row.blueprint_version,
        schema_outdated: false,
        is_sample: row.is_sample,
        system_tags: row.system_tags,
        created_at: row.created_at,
        display: super::super::record_projection::display_labels(
            &super::super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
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

pub(super) fn incoming_relationship_item(
    row: IncomingRelationshipRow,
    label_paths: &super::super::label_paths::LabelPathValues,
) -> IncomingRelationshipPreview {
    IncomingRelationshipPreview {
        id: row.id,
        blueprint_code: row.blueprint_code,
        blueprint_version: row.blueprint_version,
        is_sample: row.is_sample,
        created_at: row.created_at,
        display: super::super::record_projection::display_labels(
            &super::super::label_paths::labelled_preview(&row.preview, label_paths.get(&row.id)),
            &row.blueprint_views,
            &row.blueprint_context_fallback,
        ),
    }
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
                    super::super::record_values::ContextTree::load(
                        &mut connection,
                        self.workspace_id.0,
                    )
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
                display: super::super::record_projection::display_labels(
                    &super::super::label_paths::labelled_preview(
                        &row.preview,
                        label_paths.get(&row.id),
                    ),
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

    pub(super) async fn search_result_versions(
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
    pub(super) async fn search_record_previews_sorted_system(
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
    pub(super) async fn search_record_previews_sorted_relationship(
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
    pub(super) async fn table_relationship_values(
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
    pub(super) async fn table_path_values(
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
    pub(super) async fn related_table_previews(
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
                    display: super::super::record_projection::display_labels(
                        &super::super::label_paths::labelled_preview(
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
}

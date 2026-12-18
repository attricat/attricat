//! Previews ordered by a system field, an attribute or a relationship path.

use super::*;
use attricat_validation::saved_search::{SORT_PUBLICATION_STATUS, SYSTEM_SORT_FIELDS};

pub(in super::super) fn relationship_sort_forward_joins(
    depth: usize,
) -> Result<String, RepositoryError> {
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

/// The `attribute_values` column a sortable value type is stored in, and the
/// SQL type its cursor value is cast to.
pub(in super::super) fn native_sort_column(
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

pub(in super::super) fn decode_sorted_search_cursor(
    cursor: &str,
) -> Result<SortedSearchCursor, RepositoryError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| RepositoryError::InvalidSearchCursor("page.cursor is invalid".to_owned()))
}

pub(in super::super) fn encode_sorted_search_cursor(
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

pub(in super::super) fn sorted_record_preview(
    row: SortedRecordPreviewRow,
    label_paths: &super::super::super::label_paths::LabelPathValues,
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

impl AttricatRepository {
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
        if sort.system_tag.is_some() || SYSTEM_SORT_FIELDS.contains(&sort.field.as_str()) {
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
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
    pub(in super::super) async fn search_record_previews_sorted_system(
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
        } else if sort.field == SORT_PUBLICATION_STATUS {
            (
                "CASE WHEN p.published_at IS NULL THEN 0 ELSE 1 END",
                "LEFT JOIN record_channel_publications p ON p.workspace_id = e.workspace_id AND p.record_id = e.id AND p.context_id = $12".to_owned(),
            )
        } else {
            ("e.blueprint_version", String::new())
        };
        let export_status_sql = record_filter_clauses(11, export_status, data_quality);
        let binds_sort_parameter =
            sort.system_tag.is_some() || sort.field == SORT_PUBLICATION_STATUS;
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
            // Unprepared: a reused generic plan assumes an average-sized
            // workspace and can be far off for a large one.
            .persistent(false)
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
        } else if sort.field == SORT_PUBLICATION_STATUS {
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
    pub(in super::super) async fn search_record_previews_sorted_relationship(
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
                    // Unprepared: a reused generic plan assumes an average-sized
                    // workspace and can be far off for a large one.
                    .persistent(false)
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
                    // Unprepared: a reused generic plan assumes an average-sized
                    // workspace and can be far off for a large one.
                    .persistent(false)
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
}

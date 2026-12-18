//! Listing, counting and sorting record previews, and hydrating their table values.

use super::*;

mod counts;
mod incoming;
mod sorted;
mod table_values;

pub(super) use sorted::native_sort_column;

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

pub(super) fn encode_search_cursor(created_at: DateTime<Utc>, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}\0{}", created_at.to_rfc3339(), id))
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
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
}

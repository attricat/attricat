//! Records that reference a record.

use super::*;

pub(in super::super) fn incoming_relationship_item(
    row: IncomingRelationshipRow,
    label_paths: &super::super::super::label_paths::LabelPathValues,
) -> IncomingRelationshipPreview {
    IncomingRelationshipPreview {
        id: row.id,
        blueprint_code: row.blueprint_code,
        blueprint_version: row.blueprint_version,
        is_sample: row.is_sample,
        created_at: row.created_at,
        display: super::super::super::record_projection::display_labels(
            &super::super::super::label_paths::labelled_preview(
                &row.preview,
                label_paths.get(&row.id),
            ),
            &row.blueprint_views,
            &row.blueprint_context_fallback,
        ),
    }
}

impl AttricatRepository {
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
}

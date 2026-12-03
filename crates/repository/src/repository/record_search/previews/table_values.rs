//! Relationship and path values of table columns.

use super::*;

impl AttricatRepository {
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
    pub(in super::super) async fn table_relationship_values(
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
    pub(in super::super) async fn table_path_values(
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
    pub(in super::super) async fn related_table_previews(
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
                    display: super::super::super::record_projection::display_labels(
                        &super::super::super::label_paths::labelled_preview(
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

//! Relationship tree facets: selection, children, edges and cached counts.

use super::*;

impl AttricatRepository {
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
            "SELECT count(*) FROM records WHERE blueprint_id = ANY($1) AND id = ANY($2) AND workspace_id = $3 AND deleted_at IS NULL",
        )
        .bind(target_blueprint_ids)
        .bind(&selected)
        .bind(self.workspace_id())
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
                "SELECT id FROM records WHERE blueprint_id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL ORDER BY id",
            )
            .bind(target_blueprint_ids)
            .bind(self.workspace_id())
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
                  AND record.workspace_id = $3
                  AND record.deleted_at IS NULL"#,
        )
        .bind(target_blueprint_ids)
        .bind(labeled.into_iter().collect::<Vec<_>>())
        .bind(self.workspace_id())
        .fetch_all(&self.pool)
        .await?;
        let label_paths = self
            .label_path_values(nodes.iter().map(|row| (row.id, &row.views)))
            .await?;
        let labels: HashMap<_, _> = nodes
            .into_iter()
            .map(|row| {
                let display = display_label(
                    &super::super::label_paths::labelled_preview(
                        &row.preview,
                        label_paths.get(&row.id),
                    ),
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
    pub(super) async fn hierarchy_edges<'cell>(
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
    pub(super) async fn listed_tree_node_counts(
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
    pub(super) async fn listed_relationship_edges(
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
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
    pub(super) async fn tree_node_source_counts(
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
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
    pub(super) async fn cached_tree_facet_counts(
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
                        "SELECT id FROM records WHERE blueprint_id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL",
                    )
                    .bind(target_blueprint_ids)
                    .bind(self.workspace_id())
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
    pub(super) async fn resolved_relationship_edges(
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
                .bind(blueprint_id)
                .bind(field)
                .bind(context_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }
}

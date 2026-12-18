//! Text queries, similar values, label-path and owned-record search terms.

use super::*;

impl AttricatRepository {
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
    pub(super) async fn similar_search_values(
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
    pub(super) async fn label_path_terms(
        &self,
        selected: &BlueprintWithAttributes,
        term: &SearchTerm,
        reads: &mut HashMap<String, bool>,
    ) -> Result<Vec<ResolvedTextTerm>, RepositoryError> {
        let mut terms = Vec::new();
        for path in super::super::label_paths::label_paths(&selected.blueprint.views) {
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
    pub(super) async fn owned_record_selectors(
        &self,
        selected: &BlueprintWithAttributes,
    ) -> Result<Vec<String>, RepositoryError> {
        let code = &selected.blueprint.code;
        Ok(self
            .owned_links(code)
            .await?
            .iter()
            .flat_map(|link| {
                super::super::reverse_hops::contained_relationships(&link.source, code).map(
                    |attribute| {
                        format!("{}{FIELD_PATH_SEPARATOR}{}", link.attribute, attribute.code)
                    },
                )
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
    pub(super) async fn owned_record_terms(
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
    pub(in super::super) async fn actor_reads_blueprints(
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
                super::super::authorization::AuthorizationTargetKind::Blueprint,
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
    pub(super) async fn readable_label_path_matches(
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
                // Unprepared: a reused generic plan assumes an average-sized
                // workspace and can be far off for a large one.
                .persistent(false)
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
}

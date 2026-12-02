//! Global search: term parsing, typed term plans, budgets and resolution.

use super::*;

pub(super) fn global_search_error(error: sqlx::Error) -> RepositoryError {
    if error
        .as_database_error()
        .is_some_and(|database| database.code().as_deref() == Some(QUERY_CANCELED_SQLSTATE))
    {
        RepositoryError::RelationshipSearchTimedOut
    } else {
        RepositoryError::Database(error)
    }
}

/// A term on a number or integer leaf: `4` (or `=4`), `>4`, `>=4`, `<4`,
/// `<=4` or `40..60`, with a decimal point or comma. An integer leaf takes
/// whole numbers only.
pub(super) fn parse_number_term(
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
pub(super) fn parse_search_number(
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
pub(super) fn parse_boolean_term(term: &SearchTerm) -> Result<TypedMatch, RepositoryError> {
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

pub(super) fn parse_search_ids(term: &SearchTerm) -> Result<Vec<Uuid>, RepositoryError> {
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

pub(super) fn parse_search_terms(query: &str) -> Result<Vec<SearchTerm>, RepositoryError> {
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
pub(super) fn search_pattern(term: &SearchTerm) -> String {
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

/// The term to match values similar to: a whole alphabetic word or phrase of
/// at least [`MIN_FUZZY_TERM_CHARS`] characters. Prefix terms stay exact.
pub(super) fn fuzzy_search_term(term: &SearchTerm) -> Option<&str> {
    (!term.prefix
        && text_only_search(&term.value)
        && term.value.chars().count() >= MIN_FUZZY_TERM_CHARS)
        .then_some(term.value.as_str())
}

/// A compiled term other than a global one, for statements to test, with the
/// similar values it matches when they are listed.
pub(super) fn resolved_text_term(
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
pub(super) fn typed_term_values(typed: TypedMatch) -> TypedTermValues {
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

pub(super) fn text_only_search(value: &str) -> bool {
    !value.eq_ignore_ascii_case(TRUE_TERM)
        && !value.eq_ignore_ascii_case(FALSE_TERM)
        && value.chars().any(|character| character.is_alphabetic())
}

impl AttricatRepository {
    pub(super) async fn compile_search_term(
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
    pub(super) async fn search_path_start<'p>(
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
    pub(super) async fn search_relationship_path(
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

    pub(super) async fn ensure_unambiguous_name(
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
    pub(super) async fn resolve_global_search_term(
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

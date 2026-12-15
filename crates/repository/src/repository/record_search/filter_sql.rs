//! SQL fragments for record filters, text terms, relationship hops and tree facets.

use super::*;
use attricat_validation::saved_search::{
    FILTER_OPERATOR_CONTAINS, FILTER_OPERATOR_EQ, FILTER_OPERATOR_GT, FILTER_OPERATOR_GTE,
    FILTER_OPERATOR_LT, FILTER_OPERATOR_LTE, FILTER_OPERATOR_STARTS_WITH,
};

/// An `EXISTS` subquery over tables with their conditions. A semi-join needs every
/// condition in `WHERE`, because PostgreSQL only considers one when outer references
/// appear nowhere else. Per record, explicit joins keep the walk in path order; left
/// to choose among this many tables, PostgreSQL finds a far slower one.
pub(super) fn exists_sql(tables: &[(String, String)], condition: &str, plan: FilterPlan) -> String {
    let (first, first_condition) = &tables[0];
    match plan {
        FilterPlan::FromValue => {
            let from = tables
                .iter()
                .map(|(table, _)| table.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let conditions = tables
                .iter()
                .map(|(_, condition)| condition.as_str())
                .collect::<Vec<_>>()
                .join(" AND ");
            format!("EXISTS (SELECT 1 FROM {from} WHERE {conditions} AND {condition})")
        }
        FilterPlan::PerRecord => {
            let joins = tables[1..]
                .iter()
                .map(|(table, on)| format!("JOIN {table} ON {on}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                "EXISTS (SELECT 1 FROM {first} {joins} WHERE {first_condition} AND {condition} OFFSET 0)"
            )
        }
    }
}

/// The tables walking `hops` relationships from `e`, with the alias of the
/// record they reach. Codes come from the array parameter `path`. Each hop reads
/// its source record's pinned blueprint revision and resolves its edges for the
/// context path `context`.
pub(super) fn relationship_hop_tables(
    hops: usize,
    path: usize,
    workspace: usize,
    context: usize,
) -> (Vec<(String, String)>, String) {
    let mut tables = Vec::with_capacity(hops * 4 + 2);
    let mut source = "e".to_owned();
    for hop in 1..=hops {
        let (relationship, edge, target, blueprint) = (
            format!("relationship_{hop}"),
            format!("edge_{hop}"),
            format!("target_{hop}"),
            format!("target_blueprint_{hop}"),
        );
        tables.push((
            format!("attributes {relationship}"),
            format!(
                "{relationship}.blueprint_id = {source}.blueprint_id \
                 AND {relationship}.blueprint_version = {source}.blueprint_version \
                 AND {relationship}.workspace_id = ${workspace} \
                 AND {relationship}.code = ${path}[{hop}] \
                 AND {relationship}.value_type = 'relationship'"
            ),
        ));
        tables.push((
            format!("attribute_values {edge}"),
            format!(
                "{edge}.record_id = {source}.id AND {edge}.workspace_id = ${workspace} \
                 AND {edge}.attribute_id = {relationship}.id AND {edge}.active \
                 AND {edge}.relationship_target_record_id IS NOT NULL AND {}",
                resolved_context(&edge, &relationship, &format!("${context}"))
            ),
        ));
        tables.push((
            format!("records {target}"),
            format!(
                "{target}.id = {edge}.relationship_target_record_id \
                 AND {target}.workspace_id = ${workspace} AND {target}.deleted_at IS NULL"
            ),
        ));
        tables.push((
            format!("blueprints {blueprint}"),
            format!(
                "{blueprint}.id = {target}.blueprint_id \
                 AND {blueprint}.version = {target}.blueprint_version \
                 AND ({blueprint}.code = {relationship}.target_blueprint_code \
                      OR {blueprint}.code = ANY({relationship}.target_blueprint_codes) \
                      OR ({relationship}.target_blueprint_code IS NULL \
                          AND cardinality({relationship}.target_blueprint_codes) = 0))"
            ),
        ));
        source = target;
    }
    (tables, source)
}

/// One filter's test of the leaf value `av`, against the text parameter `value`.
/// Columns and operators come from closed lists, never from the request.
pub(super) fn value_comparison(filter: &RecordSearchFilter, value: usize) -> String {
    const NEVER: &str = "FALSE";
    if filter.operator == attricat_validation::saved_search::FILTER_OPERATOR_IS_SET {
        return format!(
            "(a.value_type <> '{file}' OR EXISTS (SELECT 1 FROM attribute_file_references file_reference \
              WHERE file_reference.attribute_value_id = av.id \
                AND file_reference.workspace_id = av.workspace_id))",
            file = ValueType::File.as_str()
        );
    }
    let Ok((column, column_type)) = native_sort_column(filter.value_type) else {
        return NEVER.to_owned();
    };
    let text = filter.value_type == ValueType::String;
    let ordered = !text && filter.value_type != ValueType::Boolean;
    match filter.operator.as_str() {
        FILTER_OPERATOR_EQ if text => format!("av.{column} = ${value}"),
        FILTER_OPERATOR_EQ => format!("av.{column} = ${value}::{column_type}"),
        SEARCH_FILTER_EQ_ANY if text => format!("${value}::jsonb ? av.{column}"),
        FILTER_OPERATOR_CONTAINS if text => {
            format!("strpos(lower(av.{column}), lower(${value})) > 0")
        }
        FILTER_OPERATOR_STARTS_WITH if text => {
            format!("left(lower(av.{column}), char_length(${value})) = lower(${value})")
        }
        FILTER_OPERATOR_GT if ordered => format!("av.{column} > ${value}::{column_type}"),
        FILTER_OPERATOR_GTE if ordered => format!("av.{column} >= ${value}::{column_type}"),
        FILTER_OPERATOR_LT if ordered => format!("av.{column} < ${value}::{column_type}"),
        FILTER_OPERATOR_LTE if ordered => format!("av.{column} <= ${value}::{column_type}"),
        _ => NEVER.to_owned(),
    }
}

/// One attribute filter over `e`. Absence is the complement of presence, so it
/// also holds for records with no reached leaf, older revisions without the
/// field, or no attached reusable attribute. An active scalar row counts as
/// present even for empty text, zero or false; a file value is present only
/// while it references at least one file.
pub(super) fn attribute_filter_sql(
    filter: &RecordSearchFilter,
    workspace: usize,
    context: usize,
    parameter: usize,
    narrowed: bool,
) -> String {
    let (path, leaf_code, value) = (parameter, parameter + 1, parameter + 2);
    let presence = filter.operator == attricat_validation::saved_search::FILTER_OPERATOR_IS_SET;
    let value_type = filter.value_type.as_str();
    let type_matches = if presence {
        format!("(a.value_type = '{value_type}' OR a.value_type IN ({PRESENCE_VALUE_TYPES}))")
    } else {
        format!("a.value_type = '{value_type}'")
    };
    let current_value = |leaf: &str| {
        (
            "attribute_values av".to_owned(),
            format!(
                "av.record_id = {leaf}.id AND av.attribute_id = a.id \
                 AND av.workspace_id = ${workspace} AND av.active \
                 AND av.relationship_target_record_id IS NULL AND {}",
                resolved_context("av", "a", &format!("${context}"))
            ),
        )
    };
    let tables = if filter.reusable {
        vec![
            (
                "attributes a".to_owned(),
                format!(
                    "a.record_id = e.id AND a.code = ${leaf_code} AND {type_matches} \
                     AND a.workspace_id = ${workspace} AND a.deleted_at IS NULL"
                ),
            ),
            (
                "reusable_attribute_revisions revision".to_owned(),
                "revision.id = a.reusable_attribute_revision_id AND revision.searchable".to_owned(),
            ),
            current_value("e"),
        ]
    } else {
        let (mut tables, leaf) =
            relationship_hop_tables(filter.relationship_path.len(), path, workspace, context);
        tables.push((
            "attributes a".to_owned(),
            format!(
                "a.blueprint_id = {leaf}.blueprint_id \
                 AND a.blueprint_version = {leaf}.blueprint_version \
                 AND a.workspace_id = ${workspace} AND a.code = ${leaf_code} \
                 AND a.deleted_at IS NULL AND {type_matches}"
            ),
        ));
        tables.push(current_value(&leaf));
        tables
    };
    let absence = presence && filter.value == "false";
    // An anti-join reads every value, where checking per record stops at the first.
    let plan = if !absence && !narrowed {
        FilterPlan::FromValue
    } else {
        FilterPlan::PerRecord
    };
    let exists = exists_sql(&tables, &value_comparison(filter, value), plan);
    if absence {
        format!("NOT {exists}")
    } else {
        exists
    }
}

/// One text term over `e`, from parameter `parameter` (see
/// [`TEXT_TERM_PARAMETERS`]). A path walks every active edge, in any context,
/// and each level on the selected blueprint counts as a result.
pub(super) fn text_term_sql(
    term: &ResolvedTextTerm,
    workspace: usize,
    parameter: usize,
    plan: FilterPlan,
) -> String {
    let parameters = TextTermParameters::new(parameter);
    let branches = term
        .selected_levels
        .iter()
        .map(|&start| {
            let mut tables = Vec::new();
            let mut leaf = "e".to_owned();
            for level in start..term.fields.len() {
                let (edge, relationship, target) = (
                    format!("term_edge_{level}"),
                    format!("term_relationship_{level}"),
                    format!("term_target_{level}"),
                );
                tables.push((
                    format!("attribute_values {edge}"),
                    format!(
                        "{edge}.record_id = {leaf}.id AND {edge}.workspace_id = ${workspace} \
                         AND {edge}.active AND {edge}.relationship_target_record_id IS NOT NULL"
                    ),
                ));
                tables.push((
                    format!("attributes {relationship}"),
                    format!(
                        "{relationship}.id = {edge}.attribute_id \
                         AND {relationship}.workspace_id = ${workspace} \
                         AND {relationship}.deleted_at IS NULL \
                         AND {relationship}.value_type = 'relationship' \
                         AND {relationship}.code = ${}[{}]",
                        parameters.fields,
                        level + 1
                    ),
                ));
                tables.push((
                    format!("records {target}"),
                    format!(
                        "{target}.id = {edge}.relationship_target_record_id \
                         AND {target}.workspace_id = ${workspace} \
                         AND {target}.deleted_at IS NULL \
                         AND {target}.blueprint_id = ANY(${}::uuid[])",
                        parameters.level(level + 1)
                    ),
                ));
                leaf = target;
            }
            if term.ids.is_some() {
                let matches = format!("{leaf}.id = ANY(${}::uuid[])", parameters.ids);
                return if tables.is_empty() {
                    matches
                } else {
                    exists_sql(&tables, &matches, plan)
                };
            }
            if plan == FilterPlan::FromValue && start < term.fields.len() {
                return text_term_from_matches(term, start, workspace, parameter);
            }
            tables.push((
                "attribute_values term_value".to_owned(),
                format!(
                    "term_value.record_id = {leaf}.id AND term_value.workspace_id = ${workspace} \
                     AND term_value.active AND term_value.relationship_target_record_id IS NULL"
                ),
            ));
            tables.push((
                "attributes term_attribute".to_owned(),
                format!(
                    "term_attribute.id = term_value.attribute_id \
                     AND term_attribute.workspace_id = ${workspace} \
                     AND term_attribute.deleted_at IS NULL{}",
                    text_term_attribute(term, &parameters)
                ),
            ));
            exists_sql(&tables, &text_term_value_matches(term, &parameters), plan)
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    let condition = format!("({branches})");
    match &term.reverse {
        // The path from the linking records is walked in any context, as the
        // rest of a term's path is.
        Some(hop) => reverse_hop_sql(hop, &condition, workspace, parameters.reverse, None, plan),
        None => condition,
    }
}

/// `condition`, which tests the records a reverse hop reaches as `e`, turned
/// into a test of the searched records `e`: one of the records linking to them
/// through the hop meets it. Its parameters start at `parameter`, in
/// [`REVERSE_HOP_PARAMETERS`] order. Edges resolve for the context path
/// `context`, or in any context without one. Deleted linking records and
/// inactive edges never count, and a hop the reader may not read through
/// matches nothing.
pub(super) fn reverse_hop_sql(
    hop: &ReverseHop,
    condition: &str,
    workspace: usize,
    parameter: usize,
    context: Option<usize>,
    plan: FilterPlan,
) -> String {
    if !hop.readable {
        return "FALSE".to_owned();
    }
    let (blueprint, field) = (parameter, parameter + 1);
    let edge_context = context
        .map(|context| {
            format!(
                " AND {}",
                resolved_context(
                    "reverse_edge",
                    "reverse_relationship",
                    &format!("${context}")
                )
            )
        })
        .unwrap_or_default();
    let relationship = |source: &str| {
        format!(
            "reverse_relationship.id = reverse_edge.attribute_id \
             AND reverse_relationship.blueprint_id = {source}.blueprint_id \
             AND reverse_relationship.blueprint_version = {source}.blueprint_version \
             AND reverse_relationship.workspace_id = ${workspace} \
             AND reverse_relationship.deleted_at IS NULL \
             AND reverse_relationship.value_type = 'relationship' \
             AND reverse_relationship.code = ${field}"
        )
    };
    // The linking record is `e` again inside, so the condition reads as it
    // would on the searched blueprint.
    match plan {
        FilterPlan::FromValue => format!(
            "e.id IN (SELECT reverse_edge.relationship_target_record_id FROM records e \
             JOIN attribute_values reverse_edge ON reverse_edge.record_id = e.id \
              AND reverse_edge.workspace_id = ${workspace} AND reverse_edge.active \
              AND reverse_edge.relationship_target_record_id IS NOT NULL \
             JOIN attributes reverse_relationship ON {}{edge_context} \
             WHERE e.workspace_id = ${workspace} AND e.deleted_at IS NULL \
               AND e.blueprint_id = ${blueprint}::uuid AND {condition})",
            relationship("e")
        ),
        FilterPlan::PerRecord => format!(
            "EXISTS (SELECT 1 FROM attribute_values reverse_edge \
             JOIN records reverse_source ON reverse_source.id = reverse_edge.record_id \
              AND reverse_source.workspace_id = ${workspace} \
              AND reverse_source.deleted_at IS NULL \
              AND reverse_source.blueprint_id = ${blueprint}::uuid \
             JOIN attributes reverse_relationship ON {} \
             WHERE reverse_edge.relationship_target_record_id = e.id \
               AND reverse_edge.workspace_id = ${workspace} AND reverse_edge.active{edge_context} \
               AND EXISTS (SELECT 1 FROM records e WHERE e.id = reverse_source.id AND {condition}) \
             OFFSET 0)",
            relationship("reverse_source")
        ),
    }
}

/// The condition limiting a text term to the attribute it names, if any.
pub(super) fn text_term_attribute(
    term: &ResolvedTextTerm,
    parameters: &TextTermParameters,
) -> String {
    match term.attribute {
        Some(_) => format!(" AND term_attribute.code = ${}", parameters.attribute),
        None => String::new(),
    }
}

/// Whether `term_value`, of `term_attribute`, matches a text term. A typed term
/// compares its leaf's column, so the per-attribute value indexes serve it; the
/// operators come from the parsed bounds, and the bounds are parameters.
pub(super) fn text_term_value_matches(
    term: &ResolvedTextTerm,
    parameters: &TextTermParameters,
) -> String {
    if let Some(TypedTermValues {
        column,
        column_type,
        bounds,
    }) = &term.typed
    {
        let mut condition = format!("term_value.{column} IS NOT NULL");
        for (index, (operator, _)) in bounds.iter().enumerate() {
            write!(
                condition,
                " AND term_value.{column} {operator} ${}::{column_type}",
                parameters.bounds + index
            )
            .expect("writing to a string");
        }
        return condition;
    }
    let value = if term.text_only {
        "term_value.value_text"
    } else {
        "COALESCE(term_value.value_text, term_value.value_number::text, \
         term_value.value_integer::text, term_value.value_boolean::text, \
         term_value.value_date::text, term_value.value_datetime::text, \
         term_value.value_time::text)"
    };
    let contains = format!("{value} ILIKE ${}", parameters.pattern);
    let similar = match &term.similar {
        None => return contains,
        Some(SimilarValues::Listed(_)) => format!(
            "term_value.value_text = ANY(${}::text[])",
            parameters.listed_similar
        ),
        Some(SimilarValues::Compared(_)) => format!(
            "word_similarity(${}, term_value.value_text) >= {FUZZY_WORD_SIMILARITY}",
            parameters.compared_similar
        ),
    };
    format!("({contains} OR (term_attribute.tags ? '{FUZZY_SEARCH_TAG}' AND {similar}))")
}

/// A text term's path from level `start`, walked backwards from the matching values
/// or listed IDs. PostgreSQL can't estimate a pattern, so left to choose it would
/// start from the far larger set of edges.
pub(super) fn text_term_from_matches(
    term: &ResolvedTextTerm,
    start: usize,
    workspace: usize,
    parameter: usize,
) -> String {
    let parameters = TextTermParameters::new(parameter);
    let matches = if term.ids.is_some() {
        format!("SELECT unnest(${}::uuid[]) AS record_id", parameters.ids)
    } else {
        format!(
            "SELECT term_value.record_id FROM records term_record \
             JOIN attribute_values term_value ON term_value.record_id = term_record.id \
             JOIN attributes term_attribute ON term_attribute.id = term_value.attribute_id \
              AND term_attribute.workspace_id = ${workspace} AND term_attribute.deleted_at IS NULL{} \
             WHERE term_record.workspace_id = ${workspace} AND term_record.deleted_at IS NULL \
               AND term_record.blueprint_id = ANY(${}::uuid[]) \
               AND term_value.workspace_id = ${workspace} AND term_value.active \
               AND term_value.relationship_target_record_id IS NULL \
               AND {}",
            text_term_attribute(term, &parameters),
            parameters.level(term.fields.len()),
            text_term_value_matches(term, &parameters)
        )
    };
    let mut reached = "term_matches.record_id".to_owned();
    let mut joins = String::new();
    for level in (start..term.fields.len()).rev() {
        let (target, edge, relationship) = (
            format!("term_target_{level}"),
            format!("term_edge_{level}"),
            format!("term_relationship_{level}"),
        );
        write!(
            joins,
            " JOIN records {target} ON {target}.id = {reached} \
              AND {target}.workspace_id = ${workspace} AND {target}.deleted_at IS NULL \
              AND {target}.blueprint_id = ANY(${target_level}::uuid[]) \
             JOIN attribute_values {edge} ON {edge}.relationship_target_record_id = {target}.id \
              AND {edge}.workspace_id = ${workspace} AND {edge}.active \
             JOIN attributes {relationship} ON {relationship}.id = {edge}.attribute_id \
              AND {relationship}.workspace_id = ${workspace} \
              AND {relationship}.deleted_at IS NULL \
              AND {relationship}.value_type = 'relationship' \
              AND {relationship}.code = ${fields}[{field}]",
            target_level = parameters.level(level + 1),
            fields = parameters.fields,
            field = level + 1,
        )
        .expect("writing to a string");
        reached = format!("{edge}.record_id");
    }
    format!(
        "e.id IN (WITH term_matches AS MATERIALIZED ({matches}) \
         SELECT {reached} FROM term_matches{joins})"
    )
}

/// One tree facet selection over `e`, from parameter `parameter`: context, selected
/// nodes, target blueprint, hierarchy field, hop blueprints and hop fields. It walks
/// down from the selection and back along the path through the target-side indexes,
/// so its cost follows the size of the selected subtrees.
pub(super) fn tree_facet_sql(facet: &ResolvedTreeFacet, parameter: usize) -> String {
    let (context, selected, target, hierarchy, blueprints, fields) = (
        parameter,
        parameter + 1,
        parameter + 2,
        parameter + 3,
        parameter + 4,
        parameter + 5,
    );
    let context_path = FACET_CONTEXT_PATH_SQL.replace("$4", &format!("${context}"));
    let subtree = facet_sources_sql("allowed", &format!("${target}"), &format!("${hierarchy}"));
    let mut reached = "allowed".to_owned();
    let mut hops = String::new();
    for hop in (0..facet.hop_fields.len()).rev() {
        let sources = facet_sources_sql(
            &reached,
            &format!("${blueprints}[{}]", hop + 1),
            &format!("${fields}[{}]", hop + 1),
        );
        write!(hops, ", hop_{hop} AS ({sources})").expect("writing to a string");
        reached = format!("hop_{hop}");
    }
    format!(
        "e.id IN (WITH RECURSIVE {context_path}, allowed AS (\
           SELECT unnest(${selected}::uuid[]) AS id UNION {subtree}\
         ){hops} SELECT id FROM {reached})"
    )
}

/// One `AND` condition per filter restricting `e`, or nothing without filters.
/// Each stays correlated to `e`, so PostgreSQL can start from whichever side is
/// smaller and a page can stop early. Parameters start at `first_parameter`,
/// past the statement's own, and are bound with [`bind_record_filters`]:
/// workspace and context path, then each filter's own in order.
pub(super) fn record_filters_clause(
    matching: RecordMatching<'_>,
    first_parameter: usize,
) -> String {
    let Some(filters) = matching.filters else {
        return String::new();
    };
    let narrowed = matching.broad
        || matching.ids.is_some()
        || !filters.text_terms.is_empty()
        || !filters.tree_facets.is_empty();
    let (workspace, context) = (first_parameter, first_parameter + 1);
    let mut next = first_parameter + 2;
    let mut conditions = Vec::new();
    let filter_plan = if narrowed {
        FilterPlan::PerRecord
    } else {
        FilterPlan::FromValue
    };
    for filter in &filters.filters {
        let condition = attribute_filter_sql(filter, workspace, context, next, narrowed);
        conditions.push(match &filter.reverse {
            Some(hop) => reverse_hop_sql(
                hop,
                &condition,
                workspace,
                next + 3,
                Some(context),
                filter_plan,
            ),
            None => condition,
        });
        next += 3 + REVERSE_HOP_PARAMETERS;
    }
    for filter in &filters.relationship_filters {
        let selected = next;
        next += 1;
        // Each path's tables and parameters, in the order they are bound.
        let paths: Vec<_> = filter
            .paths
            .iter()
            .map(|path| {
                let first = next;
                next += 1 + REVERSE_HOP_PARAMETERS;
                let (tables, _) = relationship_hop_tables(
                    path.relationship_path.len(),
                    first,
                    workspace,
                    context,
                );
                (path, first, tables)
            })
            .collect();
        // `all` tests each selected record on its own, so through a reverse
        // hop different linking records may cover different ones.
        let targets: Vec<String> = match filter.match_mode {
            RelationshipMatch::Any => vec![format!("= ANY(${selected}::uuid[])")],
            RelationshipMatch::All => (1..=filter.selected_target_ids.len())
                .map(|index| format!("= (${selected}::uuid[])[{index}]"))
                .collect(),
        };
        let condition = targets
            .iter()
            .map(|target| {
                let reached = paths
                    .iter()
                    .map(|(path, first, tables)| {
                        let last_edge = format!("edge_{}", path.relationship_path.len());
                        let reaches = exists_sql(
                            tables,
                            &format!("{last_edge}.relationship_target_record_id {target}"),
                            filter_plan,
                        );
                        match &path.reverse {
                            Some(hop) => reverse_hop_sql(
                                hop,
                                &reaches,
                                workspace,
                                first + 1,
                                Some(context),
                                filter_plan,
                            ),
                            None => reaches,
                        }
                    })
                    .collect::<Vec<_>>();
                if reached.is_empty() {
                    "FALSE".to_owned()
                } else {
                    format!("({})", reached.join(" OR "))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        conditions.push(format!("({condition})"));
    }
    for term in &filters.text_terms {
        let plan = if matching.broad {
            FilterPlan::PerRecord
        } else {
            FilterPlan::FromValue
        };
        let condition = text_term_sql(term, workspace, next, plan);
        match conditions.pop() {
            Some(previous) if term.or_previous => {
                conditions.push(format!("({previous} OR {condition})"));
            }
            previous => {
                conditions.extend(previous);
                conditions.push(condition);
            }
        }
        next += TEXT_TERM_PARAMETERS;
    }
    for facet in &filters.tree_facets {
        conditions.push(tree_facet_sql(facet, next));
        next += TREE_FACET_PARAMETERS;
    }
    conditions
        .iter()
        .map(|condition| format!("AND {condition}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The CTEs `{chosen}` and `{edges}(source_id, target_id)` of one relationship field,
/// after a `context_path` CTE. `sources` narrows the sources with a join on
/// `av.record_id`, `version` adds a condition on `source`, and `target` selects
/// targets. Choosing each source's context in one sorted pass, rather than with a
/// per-source LATERAL subquery, keeps this a few index scans and hash joins whose row
/// counts the planner estimates well.
pub(super) fn resolved_edges_sql(
    [chosen, edges]: [&str; 2],
    blueprint: &str,
    field: &str,
    sources: &str,
    version: &str,
    target: &str,
) -> String {
    format!(
        r#"{chosen} AS (
                    SELECT DISTINCT ON (av.record_id) av.record_id, av.attribute_id, av.context_id
                    FROM attributes a
                    JOIN context_path path ON path.depth = 0 OR a.context_fallback <> 'none'
                    JOIN attribute_values av ON av.attribute_id = a.id AND av.context_id = path.id
                     AND av.active AND av.relationship_target_record_id IS NOT NULL
                    {sources}
                    JOIN records source ON source.id = av.record_id AND source.blueprint_id = {blueprint}
                     AND source.blueprint_version = a.blueprint_version AND source.deleted_at IS NULL
                    WHERE a.blueprint_id = {blueprint} AND a.code = {field}
                      {version}
                    ORDER BY av.record_id, path.depth
                ), {edges}(source_id, target_id) AS (
                    SELECT DISTINCT {chosen}.record_id, av.relationship_target_record_id
                    FROM {chosen}
                    JOIN attribute_values av ON av.record_id = {chosen}.record_id
                     AND av.attribute_id = {chosen}.attribute_id AND av.context_id = {chosen}.context_id
                     AND av.active AND av.relationship_target_record_id IS NOT NULL
                    JOIN records target ON target.id = av.relationship_target_record_id
                    WHERE {target} AND target.deleted_at IS NULL
                )"#
    )
}

/// `(node, member)` pairs of each node and everything under it, once each even when
/// the hierarchy has several parents or a cycle.
pub(super) fn subtree_pairs(
    nodes: &[Uuid],
    children_by_parent: &HashMap<Uuid, Vec<Uuid>>,
) -> Vec<(Uuid, Uuid)> {
    let mut pairs = Vec::new();
    for &node in nodes {
        let mut visited = HashSet::new();
        let mut pending = vec![node];
        while let Some(member) = pending.pop() {
            if visited.insert(member) {
                pairs.push((node, member));
                pending.extend(children_by_parent.get(&member).into_iter().flatten());
            }
        }
    }
    pairs
}

/// The IDs from a root down to `node`'s parent, along the shortest way up and
/// the lowest parent IDs among equally short ones. A node that reaches no
/// root, because every way up loops, follows its lowest parents until one
/// repeats.
pub(super) fn ancestor_path(parents_by_child: &HashMap<Uuid, Vec<Uuid>>, node: Uuid) -> Vec<Uuid> {
    let sorted_parents = |child: &Uuid| {
        let mut parents = parents_by_child.get(child).cloned().unwrap_or_default();
        parents.sort_unstable();
        parents
    };
    let mut child_of: HashMap<Uuid, Uuid> = HashMap::new();
    let mut queue = VecDeque::from([node]);
    let mut seen = HashSet::from([node]);
    let mut root = None;
    while let Some(current) = queue.pop_front() {
        if current != node && !parents_by_child.contains_key(&current) {
            root = Some(current);
            break;
        }
        for parent in sorted_parents(&current) {
            if seen.insert(parent) {
                child_of.insert(parent, current);
                queue.push_back(parent);
            }
        }
    }
    let mut path = Vec::new();
    match root {
        Some(root) => {
            let mut current = root;
            while current != node {
                path.push(current);
                current = child_of[&current];
            }
        }
        None => {
            let mut seen = HashSet::from([node]);
            let mut current = node;
            while let Some(&parent) = sorted_parents(&current).first() {
                if !seen.insert(parent) {
                    break;
                }
                path.push(parent);
                current = parent;
            }
            path.reverse();
        }
    }
    path
}

/// Rewrites each `$n` placeholder of `sql` to `$map(n)`.
pub(super) fn renumber_parameters(sql: &str, map: impl Fn(usize) -> usize) -> String {
    let mut renumbered = String::with_capacity(sql.len() + 16);
    let mut chars = sql.char_indices().peekable();
    while let Some((_, character)) = chars.next() {
        if character != '$' {
            renumbered.push(character);
            continue;
        }
        let mut digits = String::new();
        while let Some((_, digit)) = chars.peek().filter(|(_, next)| next.is_ascii_digit()) {
            digits.push(*digit);
            chars.next();
        }
        match digits.parse::<usize>() {
            Ok(parameter) => {
                renumbered.push('$');
                renumbered.push_str(&map(parameter).to_string());
            }
            Err(_) => {
                renumbered.push('$');
                renumbered.push_str(&digits);
            }
        }
    }
    renumbered
}

/// The predicate of an optional [`ExportStatusFilter`] bound as JSON at
/// `parameter`, over the records aliased `e`.
pub(super) fn export_status_clause(
    parameter: usize,
    filter: Option<&ExportStatusFilter>,
) -> String {
    // Equality or IS NULL, unlike IS NOT DISTINCT FROM, can use the mapping
    // indexes.
    let connection = if filter.is_some_and(|filter| filter.connection.is_some()) {
        format!("export_mapping.connection = ${parameter}->>'connection'")
    } else {
        "export_mapping.connection IS NULL".to_owned()
    };
    format!(
        "AND (${parameter}::jsonb IS NULL OR EXISTS (SELECT 1 FROM extension_export_mappings export_mapping \
         WHERE export_mapping.workspace_id = e.workspace_id AND export_mapping.record_id = e.id \
           AND export_mapping.extension_id = ${parameter}->>'extension_id' \
           AND {connection} AND {current} \
           AND export_mapping.status = ${parameter}->>'status'))",
        current = super::super::extension_export_state::current_destination("export_mapping")
    )
}

/// The export status and data quality predicates of a search scope.
/// `parameter` is the export status filter's bind position.
pub(super) fn record_filter_clauses(
    parameter: usize,
    export_status: Option<&ExportStatusFilter>,
    data_quality: Option<DataQualityFilter>,
) -> String {
    format!(
        "{} {}",
        export_status_clause(parameter, export_status),
        data_quality_clause(data_quality)
    )
}

/// Restricts `e` to the records in `filter`. The clause binds nothing: its
/// codes come from closed enums. Open findings are read from the
/// needs-attention tag, which the tags index serves.
pub(super) fn data_quality_clause(filter: Option<DataQualityFilter>) -> String {
    let findings = |state: &str| {
        format!(
            "EXISTS (SELECT 1 FROM rule_findings data_quality_finding \
              WHERE data_quality_finding.workspace_id = e.workspace_id \
                AND data_quality_finding.record_id = e.id \
                AND data_quality_finding.state {state})"
        )
    };
    let open = format!("e.system_tags @> ARRAY['{NEEDS_ATTENTION_SYSTEM_TAG}']");
    match filter {
        None => String::new(),
        Some(DataQualityFilter::Open) => format!("AND {open}"),
        Some(DataQualityFilter::Acknowledged) => format!(
            "AND {} AND NOT {open}",
            findings(&format!("= '{}'", RuleFindingState::Acknowledged.as_str()))
        ),
        Some(DataQualityFilter::Clean) => format!(
            "AND NOT {}",
            findings(&format!("<> '{}'", RuleFindingState::Resolved.as_str()))
        ),
    }
}

/// The JSON bound for [`export_status_clause`].
pub(super) fn export_status_param(filter: Option<&ExportStatusFilter>) -> Option<Value> {
    filter.map(|filter| {
        serde_json::json!({
            "extension_id": filter.extension_id,
            "connection": filter.connection,
            "status": filter.status,
        })
    })
}

/// The `records e` source and filter of a query over every search match, for
/// matching IDs bound at `$parameter`. The ID list drives the join: with an
/// `e.id = ANY(...)` filter, a cached generic plan scans every record of the
/// blueprint and compares each one against the whole list.
pub(super) fn matching_records(matching: bool, parameter: usize) -> (String, String) {
    if matching {
        (
            format!(
                "(SELECT DISTINCT unnest(${parameter}::uuid[]) AS id) matching JOIN records e ON e.id = matching.id"
            ),
            String::new(),
        )
    } else {
        (
            "records e".to_owned(),
            format!("AND ${parameter}::uuid[] IS NULL"),
        )
    }
}

/// `FROM ... WHERE` over a page's matches for the version and total statements:
/// `$1` blueprint, `$2` optional version, `$3` workspace, `$4` matching IDs, `$5`
/// system tags, `$6` outdated, `$7` current version.
pub(super) fn result_version_matches(
    matching: RecordMatching<'_>,
    export_status_sql: &str,
    filters_parameter: usize,
) -> String {
    let (records, matching_sql) = matching_records(matching.ids.is_some(), 4);
    let filters_sql = record_filters_clause(matching, filters_parameter);
    format!(
        "FROM {records}
          WHERE e.blueprint_id = $1
            AND ($2::bigint IS NULL OR e.blueprint_version = $2)
            AND e.workspace_id = $3
            AND e.deleted_at IS NULL
            {matching_sql}
            {filters_sql}
            AND ($5::text[] IS NULL OR e.system_tags @> $5)
            {export_status_sql}
            AND (NOT $6 OR e.blueprint_version <> $7)"
    )
}

/// `FROM ... WHERE` over a blueprint's matching records: `$1` blueprint, `$2`
/// optional version, `$3` matching IDs, `$4` workspace. `$5` is left for the
/// statement's limit, and [`record_filters_clause`] follows it.
pub(super) fn matching_records_from(matching: RecordMatching<'_>) -> String {
    let (records, matching_sql) = matching_records(matching.ids.is_some(), 3);
    let filters_sql = record_filters_clause(matching, 6);
    format!(
        "FROM {records}
          WHERE e.blueprint_id = $1
            AND ($2::bigint IS NULL OR e.blueprint_version = $2)
            AND e.workspace_id = $4 AND e.deleted_at IS NULL
            {matching_sql}
            {filters_sql}"
    )
}

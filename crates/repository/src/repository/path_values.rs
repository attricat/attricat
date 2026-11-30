//! Values read through attribute paths such as `item.base_unit.code` for a
//! page of records at once, shared by table columns and `suffix` paths.
//!
//! [`AttricatRepository::path_values`] walks every path of every root one hop
//! depth at a time, so paths sharing a prefix share its hops and a page costs
//! one edge query and one authorization check per depth, plus one query for
//! all leaves, however many records and paths it has. Each hop and leaf is
//! resolved in the requested context with fallback, and a path stops at a
//! linked record the reader may not read.

use std::collections::{HashMap, HashSet};

use attricat_domain::value_type::ValueType;
use attricat_validation::saved_search::{FIELD_PATH_SEPARATOR, MAX_RELATIONSHIP_HOPS};
use serde_json::Value;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::record_search::{SearchContext, resolved_context};
use super::{AttricatRepository, RepositoryError};

/// What [`AttricatRepository::path_values`] reads for each root: by path,
/// each leaf value with the record that holds it, in no particular order and
/// without repeats.
pub(super) type PathValues = HashMap<Uuid, HashMap<String, Vec<(Uuid, Value)>>>;

#[derive(sqlx::FromRow)]
struct PathEdgeRow {
    source_id: Uuid,
    code: String,
    target_id: Uuid,
}

#[derive(sqlx::FromRow)]
struct PathLeafRow {
    id: Uuid,
    code: String,
    /// The leaf type requested, or `None` for any scalar.
    value_type: Option<String>,
    inherit: bool,
    preview: Option<Value>,
}

/// One requested leaf: a record, the attribute code, and the value type it
/// must have (`None` for any scalar).
type LeafKey = (Uuid, String, Option<ValueType>);

impl AttricatRepository {
    /// The values of `paths` from each of `roots`, as the reader sees them in
    /// `context`. A path is a local attribute or up to
    /// [`MAX_RELATIONSHIP_HOPS`] relationships and an attribute of the linked
    /// record, with the value type its leaf must have, or `None` to accept any
    /// scalar. Relationship metadata comes from each record's pinned blueprint
    /// revision and leaves from preview projections. The roots themselves are
    /// not checked for read access; every record a hop reaches is.
    pub(super) async fn path_values(
        &self,
        roots: &[Uuid],
        paths: &HashMap<String, Option<ValueType>>,
        context: &SearchContext,
    ) -> Result<PathValues, RepositoryError> {
        let mut values = PathValues::new();
        let paths: Vec<(&str, Option<ValueType>, Vec<&str>)> = paths
            .iter()
            .filter_map(|(path, leaf_type)| {
                let parts: Vec<_> = path.split(FIELD_PATH_SEPARATOR).collect();
                (parts.len() <= MAX_RELATIONSHIP_HOPS + 1).then_some((
                    path.as_str(),
                    *leaf_type,
                    parts,
                ))
            })
            .collect();
        if roots.is_empty() || paths.is_empty() {
            return Ok(values);
        }
        // `reached` maps a hop prefix to the (root, record) pairs at its end;
        // the empty prefix is the roots themselves.
        let mut reached: HashMap<String, Vec<(Uuid, Uuid)>> =
            HashMap::from([(String::new(), roots.iter().map(|id| (*id, *id)).collect())]);
        let depths = paths
            .iter()
            .map(|(_, _, parts)| parts.len() - 1)
            .max()
            .unwrap_or(0);
        for depth in 0..depths {
            let hops: HashSet<(String, &str)> = paths
                .iter()
                .filter(|(_, _, parts)| parts.len() - 1 > depth)
                .map(|(_, _, parts)| (parts[..depth].join("."), parts[depth]))
                .collect();
            let requested: HashSet<(Uuid, &str)> = hops
                .iter()
                .flat_map(|(prefix, relationship)| {
                    reached
                        .get(prefix)
                        .into_iter()
                        .flatten()
                        .map(|(_, current)| (*current, *relationship))
                })
                .collect();
            if requested.is_empty() {
                break;
            }
            let (sources, codes): (Vec<Uuid>, Vec<&str>) = requested.into_iter().unzip();
            let edges = sqlx::query_as::<_, PathEdgeRow>(AssertSqlSafe(
                r#"SELECT av.record_id AS source_id, a.code, target.id AS target_id
                   FROM UNNEST($1::uuid[], $2::text[]) AS hop(source_id, code)
                   JOIN attribute_values av ON av.record_id = hop.source_id
                    AND av.workspace_id = $3 AND av.active
                    AND av.relationship_target_record_id IS NOT NULL
                   JOIN records source ON source.id = av.record_id
                    AND source.workspace_id = $3 AND source.deleted_at IS NULL
                   JOIN attributes a ON a.id = av.attribute_id
                    AND a.blueprint_id = source.blueprint_id
                    AND a.blueprint_version = source.blueprint_version
                    AND a.workspace_id = $3
                    AND a.code = hop.code AND a.value_type = 'relationship'
                   JOIN records target ON target.id = av.relationship_target_record_id
                    AND target.workspace_id = $3 AND target.deleted_at IS NULL
                   JOIN blueprints target_blueprint ON target_blueprint.id = target.blueprint_id
                    AND target_blueprint.version = target.blueprint_version
                    AND (target_blueprint.code = a.target_blueprint_code
                         OR target_blueprint.code = ANY(a.target_blueprint_codes))
                  WHERE {edge_context}"#
                    .replace("{edge_context}", &resolved_context("av", "a", "$4")),
            ))
            .bind(&sources)
            .bind(&codes)
            .bind(self.workspace_id.0)
            .bind(&context.ids)
            .fetch_all(&self.pool)
            .await?;
            // A reader sees neither a record they may not read nor anything
            // reached through it.
            let readable = self
                .actor_readable_record_ids(
                    &edges
                        .iter()
                        .map(|edge| edge.target_id)
                        .collect::<HashSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>(),
                )
                .await?;
            let mut targets: HashMap<(Uuid, String), Vec<Uuid>> = HashMap::new();
            for edge in edges
                .into_iter()
                .filter(|edge| Self::actor_may_read(&readable, &edge.target_id))
            {
                targets
                    .entry((edge.source_id, edge.code))
                    .or_default()
                    .push(edge.target_id);
            }
            for (prefix, relationship) in hops {
                let next: Vec<_> = reached
                    .get(&prefix)
                    .into_iter()
                    .flatten()
                    .flat_map(|(root, current)| {
                        targets
                            .get(&(*current, relationship.to_owned()))
                            .into_iter()
                            .flatten()
                            .map(move |target| (*root, *target))
                    })
                    .collect();
                let path = if prefix.is_empty() {
                    relationship.to_owned()
                } else {
                    format!("{prefix}.{relationship}")
                };
                reached.insert(path, next);
            }
        }
        // Every leaf of every path is read in one query; only the leaf
        // attribute of each context's preview is selected.
        let requested: HashSet<(Uuid, &str, Option<ValueType>)> = paths
            .iter()
            .flat_map(|(_, leaf_type, parts)| {
                let leaf = parts[parts.len() - 1];
                reached
                    .get(&parts[..parts.len() - 1].join("."))
                    .into_iter()
                    .flatten()
                    .map(move |(_, id)| (*id, leaf, *leaf_type))
            })
            .collect();
        if requested.is_empty() {
            return Ok(values);
        }
        let mut leaf_ids = Vec::with_capacity(requested.len());
        let mut leaf_codes = Vec::with_capacity(requested.len());
        let mut leaf_types = Vec::with_capacity(requested.len());
        for (id, code, value_type) in requested {
            leaf_ids.push(id);
            leaf_codes.push(code);
            leaf_types.push(value_type.map(ValueType::as_str));
        }
        let scalar_types: Vec<&str> = ValueType::ALL
            .iter()
            .filter(|value_type| value_type.is_scalar())
            .map(|value_type| value_type.as_str())
            .collect();
        let leaves: HashMap<LeafKey, Value> = sqlx::query_as::<_, PathLeafRow>(
            r#"SELECT e.id, leaf.code, leaf.value_type, a.context_fallback <> 'none' AS inherit,
                      (SELECT jsonb_object_agg(context.key, jsonb_build_object(leaf.code, context.value -> leaf.code))
                         FROM jsonb_each(e.projections -> 'preview') context
                        WHERE context.value ? leaf.code) AS preview
               FROM UNNEST($1::uuid[], $2::text[], $3::text[]) AS leaf(id, code, value_type)
               JOIN records e ON e.id = leaf.id
                AND e.workspace_id = $4 AND e.deleted_at IS NULL
               JOIN attributes a ON a.blueprint_id = e.blueprint_id
                AND a.blueprint_version = e.blueprint_version
                AND a.code = leaf.code
                AND (a.value_type = leaf.value_type
                     OR (leaf.value_type IS NULL AND a.value_type = ANY($5)))
                AND a.workspace_id = $4 AND a.deleted_at IS NULL"#,
        )
        .bind(&leaf_ids)
        .bind(&leaf_codes)
        .bind(&leaf_types)
        .bind(self.workspace_id.0)
        .bind(&scalar_types)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .filter_map(|row| {
            let preview = row.preview?;
            let value = context
                .resolve_preview(&preview, &row.code, row.inherit)
                .cloned()?;
            let value_type = match row.value_type {
                Some(code) => Some(ValueType::parse(&code)?),
                None => None,
            };
            Some(((row.id, row.code, value_type), value))
        })
        .collect();
        for (path, leaf_type, parts) in &paths {
            let leaf = parts[parts.len() - 1];
            for (root, id) in reached
                .get(&parts[..parts.len() - 1].join("."))
                .into_iter()
                .flatten()
            {
                let key = (*id, leaf.to_owned(), *leaf_type);
                if let Some(value) = leaves.get(&key) {
                    let found = values
                        .entry(*root)
                        .or_default()
                        .entry((*path).to_owned())
                        .or_default();
                    let pair = (*id, value.clone());
                    if !found.contains(&pair) {
                        found.push(pair);
                    }
                }
            }
        }
        Ok(values)
    }
}

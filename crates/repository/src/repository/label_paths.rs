//! Record labels whose `dropdown_option` names a relationship path, such as a
//! stock item labelled by `product.name`.
//!
//! A label is built when it is read, from the record's stored preview, so a
//! path value is read then too: renaming the product changes every stock
//! item's label at once, without rewriting their previews, and a reader sees
//! a linked value only when they may read every record on its path. Storing
//! path values in the preview would need a rewrite of every record linking to
//! a renamed one, and would show the same value to every reader.
//!
//! [`AttricatRepository::label_path_values`] reads the paths of a page of
//! labels together: one query per hop depth, one for the leaves' previews and
//! one authorization check, and none when no label names a path.
//! [`labelled_preview`] then adds the values to a preview under their paths,
//! where [`super::record_projection::display_label`] finds them like
//! attribute values.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::{AttricatRepository, RepositoryError};

/// Separates the hops of a label path.
const LABEL_PATH_SEPARATOR: char = '.';

/// The path values of each record's label, by record: for each context the
/// linked record has values in, the value of each path.
pub(super) type LabelPathValues = HashMap<Uuid, Map<String, Value>>;

/// The relationship-path fields of a blueprint's `dropdown_option` view.
pub(super) fn label_paths(views: &Value) -> Vec<&str> {
    views
        .get("dropdown_option")
        .and_then(|view| view.get("fields"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|field| field.contains(LABEL_PATH_SEPARATOR))
        .collect()
}

/// `preview` with the label path values of its record added to each context,
/// for [`super::record_projection::display_label`]. Without path values it is
/// the preview itself.
pub(super) fn labelled_preview<'a>(
    preview: &'a Value,
    paths: Option<&Map<String, Value>>,
) -> Cow<'a, Value> {
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return Cow::Borrowed(preview);
    };
    let mut labelled = preview.clone();
    let Some(contexts) = labelled.as_object_mut() else {
        return Cow::Borrowed(preview);
    };
    for (context, values) in paths {
        let Some(values) = values.as_object() else {
            continue;
        };
        if let Some(target) = contexts
            .entry(context.clone())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
        {
            target.extend(
                values
                    .iter()
                    .map(|(path, value)| (path.clone(), value.clone())),
            );
        }
    }
    Cow::Owned(labelled)
}

/// One path of one record's label, as far as it has been followed.
struct PathWalk {
    root: Uuid,
    path: String,
    hops: Vec<String>,
    leaf: String,
    /// The records reached so far, after the root.
    reached: Vec<Uuid>,
}

impl PathWalk {
    fn current(&self) -> Uuid {
        self.reached.last().copied().unwrap_or(self.root)
    }
}

impl AttricatRepository {
    /// The label path values of `records`, each a record ID and its
    /// blueprint revision's views. Relationships are followed in the default
    /// context, where a single-valued link usually lives; a leaf keeps the
    /// value of each context its record has, and other contexts fall back to
    /// the default one as attribute values do. A path whose records the
    /// actor may not all read, or that ends nowhere, has no value.
    pub(super) async fn label_path_values<'a>(
        &self,
        records: impl IntoIterator<Item = (Uuid, &'a Value)>,
    ) -> Result<LabelPathValues, RepositoryError> {
        let mut walks: Vec<PathWalk> = Vec::new();
        let mut seen = HashSet::new();
        for (root, views) in records {
            for path in label_paths(views) {
                if !seen.insert((root, path)) {
                    continue;
                }
                let mut parts: Vec<String> = path
                    .split(LABEL_PATH_SEPARATOR)
                    .map(str::to_owned)
                    .collect();
                let leaf = parts.pop().expect("a path has a leaf");
                walks.push(PathWalk {
                    root,
                    path: path.to_owned(),
                    hops: parts,
                    leaf,
                    reached: Vec::new(),
                });
            }
        }
        if walks.is_empty() {
            return Ok(LabelPathValues::new());
        }
        let depths = walks.iter().map(|walk| walk.hops.len()).max().unwrap_or(0);
        for depth in 0..depths {
            let requested: HashSet<(Uuid, String)> = walks
                .iter()
                .filter(|walk| walk.hops.len() > depth && walk.reached.len() == depth)
                .map(|walk| (walk.current(), walk.hops[depth].clone()))
                .collect();
            if requested.is_empty() {
                break;
            }
            let (sources, codes): (Vec<Uuid>, Vec<String>) = requested.into_iter().unzip();
            let edges: Vec<(Uuid, String, Uuid)> = sqlx::query_as(
                r#"SELECT DISTINCT ON (hop.source_id, hop.code)
                          hop.source_id, hop.code, target.id
                   FROM UNNEST($1::uuid[], $2::text[]) AS hop(source_id, code)
                   JOIN records source ON source.id = hop.source_id
                    AND source.workspace_id = $3 AND source.deleted_at IS NULL
                   JOIN attributes a ON a.blueprint_id = source.blueprint_id
                    AND a.blueprint_version = source.blueprint_version
                    AND a.workspace_id = $3 AND a.record_id IS NULL AND a.deleted_at IS NULL
                    AND a.code = hop.code AND a.value_type = 'relationship'
                   JOIN attribute_values av ON av.attribute_id = a.id
                    AND av.record_id = source.id AND av.workspace_id = $3 AND av.active
                    AND av.relationship_target_record_id IS NOT NULL
                   JOIN attribute_contexts context ON context.id = av.context_id
                    AND context.workspace_id = $3 AND context.code = $4
                   JOIN records target ON target.id = av.relationship_target_record_id
                    AND target.workspace_id = $3 AND target.deleted_at IS NULL
                   ORDER BY hop.source_id, hop.code, target.id"#,
            )
            .bind(&sources)
            .bind(&codes)
            .bind(self.workspace_id.0)
            .bind(DEFAULT_CONTEXT_CODE)
            .fetch_all(&self.pool)
            .await?;
            let targets: HashMap<(Uuid, String), Uuid> = edges
                .into_iter()
                .map(|(source, code, target)| ((source, code), target))
                .collect();
            for walk in walks
                .iter_mut()
                .filter(|walk| walk.hops.len() > depth && walk.reached.len() == depth)
            {
                if let Some(target) = targets.get(&(walk.current(), walk.hops[depth].clone())) {
                    walk.reached.push(*target);
                }
            }
        }
        // Only walks that reached a leaf record have a value.
        walks.retain(|walk| walk.reached.len() == walk.hops.len());
        let linked: Vec<Uuid> = walks
            .iter()
            .flat_map(|walk| walk.reached.iter().copied())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if linked.is_empty() {
            return Ok(LabelPathValues::new());
        }
        let (readable, leaves) =
            tokio::try_join!(self.actor_readable_record_ids(&linked), async {
                Ok::<_, RepositoryError>(
                    sqlx::query_as::<_, (Uuid, Value)>(
                        r#"SELECT id, projections -> 'preview' FROM records
                           WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL"#,
                    )
                    .bind(&linked)
                    .bind(self.workspace_id.0)
                    .fetch_all(&self.pool)
                    .await?
                    .into_iter()
                    .collect::<HashMap<_, _>>(),
                )
            },)?;
        let mut values = LabelPathValues::new();
        for walk in walks {
            if !walk
                .reached
                .iter()
                .all(|record| Self::actor_may_read(&readable, record))
            {
                continue;
            }
            let Some(contexts) = leaves.get(&walk.current()).and_then(Value::as_object) else {
                continue;
            };
            for (context, leaf_values) in contexts {
                let Some(value) = leaf_values.get(&walk.leaf).filter(|value| !value.is_null())
                else {
                    continue;
                };
                if let Some(paths) = values
                    .entry(walk.root)
                    .or_default()
                    .entry(context.clone())
                    .or_insert_with(|| Value::Object(Map::new()))
                    .as_object_mut()
                {
                    paths.insert(walk.path.clone(), value.clone());
                }
            }
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_path_fields_of_a_label() {
        let views =
            json!({"dropdown_option": {"fields": ["number", "product.name", "product.code"]}});
        assert_eq!(label_paths(&views), ["product.name", "product.code"]);
        assert!(label_paths(&json!({})).is_empty());
    }

    #[test]
    fn adds_path_values_to_each_context_of_a_preview() {
        let preview = json!({"default": {"number": "S-1"}});
        assert!(matches!(labelled_preview(&preview, None), Cow::Borrowed(_)));
        let paths = json!({"default": {"product.name": "Bolt"}, "pl": {"product.name": "Śruba"}});
        let labelled = labelled_preview(&preview, paths.as_object());
        assert_eq!(
            *labelled,
            json!({
                "default": {"number": "S-1", "product.name": "Bolt"},
                "pl": {"product.name": "Śruba"}
            })
        );
    }
}

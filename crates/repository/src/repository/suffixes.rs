//! Read-time unit suffixes: a `number` or `integer` field or table column
//! may list attribute paths, such as `[conversion.unit.code,
//! item.base_unit.code]`, whose first value the reader may see is shown
//! after the number.
//!
//! Like label paths, suffix values are read when a record is read and never
//! stored, so renaming a unit changes every record that shows it. Reads
//! return the value of each path, keyed by path, in `suffix_values`; a client
//! picks each field's first listed path with a value, so a form can replace
//! the values of one relationship's paths when the user changes it. Paths are
//! walked by [`AttricatRepository::path_values`], each hop and leaf in the
//! displayed context with fallback, and a path through a record the reader
//! may not read has no value.

use std::collections::{HashMap, HashSet};

use attricat_domain::value_type::ValueType;
use attricat_validation::saved_search::FIELD_PATH_SEPARATOR;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::record_search::SearchContext;
use super::record_values::ContextTree;
use super::{AttricatRepository, RepositoryError};

/// The view whose column suffixes the table reads; every other view is a
/// layout whose field suffixes record reads return.
const TABLE_VIEW: &str = attricat_blueprint::TABLE_VIEW;

/// The columns of the table view among a revision's `views`, as stored.
pub(super) fn table_view_columns(views: &Value) -> impl Iterator<Item = &Value> {
    views
        .get(TABLE_VIEW)
        .and_then(|table| table.get("columns"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The paths a field block or table column lists as its `suffix`.
pub(super) fn suffix_paths(node: &Value) -> impl Iterator<Item = String> + '_ {
    node.get("suffix")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
}

/// The `suffix` paths of the field blocks of a revision's layouts: every view
/// but the table.
pub(super) fn layout_suffix_paths(views: &Value) -> HashSet<String> {
    let mut found = HashSet::new();
    if let Some(views) = views.as_object() {
        for (_, view) in views.iter().filter(|(name, _)| name.as_str() != TABLE_VIEW) {
            field_suffix_paths(view, &mut found);
        }
    }
    found
}

/// The `suffix` paths of every view of a revision: its layouts' field blocks
/// and its table's columns. A form previews them all, as both its own fields
/// and a table of these records on another record's page (an incoming
/// relationship table) show them while a row is edited.
pub(super) fn view_suffix_paths(views: &Value) -> HashSet<String> {
    let mut found = layout_suffix_paths(views);
    found.extend(table_view_columns(views).flat_map(suffix_paths));
    found
}

/// Adds the `suffix` paths of `node` and the blocks it contains.
fn field_suffix_paths(node: &Value, found: &mut HashSet<String>) {
    match node {
        Value::Object(block) => {
            if block.get("type").and_then(Value::as_str) == Some("field") {
                found.extend(suffix_paths(node));
            }
            for value in block.values() {
                field_suffix_paths(value, found);
            }
        }
        Value::Array(nodes) => {
            for node in nodes {
                field_suffix_paths(node, found);
            }
        }
        _ => {}
    }
}

/// The first value of each path that has one.
fn first_values(found: HashMap<String, Vec<(Uuid, Value)>>) -> Map<String, Value> {
    found
        .into_iter()
        .filter_map(|(path, values)| Some((path, values.into_iter().next()?.1)))
        .collect()
}

impl AttricatRepository {
    /// The values of `paths` from `record_id` in `context`, by path. The
    /// caller has checked that the reader may read the record.
    pub(super) async fn suffix_values(
        &self,
        record_id: Uuid,
        paths: HashSet<String>,
        context: &SearchContext,
    ) -> Result<Map<String, Value>, RepositoryError> {
        if paths.is_empty() {
            return Ok(Map::new());
        }
        let paths = paths.into_iter().map(|path| (path, None)).collect();
        let mut values = self.path_values(&[record_id], &paths, context).await?;
        Ok(values
            .remove(&record_id)
            .map(first_values)
            .unwrap_or_default())
    }

    /// The suffix values a new or edited record of a blueprint revision
    /// would show once its `relationship` links to `target`, in `context_id`
    /// (the default context when `None`): the values of the suffix paths of
    /// its layouts and table columns that start with `relationship`, keyed by
    /// path. The record form and incoming relationship table rows show them
    /// before they save. Nothing is returned when the reader may not read
    /// `target`.
    pub async fn preview_suffixes_from(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        context_id: Option<Uuid>,
        relationship: &str,
        target: Uuid,
    ) -> Result<Map<String, Value>, RepositoryError> {
        let Some(views) = self.revision_views(blueprint_id, blueprint_version).await? else {
            return Ok(Map::new());
        };
        let prefix = format!("{relationship}{FIELD_PATH_SEPARATOR}");
        // Each path continues from `target`, past its first hop.
        let paths: HashMap<String, Option<ValueType>> = view_suffix_paths(&views)
            .iter()
            .filter_map(|path| path.strip_prefix(&prefix))
            .map(|rest| (rest.to_owned(), None))
            .collect();
        if paths.is_empty() {
            return Ok(Map::new());
        }
        let readable = self.actor_readable_record_ids(&[target]).await?;
        if !Self::actor_may_read(&readable, &target) {
            return Ok(Map::new());
        }
        let tree = match self.cached_context_tree().await? {
            Some(tree) => tree,
            None => {
                let mut connection = self.pool.acquire().await?;
                std::sync::Arc::new(ContextTree::load(&mut connection, self.workspace_id.0).await?)
            }
        };
        let context_id = match context_id {
            Some(context_id) => {
                tree.get(context_id)
                    .ok_or(RepositoryError::InvalidContext)?
                    .id
            }
            None => tree.default_context()?.id,
        };
        let context = SearchContext::in_tree(&tree, context_id)?;
        let mut values = self.path_values(&[target], &paths, &context).await?;
        Ok(values
            .remove(&target)
            .map(first_values)
            .unwrap_or_default()
            .into_iter()
            .map(|(rest, value)| (format!("{prefix}{rest}"), value))
            .collect())
    }

    /// The `views` of a blueprint revision, from the revision cache when a
    /// read has filled it.
    pub(super) async fn revision_views(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Option<Value>, RepositoryError> {
        if let Some(revision) = self.cached_published_revision(blueprint_id, version).await {
            return Ok(Some(revision.0.views.clone()));
        }
        Ok(sqlx::query_scalar(
            r#"SELECT views FROM blueprints
               WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL"#,
        )
        .bind(blueprint_id)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_suffix_paths_of_layout_fields_only() {
        let views = json!({
            "detail": {"type": "stack", "children": [
                {"type": "field", "field": "quantity", "suffix": ["conversion.unit.code", "item.base_unit.code"]},
                {"type": "tabs", "tabs": [{"label": "More", "children": [
                    {"type": "field", "field": "weight", "suffix": ["weight_unit"]},
                    {"type": "field", "field": "note"}
                ]}]}
            ]},
            "table": {"type": "table", "columns": [{"field": "price", "suffix": ["currency"]}]}
        });
        assert_eq!(
            layout_suffix_paths(&views),
            HashSet::from([
                "conversion.unit.code".to_owned(),
                "item.base_unit.code".to_owned(),
                "weight_unit".to_owned(),
            ])
        );
        assert!(layout_suffix_paths(&json!({})).is_empty());
    }

    #[test]
    fn view_suffix_paths_add_the_table_columns() {
        let views = json!({
            "detail": {"type": "stack", "children": [
                {"type": "field", "field": "quantity", "suffix": ["conversion.unit.code"]}
            ]},
            "table": {"type": "table", "columns": [
                {"field": "number"},
                {"field": "quantity", "suffix": ["conversion.unit.code", "item.base_unit.code"]},
                {"field": "price", "suffix": ["currency"]}
            ]}
        });
        assert_eq!(
            view_suffix_paths(&views),
            HashSet::from([
                "conversion.unit.code".to_owned(),
                "item.base_unit.code".to_owned(),
                "currency".to_owned(),
            ])
        );
        assert!(view_suffix_paths(&json!({"table": {"type": "table"}})).is_empty());
    }
}

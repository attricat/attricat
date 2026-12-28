//! Finding the records a relationship cell names, by label or unique key,
//! and naming a record the same way in an export.

use std::collections::{BTreeMap, HashMap, HashSet};

use attricat_domain::model::{CSV_MULTI_VALUE_SEPARATOR, RelationshipMatch};
use attricat_domain::permissions::Permission;
use attricat_domain::value_type::ValueType;
use attricat_validation::unique_key::normalize_key_component;
use serde_json::Value;
use uuid::Uuid;

use super::cells::parse_scalar;
use super::mapping::ImportAttribute;
use crate::repository::structural_constraints::{
    EnforcedUniqueKey, enforced_unique_keys, key_hash,
};
use crate::repository::{AttricatRepository, AuthorizationActor, RepositoryError};

/// Records a label lookup reads at most. Keys look up only the values a
/// file holds, so they have no such limit.
pub const MAX_LABEL_LOOKUP_RECORDS: i64 = 50_000;
/// Records whose labels one query reads.
const LABEL_PAGE: usize = 1000;

/// A blueprint a relationship links to, and the key its records are named
/// by: the first unique key of one attribute that is not a relationship.
#[derive(Clone, Debug)]
pub struct TargetFamily {
    pub id: Uuid,
    pub key: Option<(EnforcedUniqueKey, ValueType)>,
}

/// How a relationship's targets are found.
#[derive(Clone, Debug)]
pub struct TargetSet {
    pub families: Vec<TargetFamily>,
}

impl TargetSet {
    /// Keys name targets when every target blueprint has one; otherwise
    /// labels do.
    pub fn default_match(&self) -> RelationshipMatch {
        if !self.families.is_empty() && self.families.iter().all(|family| family.key.is_some()) {
            RelationshipMatch::Key
        } else {
            RelationshipMatch::Label
        }
    }
}

/// Text compared as unique keys compare text: trimmed, with every run of
/// whitespace as one space, and in lowercase.
pub fn label_key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Labels of the target records, read once per import.
pub struct LabelIndex {
    by_label: HashMap<String, Vec<Uuid>>,
}

impl LabelIndex {
    pub fn find(&self, text: &str) -> &[Uuid] {
        self.by_label
            .get(&label_key(text))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

/// Why targets cannot be looked up.
pub enum LookupFailure {
    TooManyTargets,
    Repository(RepositoryError),
}

impl From<RepositoryError> for LookupFailure {
    fn from(error: RepositoryError) -> Self {
        Self::Repository(error)
    }
}

impl AttricatRepository {
    /// The target blueprints of each relationship among `attributes`, by
    /// attribute code.
    pub(in crate::repository) async fn relationship_targets(
        &self,
        attributes: &[ImportAttribute],
    ) -> Result<HashMap<String, TargetSet>, RepositoryError> {
        let mut families: HashMap<Option<String>, Vec<TargetFamily>> = HashMap::new();
        let mut targets = HashMap::new();
        for attribute in attributes
            .iter()
            .filter(|attribute| attribute.is_relationship())
        {
            let mut set = Vec::new();
            let codes: Vec<Option<String>> = if attribute.target_codes.is_empty() {
                vec![None]
            } else {
                attribute.target_codes.iter().cloned().map(Some).collect()
            };
            for code in codes {
                if !families.contains_key(&code) {
                    let loaded = self.target_families(code.as_deref()).await?;
                    families.insert(code.clone(), loaded);
                }
                set.extend(families[&code].iter().cloned());
            }
            targets.insert(attribute.code.clone(), TargetSet { families: set });
        }
        Ok(targets)
    }

    /// The published blueprint family `code`, or every record blueprint
    /// family when `code` is `None`, with its naming key.
    async fn target_families(
        &self,
        code: Option<&str>,
    ) -> Result<Vec<TargetFamily>, RepositoryError> {
        let codes: Vec<String> = match code {
            Some(code) => vec![code.to_owned()],
            None => sqlx::query_scalar(
                "SELECT DISTINCT code FROM blueprints WHERE workspace_id = $1 AND status = 'published' AND kind = 'record' AND deleted_at IS NULL ORDER BY code",
            )
            .bind(self.workspace_id.0)
            .fetch_all(&self.pool)
            .await?,
        };
        let mut families = Vec::new();
        for code in codes {
            let Some(blueprint) = self.get_blueprint_by_code(&code).await? else {
                continue;
            };
            // Take a connection only for this read: holding one while the
            // blueprint read above waits for another can exhaust the pool
            // when enough requests do the same.
            let keys = enforced_unique_keys(
                &mut *self.pool.acquire().await?,
                self.workspace_id.0,
                blueprint.blueprint.id,
            )
            .await?;
            let key = keys.into_iter().find_map(|key| {
                let [code] = key.attributes.as_slice() else {
                    return None;
                };
                let value_type = blueprint
                    .attributes
                    .iter()
                    .find(|attribute| &attribute.code == code)?
                    .value_type;
                (value_type.is_scalar()).then_some((key, value_type))
            });
            families.push(TargetFamily {
                id: blueprint.blueprint.id,
                key,
            });
        }
        Ok(families)
    }

    /// Every target record's label in the default context.
    pub(in crate::repository) async fn label_index(
        &self,
        targets: &TargetSet,
    ) -> Result<LabelIndex, LookupFailure> {
        let family_ids: Vec<Uuid> = targets.families.iter().map(|family| family.id).collect();
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM records WHERE workspace_id = $1 AND blueprint_id = ANY($2) AND deleted_at IS NULL ORDER BY id LIMIT $3",
        )
        .bind(self.workspace_id.0)
        .bind(&family_ids)
        .bind(MAX_LABEL_LOOKUP_RECORDS + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(RepositoryError::from)?;
        if ids.len() as i64 > MAX_LABEL_LOOKUP_RECORDS {
            return Err(LookupFailure::TooManyTargets);
        }
        let mut by_label: HashMap<String, Vec<Uuid>> = HashMap::new();
        for page in ids.chunks(LABEL_PAGE) {
            for label in self.record_labels(page).await? {
                if let Some(text) = default_label(&label.display) {
                    by_label.entry(label_key(text)).or_default().push(label.id);
                }
            }
        }
        Ok(LabelIndex { by_label })
    }

    /// The records each text names by key, for the texts given.
    pub(in crate::repository) async fn find_by_key(
        &self,
        targets: &TargetSet,
        texts: &[&str],
        default_context_id: Uuid,
    ) -> Result<HashMap<String, Vec<Uuid>>, RepositoryError> {
        let mut found: HashMap<String, Vec<Uuid>> = HashMap::new();
        for family in &targets.families {
            let Some((key, value_type)) = &family.key else {
                continue;
            };
            let mut by_hash: HashMap<String, Vec<&str>> = HashMap::new();
            for text in texts {
                let Ok(value) = parse_scalar(*value_type, &[], text) else {
                    continue;
                };
                let Some(component) =
                    normalize_key_component(*value_type, &value, key.case_sensitive)
                else {
                    continue;
                };
                by_hash
                    .entry(key_hash(&Value::Array(vec![component])))
                    .or_default()
                    .push(text);
            }
            if by_hash.is_empty() {
                continue;
            }
            let hashes: Vec<&String> = by_hash.keys().collect();
            let rows = sqlx::query_as::<_, (String, Uuid)>(
                r#"SELECT k.key_hash, k.record_id FROM record_unique_key_values k
                   JOIN records e ON e.id = k.record_id AND e.workspace_id = k.workspace_id
                   WHERE k.workspace_id = $1 AND k.blueprint_id = $2 AND k.key_code = $3
                     AND k.context_id = $4 AND k.key_hash = ANY($5) AND e.deleted_at IS NULL"#,
            )
            .bind(self.workspace_id.0)
            .bind(family.id)
            .bind(&key.code)
            .bind(default_context_id)
            .bind(&hashes)
            .fetch_all(&self.pool)
            .await?;
            for (hash, record_id) in rows {
                for text in by_hash.get(&hash).into_iter().flatten() {
                    found.entry((*text).to_owned()).or_default().push(record_id);
                }
            }
        }
        Ok(found)
    }

    /// The records among `ids` that `actor` may read.
    pub(in crate::repository) async fn readable_records(
        &self,
        actor: AuthorizationActor,
        ids: &[Uuid],
    ) -> Result<HashSet<Uuid>, RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        Self::principal_record_ids_on(
            &mut connection,
            actor,
            self.workspace_id.0,
            Permission::RecordsRead,
            ids,
        )
        .await
    }

    /// How an export names each target: by its family's key value when
    /// `matching` is by key and the record has one, else by its label.
    pub(in crate::repository) async fn target_names(
        &self,
        targets: &TargetSet,
        matching: attricat_domain::model::RelationshipMatch,
        ids: &[Uuid],
        default_context_id: Uuid,
    ) -> Result<HashMap<Uuid, String>, RepositoryError> {
        let mut names = HashMap::new();
        if matching == RelationshipMatch::Key {
            let mut connection = self.pool.acquire().await?;
            let mut codes = BTreeMap::new();
            for family in &targets.families {
                if let Some((key, value_type)) = &family.key {
                    codes.insert(family.id, (key.attributes[0].clone(), *value_type));
                }
            }
            let key_attributes: Vec<String> = codes
                .values()
                .map(|(code, _): &(String, ValueType)| code.clone())
                .collect();
            for page in ids.chunks(LABEL_PAGE) {
                let records = crate::repository::record_values::load_records(
                    &mut connection,
                    self.workspace_id.0,
                    crate::repository::record_values::Selection::Records(page),
                    Some(&key_attributes),
                    crate::repository::record_values::RecordState::After,
                )
                .await?;
                for record in records.values() {
                    let Some((code, value_type)) = codes.get(&record.blueprint_id) else {
                        continue;
                    };
                    if let Some(direct) = record
                        .attributes
                        .get(code)
                        .and_then(|attribute| attribute.by_context.get(&default_context_id))
                    {
                        let text = super::cells::format_scalar(
                            *value_type,
                            &direct.value,
                            direct.exact.as_deref(),
                        );
                        if !text.is_empty() {
                            names.insert(record.id, one_line(&text));
                        }
                    }
                }
            }
        }
        let unnamed: Vec<Uuid> = ids
            .iter()
            .copied()
            .filter(|id| !names.contains_key(id))
            .collect();
        for page in unnamed.chunks(LABEL_PAGE) {
            for label in self.record_labels(page).await? {
                if let Some(text) = default_label(&label.display) {
                    names.insert(label.id, super::csv_text::protect_text(&one_line(text)));
                }
            }
        }
        Ok(names)
    }
}

/// A target's name on one line, since a cell lists one target per line.
/// Lookups compare a line break and a space alike, so it still names the
/// same record.
fn one_line(text: &str) -> String {
    text.replace(['\r', CSV_MULTI_VALUE_SEPARATOR], " ")
}

fn default_label(display: &Value) -> Option<&str> {
    display
        .get(attricat_domain::constants::DEFAULT_CONTEXT_CODE)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_compare_like_case_insensitive_keys() {
        assert_eq!(label_key("  Acme   Tools "), "acme tools");
        assert_eq!(label_key("ŁÓDŹ"), "łódź");
        let name = "Acme\r\nTools";
        assert!(!one_line(name).contains(CSV_MULTI_VALUE_SEPARATOR));
        assert_eq!(label_key(&one_line(name)), label_key(name));
    }
}

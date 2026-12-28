//! What an extension's blueprint run may do with its blueprint's records:
//! read the shape an import fills, find link targets by name, and create or
//! update records many at a time.
//!
//! Every call acts as the person who started the run. Rows go through the
//! ordinary record batch path, so they get exactly the validation, rules and
//! limits of any other write.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attricat_domain::canonical_json::canonical_json_sha256;
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::model::{
    BlueprintWithAttributes, MAX_RECORD_BATCH_OPERATIONS, MAX_RECORD_BATCH_VALUES,
    NewAttributeValue, RecordBatchOperation, RecordBatchOperationResult, RelationshipMatch,
    RelationshipTargets, SearchBlueprint,
};
use attricat_domain::permissions::Permission;
use attricat_validation::unique_key::normalize_key_component;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::extension_attricat_data::{
    MAX_EXTENSION_BATCH_KEY_BYTES, MAX_EXTENSION_INTENT_KEY_BYTES,
};
use super::record_imports::csv_text::unprotect_text;
use super::record_imports::targets::{LookupFailure, MAX_LABEL_LOOKUP_RECORDS};
use super::record_imports::{ImportTarget, context_id};
use super::record_values::{RecordState, RecordValues, Selection, load_records};
use super::structural_constraints::{EnforcedUniqueKey, key_hash};
use super::{
    AttricatRepository, ExtensionAttricatIntentStatus, InteractiveRunScope, RepositoryError,
};
use crate::extensions::InteractiveScope;

/// Texts one lookup may resolve.
pub const MAX_BLUEPRINT_RECORD_LOOKUP_TEXTS: usize = 500;
/// Records one page of a search run may hold.
pub const MAX_BLUEPRINT_RECORD_PAGE: u32 = 200;
/// Leaves headroom below the 1 MiB host answer bound for the page envelope.
const RECORD_PAGE_BUDGET_BYTES: usize = 960 * 1024;
/// How many times a write runs again after losing a deadlock.
const MAX_WRITE_ATTEMPTS: u32 = 3;

/// What an import may fill in a blueprint revision.
#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordShape {
    pub blueprint_id: Uuid,
    pub blueprint_code: String,
    pub blueprint_version: i64,
    pub attributes: Vec<BlueprintRecordAttribute>,
    /// Context codes, the default context first.
    pub contexts: Vec<String>,
    pub unique_keys: Vec<BlueprintRecordKey>,
    /// How many records a search run holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_count: Option<i64>,
    /// The contexts other than the default that hold values of a search
    /// run's records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_contexts: Option<Vec<BlueprintRecordContexts>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordContexts {
    pub attribute_code: String,
    pub context_codes: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordPageRequest {
    #[serde(default)]
    pub cursor: String,
    pub limit: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordPage {
    pub records: Vec<BlueprintRecordData>,
    pub skipped: usize,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordData {
    pub record_id: Uuid,
    pub values: Vec<BlueprintRecordDataValue>,
    pub links: Vec<BlueprintRecordDataLinks>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordDataValue {
    pub attribute_code: String,
    pub context_code: String,
    pub value: Value,
    /// A number's exact decimal text, which JSON readers may round.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordDataLinks {
    pub attribute_code: String,
    pub context_code: String,
    /// The linked records' names, sorted, without those the person cannot read.
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordAttribute {
    pub code: String,
    /// The attribute's name as written and in every workspace language.
    pub names: Vec<String>,
    pub value_type: String,
    /// Whether contexts other than the default can hold values of their own.
    pub contextual: bool,
    pub choices: Vec<BlueprintRecordChoice>,
    /// How a relationship's targets can be named, the preferred way first;
    /// empty for other attributes.
    pub matches: Vec<RelationshipMatch>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordChoice {
    pub code: String,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordKey {
    pub code: String,
    pub attributes: Vec<String>,
    pub case_sensitive: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordLookup {
    pub attribute_code: String,
    #[serde(rename = "match")]
    pub matching: RelationshipMatch,
    pub texts: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordMatches {
    pub matches: Vec<BlueprintRecordMatch>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BlueprintRecordMatch {
    pub text: String,
    pub record_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordWrite {
    pub batch_key: String,
    #[serde(default)]
    pub dry_run: bool,
    /// The unique key whose match a row updates; without one every row
    /// creates a record.
    #[serde(default)]
    pub update_key: Option<String>,
    pub rows: Vec<BlueprintRecordRow>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordRow {
    pub key: String,
    #[serde(default)]
    pub values: Vec<BlueprintRecordValue>,
    #[serde(default)]
    pub links: Vec<BlueprintRecordLinks>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordValue {
    pub attribute_code: String,
    #[serde(default)]
    pub context_code: Option<String>,
    pub value: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRecordLinks {
    pub attribute_code: String,
    #[serde(default)]
    pub context_code: Option<String>,
    pub record_ids: Vec<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintRecordEffect {
    Create,
    Update,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlueprintRecordOutcome {
    pub key: String,
    pub status: ExtensionAttricatIntentStatus,
    /// What the row did or, in a dry run, would do.
    pub effect: Option<BlueprintRecordEffect>,
    pub record_id: Option<Uuid>,
    pub error: Option<BlueprintRecordError>,
}

/// Why a row was rejected, in the codes API errors use.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlueprintRecordError {
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
}

impl BlueprintRecordOutcome {
    fn rejected(key: String, error: &RepositoryError) -> Self {
        let described = error.describe();
        Self {
            key,
            status: ExtensionAttricatIntentStatus::Rejected,
            effect: None,
            record_id: None,
            error: Some(BlueprintRecordError {
                code: described.code.as_str().to_owned(),
                message: described.message,
                details: described.details,
            }),
        }
    }
}

/// A row ready for the batch path.
struct PlannedRow {
    key: String,
    input_hash: String,
    effect: BlueprintRecordEffect,
    operation: RecordBatchOperation,
}

/// A row's values before it is known whether it creates or updates.
struct RowValues {
    key: String,
    input_hash: String,
    scalars: Vec<NewAttributeValue>,
    relationships: Vec<RelationshipTargets>,
    key_hash: Option<String>,
}

fn invalid(message: impl Into<String>) -> RepositoryError {
    RepositoryError::InvalidExtension(message.into())
}

impl AttricatRepository {
    async fn blueprint_run_target(
        &self,
        scope: &InteractiveRunScope,
    ) -> Result<ImportTarget, RepositoryError> {
        let blueprint: BlueprintWithAttributes = self
            .get_blueprint_revision(scope.blueprint_id, scope.blueprint_version)
            .await?
            .ok_or(RepositoryError::NotFound("blueprint"))?;
        self.import_target_of(blueprint).await
    }

    /// What an import into the run's blueprint revision may fill.
    pub async fn blueprint_record_shape(
        &self,
        scope: &InteractiveRunScope,
        run_id: Uuid,
    ) -> Result<BlueprintRecordShape, RepositoryError> {
        let target = self.blueprint_run_target(scope).await?;
        let relationships = self.relationship_targets(&target.attributes).await?;
        let mut contexts = target.context_codes();
        contexts.sort_by_key(|code| code.as_str() != DEFAULT_CONTEXT_CODE);
        let (record_count, used_contexts) = if scope.scope == InteractiveScope::Search {
            let (count, used) = self.search_run_contents(run_id, &target).await?;
            (Some(count), Some(used))
        } else {
            (None, None)
        };
        Ok(BlueprintRecordShape {
            record_count,
            used_contexts,
            blueprint_id: scope.blueprint_id,
            blueprint_code: target.blueprint.blueprint.code.clone(),
            blueprint_version: scope.blueprint_version,
            attributes: target
                .attributes
                .iter()
                .map(|attribute| BlueprintRecordAttribute {
                    code: attribute.code.clone(),
                    names: attribute.names.clone(),
                    value_type: attribute.value_type.as_str().to_owned(),
                    contextual: attribute.contextual,
                    choices: attribute
                        .choices
                        .iter()
                        .map(|(code, labels)| BlueprintRecordChoice {
                            code: code.clone(),
                            labels: labels.clone(),
                        })
                        .collect(),
                    matches: match relationships.get(&attribute.code) {
                        Some(set) if set.default_match() == RelationshipMatch::Key => {
                            vec![RelationshipMatch::Key, RelationshipMatch::Label]
                        }
                        _ if attribute.is_relationship() => vec![RelationshipMatch::Label],
                        _ => Vec::new(),
                    },
                })
                .collect(),
            contexts,
            unique_keys: target
                .unique_keys
                .iter()
                .filter(|key| {
                    key.attributes.iter().all(|code| {
                        target
                            .attributes
                            .iter()
                            .any(|attribute| &attribute.code == code)
                    })
                })
                .map(|key| BlueprintRecordKey {
                    code: key.code.clone(),
                    attributes: key.attributes.clone(),
                    case_sensitive: key.case_sensitive,
                })
                .collect(),
        })
    }

    /// How many records a search run holds, and which contexts have values of
    /// their own among them.
    async fn search_run_contents(
        &self,
        run_id: Uuid,
        target: &ImportTarget,
    ) -> Result<(i64, Vec<BlueprintRecordContexts>), RepositoryError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM extension_operation_run_records WHERE operation_run_id = $1 AND workspace_id = $2",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_one(&self.pool)
        .await?;
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            r#"SELECT DISTINCT a.code, v.context_id
               FROM extension_operation_run_records m
               JOIN attribute_values v ON v.record_id = m.record_id AND v.workspace_id = m.workspace_id AND v.active
               JOIN attributes a ON a.id = v.attribute_id AND a.workspace_id = v.workspace_id
               WHERE m.operation_run_id = $1 AND m.workspace_id = $2 AND v.context_id <> $3"#,
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .bind(context_id(&target.contexts, None)?)
        .fetch_all(&self.pool)
        .await?;
        let mut used: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (attribute, context) in rows {
            used.entry(attribute)
                .or_default()
                .insert(target.contexts.code(context));
        }
        Ok((
            count,
            target
                .attributes
                .iter()
                .filter(|attribute| attribute.contextual)
                .filter_map(|attribute| {
                    used.remove(&attribute.code)
                        .map(|contexts| BlueprintRecordContexts {
                            attribute_code: attribute.code.clone(),
                            context_codes: contexts.into_iter().collect(),
                        })
                })
                .collect(),
        ))
    }

    /// One page of a search run's records with each context's own values,
    /// leaving out those deleted or no longer readable since the run started.
    pub async fn blueprint_record_page(
        &self,
        scope: &InteractiveRunScope,
        run_id: Uuid,
        request: &BlueprintRecordPageRequest,
    ) -> Result<BlueprintRecordPage, RepositoryError> {
        if request.limit == 0 || request.limit > MAX_BLUEPRINT_RECORD_PAGE {
            return Err(invalid(format!(
                "a record page takes 1-{MAX_BLUEPRINT_RECORD_PAGE} records"
            )));
        }
        let start: i32 = if request.cursor.is_empty() {
            0
        } else {
            request
                .cursor
                .parse()
                .ok()
                .filter(|start| *start >= 0)
                .ok_or_else(|| invalid("record page cursor is invalid"))?
        };
        let members: Vec<(i32, Uuid)> = sqlx::query_as(
            "SELECT position, record_id FROM extension_operation_run_records WHERE operation_run_id = $1 AND workspace_id = $2 AND position >= $3 ORDER BY position LIMIT $4",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .bind(start)
        .bind(i64::from(request.limit) + 1)
        .fetch_all(&self.pool)
        .await?;
        let limit = request.limit as usize;
        let mut next = members.get(limit).map(|(position, _)| *position);
        let page = &members[..members.len().min(limit)];
        let ids: Vec<Uuid> = page.iter().map(|(_, id)| *id).collect();
        let readable = self.readable_records(scope.actor, &ids).await?;
        let ids: Vec<Uuid> = ids.into_iter().filter(|id| readable.contains(id)).collect();

        let target = self.blueprint_run_target(scope).await?;
        let default_context_id = context_id(&target.contexts, None)?;
        let codes: Vec<String> = target
            .attributes
            .iter()
            .map(|attribute| attribute.code.clone())
            .collect();
        let mut connection = self.pool.acquire().await?;
        let records = load_records(
            &mut connection,
            self.workspace_id.0,
            Selection::Records(&ids),
            Some(&codes),
            RecordState::After,
        )
        .await?;
        drop(connection);
        let names = self
            .linked_record_names(scope, &target, records.values(), default_context_id)
            .await?;

        let mut answer = BlueprintRecordPage {
            records: Vec::new(),
            skipped: 0,
            next_cursor: None,
        };
        let mut bytes = 0;
        for (position, record_id) in page {
            let Some(record) = records
                .get(record_id)
                .filter(|record| record.blueprint_id == scope.blueprint_id)
            else {
                answer.skipped += 1;
                continue;
            };
            let data = record_data(record, &target, &names);
            let size = serde_json::to_vec(&data).map_or(usize::MAX, |data| data.len());
            if size > RECORD_PAGE_BUDGET_BYTES {
                answer.skipped += 1;
                continue;
            }
            if bytes + size > RECORD_PAGE_BUDGET_BYTES {
                next = Some(*position);
                break;
            }
            bytes += size;
            answer.records.push(data);
        }
        answer.next_cursor = next.map(|position| position.to_string());
        Ok(answer)
    }

    /// The names of the records linked by `records`, by attribute.
    async fn linked_record_names(
        &self,
        scope: &InteractiveRunScope,
        target: &ImportTarget,
        records: impl Iterator<Item = &RecordValues> + Clone,
        default_context_id: Uuid,
    ) -> Result<HashMap<String, HashMap<Uuid, String>>, RepositoryError> {
        let relationships = self.relationship_targets(&target.attributes).await?;
        let mut names = HashMap::new();
        for (code, set) in &relationships {
            let mut ids: Vec<Uuid> = records
                .clone()
                .filter_map(|record| record.attributes.get(code))
                .flat_map(|values| values.by_context.values())
                .flat_map(|direct| linked_ids(&direct.value))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            let readable = self.readable_records(scope.actor, &ids).await?;
            ids.retain(|id| readable.contains(id));
            let named = self
                .target_names(set, set.default_match(), &ids, default_context_id)
                .await?
                .into_iter()
                .map(|(id, name)| (id, unprotect_text(&name).to_owned()))
                .collect();
            names.insert(code.clone(), named);
        }
        Ok(names)
    }

    /// The records each text names in a relationship attribute, keeping only
    /// those the run's initiator may read.
    pub async fn resolve_blueprint_records(
        &self,
        scope: &InteractiveRunScope,
        lookup: BlueprintRecordLookup,
    ) -> Result<BlueprintRecordMatches, RepositoryError> {
        if lookup.texts.is_empty() || lookup.texts.len() > MAX_BLUEPRINT_RECORD_LOOKUP_TEXTS {
            return Err(invalid(format!(
                "a lookup takes 1-{MAX_BLUEPRINT_RECORD_LOOKUP_TEXTS} texts"
            )));
        }
        let target = self.blueprint_run_target(scope).await?;
        let mut relationships = self.relationship_targets(&target.attributes).await?;
        let targets = relationships
            .remove(&lookup.attribute_code)
            .ok_or_else(|| {
                invalid(format!(
                    "'{}' is not a relationship an import can fill",
                    lookup.attribute_code
                ))
            })?;
        let mut found: HashMap<String, Vec<Uuid>> = match lookup.matching {
            RelationshipMatch::Key => {
                let texts: Vec<&str> = lookup.texts.iter().map(String::as_str).collect();
                let default_context_id = context_id(&target.contexts, None)?;
                self.find_by_key(&targets, &texts, default_context_id)
                    .await?
            }
            RelationshipMatch::Label => {
                let index = self
                    .label_index(&targets)
                    .await
                    .map_err(|failure| match failure {
                        LookupFailure::TooManyTargets => invalid(format!(
                            "'{}' links to more than {MAX_LABEL_LOOKUP_RECORDS} records; match them by key instead",
                            lookup.attribute_code
                        )),
                        LookupFailure::Repository(error) => error,
                    })?;
                lookup
                    .texts
                    .iter()
                    .map(|text| (text.clone(), index.find(text).to_vec()))
                    .collect()
            }
        };
        let mut ids: Vec<Uuid> = found.values().flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let readable = self.readable_records(scope.actor, &ids).await?;
        for records in found.values_mut() {
            records.retain(|id| readable.contains(id));
            records.sort_unstable();
            records.dedup();
        }
        Ok(BlueprintRecordMatches {
            matches: lookup
                .texts
                .into_iter()
                .map(|text| BlueprintRecordMatch {
                    record_ids: found.get(&text).cloned().unwrap_or_default(),
                    text,
                })
                .collect(),
        })
    }

    /// Creates or updates the rows' records in one transaction, or checks
    /// them without writing. `self` must be the run's repository from
    /// [`Self::for_interactive_run`].
    pub async fn write_blueprint_records(
        &self,
        scope: &InteractiveRunScope,
        write: BlueprintRecordWrite,
    ) -> Result<Vec<BlueprintRecordOutcome>, RepositoryError> {
        check_write(&write)?;
        let mut attempts = 0;
        loop {
            attempts += 1;
            match self.write_blueprint_records_once(scope, &write).await {
                Err(error) if error.is_deadlock() && attempts < MAX_WRITE_ATTEMPTS => {
                    tracing::warn!(attempts, "blueprint record write lost a deadlock; retrying");
                }
                result => return result,
            }
        }
    }

    async fn write_blueprint_records_once(
        &self,
        scope: &InteractiveRunScope,
        write: &BlueprintRecordWrite,
    ) -> Result<Vec<BlueprintRecordOutcome>, RepositoryError> {
        let extension_id = self
            .extension_id
            .as_deref()
            .ok_or_else(|| invalid("a record write requires extension provenance"))?;
        let order: Vec<String> = write.rows.iter().map(|row| row.key.clone()).collect();
        let mut outcomes: HashMap<String, BlueprintRecordOutcome> = HashMap::new();

        // Rows an earlier attempt of this batch committed are only reported.
        let mut applied: HashMap<String, (String, Value)> = HashMap::new();
        if !write.dry_run {
            let rows: Vec<(String, String, Value)> = sqlx::query_as(
                "SELECT intent_key, input_hash, outcome FROM extension_attricat_batch_intents WHERE workspace_id = $1 AND extension_id = $2 AND batch_key = $3 AND intent_key = ANY($4)",
            )
            .bind(self.workspace_id.0)
            .bind(extension_id)
            .bind(&write.batch_key)
            .bind(&order)
            .fetch_all(&self.pool)
            .await?;
            applied.extend(
                rows.into_iter()
                    .map(|(key, hash, outcome)| (key, (hash, outcome))),
            );
        }

        let target = self.blueprint_run_target(scope).await?;
        let update_key = write
            .update_key
            .as_ref()
            .map(|code| {
                target
                    .unique_keys
                    .iter()
                    .find(|key| &key.code == code)
                    .ok_or_else(|| invalid(format!("the blueprint has no unique key '{code}'")))
            })
            .transpose()?;
        let linked: Vec<Uuid> = write
            .rows
            .iter()
            .flat_map(|row| &row.links)
            .flat_map(|links| links.record_ids.iter().copied())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let readable = self.readable_records(scope.actor, &linked).await?;

        let mut pending = Vec::new();
        for row in &write.rows {
            let input_hash = canonical_json_sha256(&json!({
                "row": row,
                "update_key": write.update_key,
            }))
            .expect("a record row serializes");
            if let Some((stored_hash, stored)) = applied.remove(&row.key) {
                if stored_hash != input_hash {
                    return Err(invalid("row key was reused with different input"));
                }
                let mut outcome: BlueprintRecordOutcome = serde_json::from_value(stored)
                    .map_err(|_| invalid("stored row outcome is invalid"))?;
                outcome.status = ExtensionAttricatIntentStatus::AlreadyApplied;
                outcomes.insert(row.key.clone(), outcome);
                continue;
            }
            match row_values(row, input_hash, &target, update_key, &readable) {
                Ok(values) => pending.push(values),
                Err(error) => {
                    outcomes.insert(
                        row.key.clone(),
                        BlueprintRecordOutcome::rejected(row.key.clone(), &error),
                    );
                }
            }
        }
        let matches = match update_key {
            Some(key) => self.match_unique_key(scope, &target, key, &pending).await?,
            None => HashMap::new(),
        };
        let planned: Vec<PlannedRow> = pending
            .into_iter()
            .map(|row| plan_row(row, &matches, &target, scope.blueprint_version))
            .collect();

        if !planned.is_empty() {
            let operations: Vec<RecordBatchOperation> =
                planned.iter().map(|row| row.operation.clone()).collect();
            // Only a workspace grant covers an ID that does not exist yet, so
            // checking a new one requires it of a write that creates.
            let mut written: Vec<Uuid> = operations
                .iter()
                .filter_map(RecordBatchOperation::record_id)
                .collect();
            if planned
                .iter()
                .any(|row| row.effect == BlueprintRecordEffect::Create)
            {
                written.push(Uuid::new_v4());
            }
            let mut connection = self.pool.acquire().await?;
            self.ensure_principal_may(
                &mut connection,
                scope.actor,
                Permission::RecordsWrite,
                &written,
            )
            .await?;
            drop(connection);
            let batch = self.with_batch_memo();
            let (mut transaction, revisions) = batch.begin_record_batch(&operations).await?;
            let result = batch
                .apply_record_batch_operations_leniently(&mut transaction, operations, revisions)
                .await?;
            for (row, applied) in planned.into_iter().zip(result.results) {
                let outcome = match applied {
                    Ok(applied) => BlueprintRecordOutcome {
                        key: row.key.clone(),
                        status: if write.dry_run {
                            ExtensionAttricatIntentStatus::Validated
                        } else {
                            ExtensionAttricatIntentStatus::Applied
                        },
                        effect: Some(row.effect),
                        // A dry run's new record never exists.
                        record_id: (!write.dry_run || row.effect == BlueprintRecordEffect::Update)
                            .then(|| written_record_id(&applied)),
                        error: None,
                    },
                    Err(error) => BlueprintRecordOutcome::rejected(row.key.clone(), &error),
                };
                if outcome.status == ExtensionAttricatIntentStatus::Applied {
                    sqlx::query(
                        "INSERT INTO extension_attricat_batch_intents (workspace_id, extension_id, batch_key, intent_key, input_hash, outcome) VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(self.workspace_id.0)
                    .bind(extension_id)
                    .bind(&write.batch_key)
                    .bind(&row.key)
                    .bind(&row.input_hash)
                    .bind(serde_json::to_value(&outcome).expect("a row outcome serializes"))
                    .execute(&mut *transaction)
                    .await?;
                }
                outcomes.insert(row.key, outcome);
            }
            if write.dry_run {
                transaction.rollback().await?;
            } else {
                self.ensure_task_fence(&mut transaction).await?;
                transaction.commit().await?;
                for repository in &result.committed {
                    repository.count_committed_record_mutations();
                }
            }
        }
        Ok(order
            .iter()
            .filter_map(|key| outcomes.remove(key))
            .collect())
    }

    /// The live record each row's key names, with its last change.
    async fn match_unique_key(
        &self,
        scope: &InteractiveRunScope,
        target: &ImportTarget,
        key: &EnforcedUniqueKey,
        rows: &[RowValues],
    ) -> Result<HashMap<String, (Uuid, DateTime<Utc>)>, RepositoryError> {
        let hashes: Vec<&String> = rows
            .iter()
            .filter_map(|row| row.key_hash.as_ref())
            .collect();
        if hashes.is_empty() {
            return Ok(HashMap::new());
        }
        let found = sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
            r#"SELECT k.key_hash, e.id, e.updated_at FROM record_unique_key_values k
               JOIN records e ON e.id = k.record_id AND e.workspace_id = k.workspace_id
               WHERE k.workspace_id = $1 AND k.blueprint_id = $2 AND k.key_code = $3
                 AND k.context_id = $4 AND k.key_hash = ANY($5) AND e.deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(scope.blueprint_id)
        .bind(&key.code)
        .bind(context_id(&target.contexts, None)?)
        .bind(&hashes)
        .fetch_all(&self.pool)
        .await?;
        Ok(found
            .into_iter()
            .map(|(hash, id, updated_at)| (hash, (id, updated_at)))
            .collect())
    }
}

fn linked_ids(value: &Value) -> impl Iterator<Item = Uuid> + '_ {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str()?.parse().ok())
}

fn record_data(
    record: &RecordValues,
    target: &ImportTarget,
    names: &HashMap<String, HashMap<Uuid, String>>,
) -> BlueprintRecordData {
    let mut values = Vec::new();
    let mut links = Vec::new();
    for attribute in &target.attributes {
        let Some(held) = record
            .attributes
            .get(&attribute.code)
            .filter(|held| !held.record_scoped)
        else {
            continue;
        };
        for (context, direct) in &held.by_context {
            let context_code = target.contexts.code(*context);
            if attribute.is_relationship() {
                let named = names.get(&attribute.code);
                let mut linked: Vec<String> = linked_ids(&direct.value)
                    .filter_map(|id| named?.get(&id).cloned())
                    .collect();
                // Sorted by name, so a file reads the same in any workspace.
                linked.sort_unstable();
                links.push(BlueprintRecordDataLinks {
                    attribute_code: attribute.code.clone(),
                    context_code,
                    names: linked,
                });
            } else {
                values.push(BlueprintRecordDataValue {
                    attribute_code: attribute.code.clone(),
                    context_code,
                    value: direct.value.clone(),
                    exact: direct.exact.clone(),
                });
            }
        }
    }
    BlueprintRecordData {
        record_id: record.id,
        values,
        links,
    }
}

fn written_record_id(result: &RecordBatchOperationResult) -> Uuid {
    match result {
        RecordBatchOperationResult::Create { record }
        | RecordBatchOperationResult::Update { record } => record.id,
        RecordBatchOperationResult::Delete { record_id } => *record_id,
    }
}

fn check_write(write: &BlueprintRecordWrite) -> Result<(), RepositoryError> {
    let ascii_key = |key: &str, max: usize| !key.is_empty() && key.len() <= max && key.is_ascii();
    if !ascii_key(&write.batch_key, MAX_EXTENSION_BATCH_KEY_BYTES) {
        return Err(invalid(format!(
            "batch key must be 1-{MAX_EXTENSION_BATCH_KEY_BYTES} ASCII bytes"
        )));
    }
    if write.rows.is_empty() || write.rows.len() > MAX_RECORD_BATCH_OPERATIONS {
        return Err(invalid(format!(
            "a write takes 1-{MAX_RECORD_BATCH_OPERATIONS} rows"
        )));
    }
    let mut keys = HashSet::new();
    if !write.rows.iter().all(|row| {
        ascii_key(&row.key, MAX_EXTENSION_INTENT_KEY_BYTES) && keys.insert(row.key.as_str())
    }) {
        return Err(invalid(format!(
            "row keys must be unique 1-{MAX_EXTENSION_INTENT_KEY_BYTES} ASCII bytes"
        )));
    }
    let values: usize = write
        .rows
        .iter()
        .map(|row| {
            row.values.len()
                + row
                    .links
                    .iter()
                    .map(|links| links.record_ids.len())
                    .sum::<usize>()
        })
        .sum();
    if values > MAX_RECORD_BATCH_VALUES {
        return Err(invalid(format!(
            "a write takes at most {MAX_RECORD_BATCH_VALUES} values"
        )));
    }
    Ok(())
}

fn row_values(
    row: &BlueprintRecordRow,
    input_hash: String,
    target: &ImportTarget,
    update_key: Option<&EnforcedUniqueKey>,
    readable: &HashSet<Uuid>,
) -> Result<RowValues, RepositoryError> {
    let default_context_id = context_id(&target.contexts, None)?;
    let mut key_components: BTreeMap<&str, Value> = BTreeMap::new();
    let mut scalars = Vec::with_capacity(row.values.len());
    for value in &row.values {
        let context = context_id(&target.contexts, value.context_code.as_deref())?;
        if context == default_context_id {
            key_components.insert(&value.attribute_code, value.value.clone());
        }
        scalars.push(NewAttributeValue::Scalar {
            attribute_id: None,
            attribute_code: Some(value.attribute_code.clone()),
            context_id: (context != default_context_id).then_some(context),
            value: value.value.clone(),
        });
    }
    let mut relationships = Vec::with_capacity(row.links.len());
    for links in &row.links {
        // An unreadable record and a missing one are reported alike.
        if links.record_ids.iter().any(|id| !readable.contains(id)) {
            return Err(RepositoryError::NotFound("linked record"));
        }
        let context = context_id(&target.contexts, links.context_code.as_deref())?;
        let mut record_ids = links.record_ids.clone();
        record_ids.sort_unstable();
        record_ids.dedup();
        if context == default_context_id
            && let Some(first) = record_ids.first()
        {
            key_components.insert(&links.attribute_code, Value::String(first.to_string()));
        }
        relationships.push(RelationshipTargets {
            attribute_id: None,
            attribute_code: Some(links.attribute_code.clone()),
            context_id: (context != default_context_id).then_some(context),
            target_record_ids: record_ids,
        });
    }
    let key_hash = update_key.and_then(|key| {
        let components: Option<Vec<Value>> = key
            .attributes
            .iter()
            .map(|code| {
                let attribute = target
                    .attributes
                    .iter()
                    .find(|attribute| &attribute.code == code)?;
                normalize_key_component(
                    attribute.value_type,
                    key_components.get(code.as_str())?,
                    key.case_sensitive,
                )
            })
            .collect();
        components.map(|components| key_hash(&Value::Array(components)))
    });
    Ok(RowValues {
        key: row.key.clone(),
        input_hash,
        scalars,
        relationships,
        key_hash,
    })
}

fn plan_row(
    row: RowValues,
    matches: &HashMap<String, (Uuid, DateTime<Utc>)>,
    target: &ImportTarget,
    blueprint_version: i64,
) -> PlannedRow {
    let existing = row.key_hash.as_ref().and_then(|hash| matches.get(hash));
    let (effect, operation) = match existing {
        Some((record_id, updated_at)) => (
            BlueprintRecordEffect::Update,
            RecordBatchOperation::Update {
                record_id: *record_id,
                expected_updated_at: Some(*updated_at),
                values: row.scalars,
                relationships: row.relationships,
                remove_values: Vec::new(),
                system_tags: None,
                system_metadata: None,
            },
        ),
        None => {
            // A new record has no current targets, so its links are plain
            // relationship values.
            let mut values = row.scalars;
            for links in row.relationships {
                for target_record_id in links.target_record_ids {
                    values.push(NewAttributeValue::Relationship {
                        attribute_id: None,
                        attribute_code: links.attribute_code.clone(),
                        context_id: links.context_id,
                        target_record_id,
                    });
                }
            }
            (
                BlueprintRecordEffect::Create,
                RecordBatchOperation::Create {
                    record_id: None,
                    blueprint: SearchBlueprint {
                        code: target.blueprint.blueprint.code.clone(),
                        version: Some(blueprint_version),
                    },
                    values,
                    files: Vec::new(),
                    system_tags: Vec::new(),
                    system_metadata: json!({}),
                },
            )
        }
    };
    PlannedRow {
        key: row.key,
        input_hash: row.input_hash,
        effect,
        operation,
    }
}

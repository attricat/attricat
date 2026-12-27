//! One preview or import of a file: rows become record batch operations,
//! a chunk at a time, and each operation's failure becomes an issue on its
//! row.

use std::collections::{BTreeMap, HashMap, HashSet};

use attricat_domain::model::{
    MAX_RECORD_BATCH_OPERATIONS, MAX_RECORD_BATCH_VALUES, NewAttributeValue, RecordBatchOperation,
    RecordBatchRequest, RecordImportIssue, RecordImportMapping, RecordImportPhase,
    RelationshipMatch, RelationshipTargets, SearchBlueprint,
};
use attricat_domain::value_type::ValueType;
use attricat_validation::unique_key::normalize_key_component;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use super::cells::parse_scalar;
use super::csv_text::{CsvRow, CsvTable, parse_with, unprotect_text};
use super::mapping::{ImportAttribute, check_mapping};
use super::targets::{LabelIndex, LookupFailure, MAX_LABEL_LOOKUP_RECORDS, TargetSet, label_key};
use super::{ImportRow, ImportTarget, bounded_issues, columns_by_attribute, context_id};
use crate::repository::structural_constraints::{EnforcedUniqueKey, key_hash};
use crate::repository::{AttricatRepository, AuthorizationActor, ErrorCode, RepositoryError};
use attricat_domain::model::CSV_MULTI_VALUE_SEPARATOR;

/// How many times a chunk runs again after losing a deadlock.
const MAX_CHUNK_ATTEMPTS: u32 = 3;
/// The longest cell text an issue repeats.
const MAX_ISSUE_VALUE_CHARS: usize = 100;

/// How a relationship column finds its targets.
enum Lookup {
    Label(LabelIndex),
    Key(TargetSet),
}

struct PlannedColumn {
    column: usize,
    attribute: ImportAttribute,
    context_id: Uuid,
    lookup: Option<Lookup>,
}

/// What one row asks for.
enum RowPlan {
    Write {
        number: usize,
        operation: RecordBatchOperation,
        updates: bool,
    },
    Skip {
        issues: Vec<RecordImportIssue>,
    },
}

/// A row's values before it is known whether it creates or updates.
struct RowValues {
    number: usize,
    scalars: Vec<NewAttributeValue>,
    relationships: Vec<RelationshipTargets>,
    /// The row's update key hash, when the mapping updates by key and the
    /// row has every key value.
    key_hash: Option<String>,
}

pub(super) struct ImportRun<'a> {
    repository: &'a AttricatRepository,
    row: &'a ImportRow,
    phase: RecordImportPhase,
    actor: AuthorizationActor,
    blueprint_code: String,
    blueprint_id: Uuid,
    table: CsvTable,
    columns: Vec<PlannedColumn>,
    default_context_id: Uuid,
    update_key: Option<(EnforcedUniqueKey, Vec<ValueType>)>,
    unique_keys: Vec<EnforcedUniqueKey>,
    /// Rows that repeat an earlier row's unique key value in the file.
    duplicates: HashMap<usize, RecordImportIssue>,
    columns_by_attribute: HashMap<String, usize>,
}

fn failure(
    code: ErrorCode,
    message: impl Into<String>,
    details: Option<Value>,
) -> RecordImportIssue {
    RecordImportIssue {
        row: 0,
        column: None,
        code: code.as_str().to_owned(),
        message: message.into(),
        details,
    }
}

fn shortened(text: &str) -> String {
    text.chars().take(MAX_ISSUE_VALUE_CHARS).collect()
}

impl<'a> ImportRun<'a> {
    /// Everything a run needs before its first chunk, or why it cannot run.
    pub(super) async fn prepare(
        repository: &'a AttricatRepository,
        row: &'a ImportRow,
        phase: RecordImportPhase,
        content: Option<&str>,
    ) -> Result<Result<Self, RecordImportIssue>, RepositoryError> {
        let (Some(content), Some(mapping)) = (content, row.mapping.as_ref()) else {
            return Ok(Err(failure(
                ErrorCode::NotFound,
                "the import no longer keeps its file",
                None,
            )));
        };
        let mapping: &RecordImportMapping = &mapping.0;
        let target: ImportTarget = match repository.import_target(&row.blueprint_code).await {
            Ok(target) => target,
            Err(RepositoryError::NotFound(_)) => {
                return Ok(Err(failure(
                    ErrorCode::NotFound,
                    "the blueprint is no longer published",
                    None,
                )));
            }
            Err(error) => return Err(error),
        };
        if target.blueprint.blueprint.id != row.blueprint_id {
            return Ok(Err(failure(
                ErrorCode::NotFound,
                "the blueprint was replaced after the file was uploaded",
                None,
            )));
        }
        let table = match parse_with(content, row.separator) {
            Ok(table) => table,
            Err(problem) => {
                let described = RepositoryError::CsvUnreadable(problem).describe();
                return Ok(Err(RecordImportIssue {
                    row: 0,
                    column: None,
                    code: described.code.as_str().to_owned(),
                    message: described.message,
                    details: described.details,
                }));
            }
        };
        if let Err(message) = check_mapping(
            mapping,
            table.header.len(),
            &target.attributes,
            &target.context_codes(),
            &target.unique_keys,
        ) {
            return Ok(Err(failure(ErrorCode::InvalidInput, message, None)));
        }
        let default_context_id = context_id(&target.contexts, None)?;
        let mut relationships = repository.relationship_targets(&target.attributes).await?;
        let mut columns = Vec::new();
        for column in &mapping.columns {
            let attribute = target
                .attributes
                .iter()
                .find(|attribute| attribute.code == column.attribute_code)
                .expect("checked mapping names attributes")
                .clone();
            let lookup = match column.relationship_match {
                None => None,
                Some(matching) => {
                    let targets = relationships.remove(&attribute.code).unwrap_or(TargetSet {
                        families: Vec::new(),
                    });
                    Some(match matching {
                        RelationshipMatch::Key => Lookup::Key(targets),
                        RelationshipMatch::Label => match repository.label_index(&targets).await {
                            Ok(index) => Lookup::Label(index),
                            Err(LookupFailure::TooManyTargets) => {
                                return Ok(Err(failure(
                                    ErrorCode::CsvTargetLookupTooLarge,
                                    format!(
                                        "'{}' links to more than {MAX_LABEL_LOOKUP_RECORDS} records; match them by key instead",
                                        attribute.code
                                    ),
                                    Some(json!({
                                        "attribute": attribute.code,
                                        "max": MAX_LABEL_LOOKUP_RECORDS,
                                    })),
                                )));
                            }
                            Err(LookupFailure::Repository(error)) => return Err(error),
                        },
                    })
                }
            };
            columns.push(PlannedColumn {
                column: column.column,
                context_id: context_id(&target.contexts, column.context_code.as_deref())?,
                attribute,
                lookup,
            });
        }
        let update_key = mapping.update_key.as_ref().map(|code| {
            let key = target
                .unique_keys
                .iter()
                .find(|key| &key.code == code)
                .expect("checked mapping names a key")
                .clone();
            let types = key
                .attributes
                .iter()
                .map(|code| {
                    target
                        .attributes
                        .iter()
                        .find(|attribute| &attribute.code == code)
                        .map(|attribute| attribute.value_type)
                        .unwrap_or(ValueType::String)
                })
                .collect();
            (key, types)
        });
        let mut run = Self {
            repository,
            row,
            phase,
            actor: AuthorizationActor {
                user_id: row.created_by,
                token_id: row.token_id,
            },
            blueprint_code: target.blueprint.blueprint.code.clone(),
            blueprint_id: target.blueprint.blueprint.id,
            table,
            columns,
            default_context_id,
            update_key,
            unique_keys: target.unique_keys,
            duplicates: HashMap::new(),
            columns_by_attribute: columns_by_attribute(mapping)
                .into_iter()
                .map(|(code, column)| (code.to_owned(), column))
                .collect(),
        };
        run.duplicates = run.duplicate_keys();
        Ok(Ok(run))
    }

    /// Rows that repeat an earlier row's value of a unique key whose
    /// attributes all have a column in the default context. Values compare
    /// as keys compare them; relationship cells compare as text.
    fn duplicate_keys(&self) -> HashMap<usize, RecordImportIssue> {
        let mut duplicates = HashMap::new();
        for key in &self.unique_keys {
            let columns: Option<Vec<&PlannedColumn>> = key
                .attributes
                .iter()
                .map(|code| {
                    self.columns.iter().find(|column| {
                        &column.attribute.code == code
                            && column.context_id == self.default_context_id
                    })
                })
                .collect();
            let Some(columns) = columns else {
                continue;
            };
            let mut first: HashMap<Vec<Value>, usize> = HashMap::new();
            for row in &self.table.rows {
                let components: Option<Vec<Value>> = columns
                    .iter()
                    .map(|column| {
                        let cell = &row.cells[column.column];
                        if column.attribute.is_relationship() {
                            let text = label_key(unprotect_text(cell));
                            (!text.is_empty()).then_some(Value::String(text))
                        } else {
                            let value = (!cell.trim().is_empty())
                                .then(|| {
                                    parse_scalar(
                                        column.attribute.value_type,
                                        &column.attribute.choices,
                                        cell,
                                    )
                                    .ok()
                                })
                                .flatten()?;
                            normalize_key_component(
                                column.attribute.value_type,
                                &value,
                                key.case_sensitive,
                            )
                        }
                    })
                    .collect();
                let Some(components) = components else {
                    continue;
                };
                match first.get(&components) {
                    Some(earlier) => {
                        duplicates
                            .entry(row.number)
                            .or_insert_with(|| RecordImportIssue {
                                row: row.number,
                                column: Some(columns[0].column),
                                code: ErrorCode::CsvDuplicateKey.as_str().to_owned(),
                                message: format!(
                                    "row {earlier} already has this value of unique key '{}'",
                                    key.code
                                ),
                                details: Some(json!({ "key": key.code, "row": earlier })),
                            });
                    }
                    None => {
                        first.insert(components, row.number);
                    }
                }
            }
        }
        duplicates
    }

    pub(super) async fn execute(self) -> Result<(), RepositoryError> {
        let repository = self.repository;
        let workspace_id = repository.workspace_id.0;
        let import_id = self.row.id;
        let generation = self.row.generation;
        let (working, start, mut kept) = match self.phase {
            RecordImportPhase::Import => {
                let started = sqlx::query(
                    "UPDATE record_imports SET status = 'running', started_at = COALESCE(started_at, now()), updated_at = now() WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status IN ('queued', 'running')",
                )
                .bind(workspace_id)
                .bind(import_id)
                .bind(generation)
                .execute(&repository.pool)
                .await?
                .rows_affected();
                if started == 0 {
                    return Ok(());
                }
                // A retry resumes after the last committed chunk.
                (
                    "running",
                    super::count(self.row.processed_rows),
                    self.row.issues.0.len(),
                )
            }
            RecordImportPhase::Preview => {
                // A retried preview starts over: nothing it found was kept.
                sqlx::query(
                    "UPDATE record_imports SET processed_rows = 0, created_count = 0, updated_count = 0, failed_count = 0, issues = '[]', updated_at = now() WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status = 'previewing'",
                )
                .bind(workspace_id)
                .bind(import_id)
                .bind(generation)
                .execute(&repository.pool)
                .await?;
                ("previewing", 0, 0)
            }
        };
        let rows: Vec<&CsvRow> = self.table.rows.iter().skip(start).collect();
        for chunk in self.chunks(&rows) {
            let mut attempts = 0;
            let progress = loop {
                attempts += 1;
                match self.run_chunk(chunk, working, kept).await {
                    Err(error) if error.is_deadlock() && attempts < MAX_CHUNK_ATTEMPTS => {
                        tracing::warn!(attempts, "record import chunk lost a deadlock; retrying");
                    }
                    Err(error) => return Err(error),
                    Ok(progress) => break progress,
                }
            };
            match progress {
                ChunkProgress::Stopped => return Ok(()),
                ChunkProgress::Forbidden => {
                    return self
                        .repository
                        .fail_import(
                            self.row,
                            self.phase,
                            failure(
                                ErrorCode::Forbidden,
                                "the person who uploaded the file may no longer write these records",
                                None,
                            ),
                        )
                        .await;
                }
                ChunkProgress::Kept(issues) => kept += issues,
            }
        }
        let mut transaction = repository.pool.begin().await?;
        match self.phase {
            RecordImportPhase::Preview => {
                sqlx::query(
                    "UPDATE record_imports SET status = 'previewed', preview = jsonb_build_object('create_count', created_count, 'update_count', updated_count, 'invalid_count', failed_count), updated_at = now() WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status = 'previewing'",
                )
                .bind(workspace_id)
                .bind(import_id)
                .bind(generation)
                .execute(&mut *transaction)
                .await?;
            }
            RecordImportPhase::Import => {
                sqlx::query(
                    "UPDATE record_imports SET status = 'completed', content = NULL, updated_at = now(), completed_at = now() WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status = 'running'",
                )
                .bind(workspace_id)
                .bind(import_id)
                .bind(generation)
                .execute(&mut *transaction)
                .await?;
            }
        }
        repository.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Consecutive rows that fit one record batch.
    fn chunks<'r>(&self, rows: &'r [&'r CsvRow]) -> Vec<&'r [&'r CsvRow]> {
        let mut chunks = Vec::new();
        let mut start = 0;
        let mut values = 0;
        for (index, row) in rows.iter().enumerate() {
            let row_values: usize = self
                .columns
                .iter()
                .map(|column| {
                    let cell = &row.cells[column.column];
                    if column.attribute.is_relationship() {
                        cell.split(CSV_MULTI_VALUE_SEPARATOR).count()
                    } else {
                        usize::from(!cell.trim().is_empty())
                    }
                })
                .sum();
            let full = index - start == MAX_RECORD_BATCH_OPERATIONS
                || (index > start && values + row_values > MAX_RECORD_BATCH_VALUES);
            if full {
                chunks.push(&rows[start..index]);
                start = index;
                values = 0;
            }
            values += row_values;
        }
        if start < rows.len() {
            chunks.push(&rows[start..]);
        }
        chunks
    }

    /// Checks or writes one chunk and records its progress.
    async fn run_chunk(
        &self,
        chunk: &[&CsvRow],
        working: &str,
        kept: usize,
    ) -> Result<ChunkProgress, RepositoryError> {
        let repository = self.repository;
        let plans = self.plan_chunk(chunk).await?;
        let mut issues = Vec::new();
        let mut operations = Vec::new();
        let mut written = Vec::new();
        for plan in plans {
            match plan {
                RowPlan::Write {
                    number,
                    operation,
                    updates,
                } => {
                    operations.push(operation);
                    written.push((number, updates));
                }
                RowPlan::Skip { issues: row_issues } => issues.extend(row_issues),
            }
        }
        if !operations.is_empty()
            && !repository
                .is_authorized_for_record_batch(
                    self.actor.user_id,
                    repository.workspace_id.0,
                    self.actor.token_id,
                    &RecordBatchRequest {
                        operations: operations.clone(),
                    },
                )
                .await?
        {
            return Ok(ChunkProgress::Forbidden);
        }
        let mut created = 0usize;
        let mut updated = 0usize;
        let mut committed = Vec::new();
        let transaction = if operations.is_empty() {
            None
        } else {
            // The chunk's rows share what they read; see `batch_memo`.
            let batch = repository.with_batch_memo();
            let (mut transaction, revisions) = batch.begin_record_batch(&operations).await?;
            let outcome = batch
                .apply_record_batch_operations_leniently(&mut transaction, operations, revisions)
                .await?;
            for ((number, updates), result) in written.iter().zip(outcome.results) {
                match result {
                    Ok(_) if *updates => updated += 1,
                    Ok(_) => created += 1,
                    Err(error) => issues.push(self.operation_issue(*number, &error)),
                }
            }
            committed = outcome.committed;
            Some(transaction)
        };
        let failed_rows: HashSet<usize> = issues.iter().map(|issue| issue.row).collect();
        issues.sort_by_key(|issue| (issue.row, issue.column));
        let stored = bounded_issues(issues, kept);
        let stored_count = stored.len();
        let progress = Progress {
            working,
            rows: chunk.len(),
            created,
            updated,
            failed: failed_rows.len(),
            issues: &stored,
        };
        match (self.phase, transaction) {
            (RecordImportPhase::Import, Some(mut transaction)) => {
                // Rows and progress commit together, so a retry resumes here.
                if self.checkpoint(&mut transaction, &progress).await? == 0 {
                    transaction.rollback().await?;
                    return Ok(ChunkProgress::Stopped);
                }
                repository.ensure_task_fence(&mut transaction).await?;
                transaction.commit().await?;
                for repository in &committed {
                    repository.count_committed_record_mutations();
                }
            }
            (_, transaction) => {
                // A preview writes nothing.
                if let Some(transaction) = transaction {
                    transaction.rollback().await?;
                }
                let mut transaction = repository.pool.begin().await?;
                if self.checkpoint(&mut transaction, &progress).await? == 0 {
                    return Ok(ChunkProgress::Stopped);
                }
                repository.ensure_task_fence(&mut transaction).await?;
                transaction.commit().await?;
            }
        }
        Ok(ChunkProgress::Kept(stored_count))
    }

    /// Adds a chunk's progress, unless the import was cancelled or replaced
    /// meanwhile; returns whether it did.
    async fn checkpoint(
        &self,
        connection: &mut sqlx::PgConnection,
        progress: &Progress<'_>,
    ) -> Result<u64, RepositoryError> {
        let count = |value: usize| i32::try_from(value).unwrap_or(i32::MAX);
        Ok(sqlx::query(
            "UPDATE record_imports SET processed_rows = processed_rows + $4, created_count = created_count + $5, updated_count = updated_count + $6, failed_count = failed_count + $7, issues = issues || $8, updated_at = now() WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status = $9",
        )
        .bind(self.repository.workspace_id.0)
        .bind(self.row.id)
        .bind(self.row.generation)
        .bind(count(progress.rows))
        .bind(count(progress.created))
        .bind(count(progress.updated))
        .bind(count(progress.failed))
        .bind(Json(progress.issues))
        .bind(progress.working)
        .execute(connection)
        .await?
        .rows_affected())
    }

    /// Each row's operation, or its issues.
    async fn plan_chunk(&self, chunk: &[&CsvRow]) -> Result<Vec<RowPlan>, RepositoryError> {
        let targets = self.resolve_targets(chunk).await?;
        let mut plans = Vec::with_capacity(chunk.len());
        let mut pending = Vec::new();
        for row in chunk {
            match self.row_values(row, &targets) {
                Ok(values) => pending.push(values),
                Err(issues) => plans.push((row.number, RowPlan::Skip { issues })),
            }
        }
        let matches = self.match_update_keys(&pending).await?;
        for values in pending {
            let number = values.number;
            let existing = values.key_hash.as_ref().and_then(|hash| matches.get(hash));
            let plan = match existing {
                Some((record_id, updated_at)) => RowPlan::Write {
                    number,
                    updates: true,
                    operation: RecordBatchOperation::Update {
                        record_id: *record_id,
                        expected_updated_at: Some(*updated_at),
                        values: values.scalars,
                        relationships: values.relationships,
                        remove_values: Vec::new(),
                        system_tags: None,
                        system_metadata: None,
                    },
                },
                None => {
                    let mut all = values.scalars;
                    for relationship in values.relationships {
                        for target in relationship.target_record_ids {
                            all.push(NewAttributeValue::Relationship {
                                attribute_id: None,
                                attribute_code: relationship.attribute_code.clone(),
                                context_id: relationship.context_id,
                                target_record_id: target,
                            });
                        }
                    }
                    RowPlan::Write {
                        number,
                        updates: false,
                        operation: RecordBatchOperation::Create {
                            record_id: None,
                            blueprint: SearchBlueprint {
                                code: self.blueprint_code.clone(),
                                version: None,
                            },
                            values: all,
                            files: Vec::new(),
                            system_tags: Vec::new(),
                            system_metadata: json!({}),
                        },
                    }
                }
            };
            plans.push((number, plan));
        }
        plans.sort_by_key(|(number, _)| *number);
        Ok(plans.into_iter().map(|(_, plan)| plan).collect())
    }

    /// The records each relationship cell's lines name, by column and text,
    /// keeping only records the importer may read.
    async fn resolve_targets(
        &self,
        chunk: &[&CsvRow],
    ) -> Result<HashMap<(usize, String), Vec<Uuid>>, RepositoryError> {
        let mut found: HashMap<(usize, String), Vec<Uuid>> = HashMap::new();
        for column in &self.columns {
            let Some(lookup) = &column.lookup else {
                continue;
            };
            let mut texts: Vec<&str> = chunk
                .iter()
                .flat_map(|row| cell_targets(&row.cells[column.column]))
                .collect();
            texts.sort_unstable();
            texts.dedup();
            match lookup {
                Lookup::Label(index) => {
                    for text in texts {
                        found.insert((column.column, text.to_owned()), index.find(text).to_vec());
                    }
                }
                Lookup::Key(targets) => {
                    let by_key = self
                        .repository
                        .find_by_key(targets, &texts, self.default_context_id)
                        .await?;
                    for text in texts {
                        found.insert(
                            (column.column, text.to_owned()),
                            by_key.get(text).cloned().unwrap_or_default(),
                        );
                    }
                }
            }
        }
        let mut ids: Vec<Uuid> = found.values().flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let readable = self.repository.readable_records(self.actor, &ids).await?;
        for targets in found.values_mut() {
            targets.retain(|id| readable.contains(id));
        }
        Ok(found)
    }

    fn row_values(
        &self,
        row: &CsvRow,
        targets: &HashMap<(usize, String), Vec<Uuid>>,
    ) -> Result<RowValues, Vec<RecordImportIssue>> {
        let mut issues = Vec::new();
        if let Some(duplicate) = self.duplicates.get(&row.number) {
            issues.push(duplicate.clone());
        }
        let issue =
            |column: usize, code: ErrorCode, message: String, details: Value| RecordImportIssue {
                row: row.number,
                column: Some(column),
                code: code.as_str().to_owned(),
                message,
                details: Some(details),
            };
        let mut scalars = Vec::new();
        let mut relationships = Vec::new();
        let mut key_components: BTreeMap<&str, Value> = BTreeMap::new();
        for column in &self.columns {
            let cell = &row.cells[column.column];
            if cell.trim().is_empty() {
                continue;
            }
            let in_default = column.context_id == self.default_context_id;
            let context_id = (!in_default).then_some(column.context_id);
            if column.attribute.is_relationship() {
                let mut ids = Vec::new();
                for text in cell_targets(cell) {
                    let found = targets
                        .get(&(column.column, text.to_owned()))
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    match found {
                        [id] => ids.push(*id),
                        [] => issues.push(issue(
                            column.column,
                            ErrorCode::CsvTargetNotFound,
                            format!("no record is named '{}'", shortened(text)),
                            json!({ "value": shortened(text) }),
                        )),
                        several => issues.push(issue(
                            column.column,
                            ErrorCode::CsvTargetAmbiguous,
                            format!("{} records are named '{}'", several.len(), shortened(text)),
                            json!({ "value": shortened(text), "count": several.len() }),
                        )),
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                if in_default && let Some(first) = ids.first() {
                    key_components.insert(&column.attribute.code, Value::String(first.to_string()));
                }
                relationships.push(RelationshipTargets {
                    attribute_id: None,
                    attribute_code: Some(column.attribute.code.clone()),
                    context_id,
                    target_record_ids: ids,
                });
            } else {
                match parse_scalar(column.attribute.value_type, &column.attribute.choices, cell) {
                    Ok(value) => {
                        if in_default {
                            key_components.insert(&column.attribute.code, value.clone());
                        }
                        scalars.push(NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some(column.attribute.code.clone()),
                            context_id,
                            value,
                        });
                    }
                    Err(invalid) => issues.push(issue(
                        column.column,
                        ErrorCode::CsvValueInvalid,
                        format!(
                            "'{}' is not a valid {} value",
                            shortened(cell),
                            invalid.expected
                        ),
                        json!({ "value": shortened(cell), "expected": invalid.expected }),
                    )),
                }
            }
        }
        if !issues.is_empty() {
            return Err(issues);
        }
        if scalars.is_empty() && relationships.iter().all(|r| r.target_record_ids.is_empty()) {
            return Err(vec![RecordImportIssue {
                row: row.number,
                column: None,
                code: ErrorCode::CsvRowEmpty.as_str().to_owned(),
                message: "the row has no value in a mapped column".to_owned(),
                details: None,
            }]);
        }
        let key_hash = self.update_key.as_ref().and_then(|(key, types)| {
            let components: Option<Vec<Value>> = key
                .attributes
                .iter()
                .zip(types)
                .map(|(code, value_type)| {
                    normalize_key_component(
                        *value_type,
                        key_components.get(code.as_str())?,
                        key.case_sensitive,
                    )
                })
                .collect();
            components.map(|components| key_hash(&Value::Array(components)))
        });
        Ok(RowValues {
            number: row.number,
            scalars,
            relationships,
            key_hash,
        })
    }

    /// The live record each update key hash names, with its last change.
    async fn match_update_keys(
        &self,
        rows: &[RowValues],
    ) -> Result<HashMap<String, (Uuid, DateTime<Utc>)>, RepositoryError> {
        let Some((key, _)) = &self.update_key else {
            return Ok(HashMap::new());
        };
        let hashes: Vec<&String> = rows
            .iter()
            .filter_map(|row| row.key_hash.as_ref())
            .collect();
        if hashes.is_empty() {
            return Ok(HashMap::new());
        }
        let rows = sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
            r#"SELECT k.key_hash, e.id, e.updated_at FROM record_unique_key_values k
               JOIN records e ON e.id = k.record_id AND e.workspace_id = k.workspace_id
               WHERE k.workspace_id = $1 AND k.blueprint_id = $2 AND k.key_code = $3
                 AND k.context_id = $4 AND k.key_hash = ANY($5) AND e.deleted_at IS NULL"#,
        )
        .bind(self.repository.workspace_id.0)
        .bind(self.blueprint_id)
        .bind(&key.code)
        .bind(self.default_context_id)
        .bind(&hashes)
        .fetch_all(&self.repository.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(hash, id, updated_at)| (hash, (id, updated_at)))
            .collect())
    }

    /// An operation's failure as an issue on its row, pointing at the
    /// column of the attribute it names when there is one.
    fn operation_issue(&self, row: usize, error: &RepositoryError) -> RecordImportIssue {
        let described = error.describe();
        let details = described.details.unwrap_or(Value::Null);
        let attribute = details
            .get("attribute")
            .or_else(|| details.get("attribute_code"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                details
                    .get("violations")
                    .and_then(Value::as_array)
                    .and_then(|violations| violations.first())
                    .and_then(|violation| violation.get("attributes"))
                    .and_then(Value::as_array)
                    .and_then(|attributes| attributes.first())
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .or_else(|| {
                // A unique key names its attributes in the blueprint, not here.
                let code = details.get("key").and_then(Value::as_str)?;
                self.unique_keys
                    .iter()
                    .find(|key| key.code == code)?
                    .attributes
                    .iter()
                    .find(|attribute| self.columns_by_attribute.contains_key(*attribute))
                    .cloned()
            });
        RecordImportIssue {
            row,
            column: attribute.and_then(|code| self.columns_by_attribute.get(&code).copied()),
            code: described.code.as_str().to_owned(),
            message: described.message,
            details: (!details.is_null()).then_some(details),
        }
    }
}

/// What one chunk adds to an import's progress.
struct Progress<'p> {
    /// The status the import must still have.
    working: &'p str,
    rows: usize,
    created: usize,
    updated: usize,
    failed: usize,
    issues: &'p [RecordImportIssue],
}

/// How a chunk ended.
enum ChunkProgress {
    /// Its progress was recorded; the number of issues kept.
    Kept(usize),
    /// The import was cancelled or replaced meanwhile.
    Stopped,
    /// The importer may no longer write the chunk's records.
    Forbidden,
}

/// The target names in a relationship cell, one per line.
fn cell_targets(cell: &str) -> impl Iterator<Item = &str> {
    cell.split(CSV_MULTI_VALUE_SEPARATOR)
        .map(|line| unprotect_text(line.trim()))
        .filter(|text| !text.is_empty())
}

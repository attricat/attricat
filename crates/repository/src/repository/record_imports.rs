//! CSV imports into one blueprint's records, and the CSV export that writes
//! the format they read.
//!
//! An upload parses the file, keeps it with the mapping its headers
//! suggest, and writes nothing else. A preview then checks every row with a
//! chosen mapping by running the rows' creates and updates through the
//! record batch path in transactions that are rolled back, so it applies
//! exactly the validation, rules and limits a write would. The import runs
//! the same operations again and commits them, a chunk at a time, together
//! with its progress, so a retried task resumes after the last committed
//! chunk. Both run as `record_import.v1` tasks as the person who uploaded
//! the file, whose permissions are checked again for every chunk.

pub(crate) mod cells;
pub(crate) mod csv_text;
mod export;
pub(crate) mod mapping;
mod planner;
pub(super) mod targets;

use std::collections::HashMap;

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::model::{
    BlueprintWithAttributes, CsvSeparator, MAX_RECORD_IMPORT_FILE_NAME_CHARS,
    MAX_RECORD_IMPORT_ISSUES, RECORD_IMPORT_LIST_LIMIT, RECORD_IMPORT_SAMPLE_ROWS, RecordImport,
    RecordImportAttributeOption, RecordImportFailure, RecordImportFileColumn, RecordImportIssue,
    RecordImportKeyOption, RecordImportMapping, RecordImportOptions, RecordImportPhase,
    RecordImportPreview, RecordImportStatus, RelationshipMatch,
};
use attricat_domain::task_queue::{TaskInsert, TaskKind};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::types::Json;
use uuid::Uuid;

pub use csv_text::CsvProblem;
use mapping::ImportAttribute;

use super::record_values::ContextTree;
use super::structural_constraints::{EnforcedUniqueKey, enforced_unique_keys};
use super::{AttricatRepository, AuthorizationActor, RepositoryError};

/// The audit action of the record writes an import makes.
const IMPORT_AUDIT_ACTION: &str = "attricat.record_import.apply";
/// The task payload key naming the import.
const IMPORT_ID_KEY: &str = "import_id";

const IMPORT_COLUMNS: &str = "id, blueprint_id, blueprint_code, created_by, token_id, file_name, separator, columns, row_count, status, generation, suggested_mapping, mapping, preview, processed_rows, created_count, updated_count, failed_count, issues, failure_code, failure_message, created_at, updated_at, started_at, completed_at";

#[derive(sqlx::FromRow)]
struct ImportRow {
    id: Uuid,
    blueprint_id: Uuid,
    blueprint_code: String,
    created_by: Uuid,
    token_id: Option<Uuid>,
    file_name: String,
    #[sqlx(try_from = "String")]
    separator: CsvSeparator,
    columns: Json<Vec<RecordImportFileColumn>>,
    row_count: i32,
    #[sqlx(try_from = "String")]
    status: RecordImportStatus,
    generation: i32,
    suggested_mapping: Option<Json<RecordImportMapping>>,
    mapping: Option<Json<RecordImportMapping>>,
    preview: Option<Json<RecordImportPreview>>,
    processed_rows: i32,
    created_count: i32,
    updated_count: i32,
    failed_count: i32,
    issues: Json<Vec<RecordImportIssue>>,
    failure_code: Option<String>,
    failure_message: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
}

fn count(value: i32) -> usize {
    usize::try_from(value).unwrap_or_default()
}

impl ImportRow {
    fn phase(&self) -> Option<RecordImportPhase> {
        use RecordImportStatus as Status;
        match self.status {
            Status::Uploaded if self.mapping.is_none() => None,
            Status::Uploaded | Status::Previewing | Status::Previewed => {
                Some(RecordImportPhase::Preview)
            }
            Status::Queued | Status::Running | Status::Completed => Some(RecordImportPhase::Import),
            Status::Failed | Status::Cancelled if self.started_at.is_some() => {
                Some(RecordImportPhase::Import)
            }
            Status::Failed | Status::Cancelled => {
                self.mapping.as_ref().map(|_| RecordImportPhase::Preview)
            }
        }
    }

    fn into_domain(self) -> RecordImport {
        let phase = self.phase();
        RecordImport {
            id: self.id,
            blueprint_code: self.blueprint_code,
            file_name: self.file_name,
            separator: self.separator,
            row_count: count(self.row_count),
            status: self.status,
            columns: self.columns.0,
            mapping: self.mapping.map(|mapping| mapping.0),
            suggested_mapping: self.suggested_mapping.map(|mapping| mapping.0),
            preview: self.preview.map(|preview| preview.0),
            phase,
            processed_rows: count(self.processed_rows),
            created_count: count(self.created_count),
            updated_count: count(self.updated_count),
            failed_count: count(self.failed_count),
            issues: self.issues.0,
            failure: self
                .failure_code
                .zip(self.failure_message)
                .map(|(code, message)| RecordImportFailure { code, message }),
            created_at: self.created_at,
            updated_at: self.updated_at,
            started_at: self.started_at,
            completed_at: self.completed_at,
        }
    }
}

/// A blueprint's importable attributes and what mappings check against.
pub(super) struct ImportTarget {
    pub blueprint: BlueprintWithAttributes,
    pub attributes: Vec<ImportAttribute>,
    pub contexts: ContextTree,
    pub unique_keys: Vec<EnforcedUniqueKey>,
}

impl ImportTarget {
    pub(super) fn context_codes(&self) -> Vec<String> {
        self.contexts
            .nodes()
            .iter()
            .map(|node| node.code.clone())
            .collect()
    }
}

impl AttricatRepository {
    /// The latest published revision of `blueprint_code` with the attributes
    /// a CSV column can fill and the names a header may give them.
    pub(super) async fn import_target(
        &self,
        blueprint_code: &str,
    ) -> Result<ImportTarget, RepositoryError> {
        let blueprint = self
            .get_blueprint_by_code(blueprint_code)
            .await?
            .filter(|blueprint| blueprint.blueprint.kind == "record")
            .ok_or(RepositoryError::NotFound("blueprint"))?;
        self.import_target_of(blueprint).await
    }

    /// [`Self::import_target`] for a revision already read.
    pub(super) async fn import_target_of(
        &self,
        blueprint: BlueprintWithAttributes,
    ) -> Result<ImportTarget, RepositoryError> {
        let entries = self.list_lexicon_entries(None).await?;
        let mut connection = self.pool.acquire().await?;
        let contexts = ContextTree::load(&mut connection, self.workspace_id.0).await?;
        let unique_keys =
            enforced_unique_keys(&mut connection, self.workspace_id.0, blueprint.blueprint.id)
                .await?;
        drop(connection);
        let mut languages: Vec<&str> = entries
            .iter()
            .map(|entry| entry.language.as_str())
            .collect();
        languages.sort_unstable();
        languages.dedup();
        let attributes = blueprint
            .attributes
            .iter()
            .filter_map(|attribute| {
                let mut names = Vec::new();
                if let Some(name) = &attribute.name {
                    names.push(name.clone());
                    for language in &languages {
                        let translated = attricat_lexicon::resolve(name, |reference| {
                            entries
                                .iter()
                                .find(|entry| {
                                    entry.language == *language
                                        && entry.key == reference.key
                                        && entry.context == reference.context
                                })
                                .map(|entry| entry.text.clone())
                        });
                        if let Ok(translated) = translated {
                            names.push(translated);
                        }
                    }
                }
                ImportAttribute::from_attribute(attribute, names)
            })
            .collect();
        Ok(ImportTarget {
            blueprint,
            attributes,
            contexts,
            unique_keys,
        })
    }

    /// What a mapping into `blueprint_code` may use.
    pub async fn record_import_options(
        &self,
        blueprint_code: &str,
    ) -> Result<RecordImportOptions, RepositoryError> {
        let target = self.import_target(blueprint_code).await?;
        let relationships = self.relationship_targets(&target.attributes).await?;
        let attributes = target
            .attributes
            .iter()
            .map(|attribute| RecordImportAttributeOption {
                code: attribute.code.clone(),
                name: attribute.names.first().cloned(),
                value_type: attribute.value_type,
                contextual: attribute.contextual,
                relationship_matches: match relationships.get(&attribute.code) {
                    Some(set) if set.default_match() == RelationshipMatch::Key => {
                        vec![RelationshipMatch::Key, RelationshipMatch::Label]
                    }
                    _ if attribute.is_relationship() => vec![RelationshipMatch::Label],
                    _ => Vec::new(),
                },
            })
            .collect();
        let mut contexts = target.context_codes();
        contexts.sort_by_key(|code| code.as_str() != DEFAULT_CONTEXT_CODE);
        let unique_keys = target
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
            .map(|key| RecordImportKeyOption {
                code: key.code.clone(),
                attributes: key.attributes.clone(),
            })
            .collect();
        Ok(RecordImportOptions {
            blueprint_code: target.blueprint.blueprint.code,
            attributes,
            contexts,
            unique_keys,
        })
    }

    /// Parses an uploaded file for `blueprint_code` and keeps it with the
    /// mapping its headers suggest. Nothing is checked or written yet.
    pub async fn create_record_import(
        &self,
        actor: AuthorizationActor,
        blueprint_code: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<RecordImport, RepositoryError> {
        let file_name = file_name.trim();
        if file_name.is_empty() || file_name.chars().count() > MAX_RECORD_IMPORT_FILE_NAME_CHARS {
            return Err(RepositoryError::InvalidRecordImport(format!(
                "file_name must be 1-{MAX_RECORD_IMPORT_FILE_NAME_CHARS} characters"
            )));
        }
        let target = self.import_target(blueprint_code).await?;
        let table = csv_text::parse(bytes).map_err(RepositoryError::CsvUnreadable)?;
        let relationships = self.relationship_targets(&target.attributes).await?;
        let suggested = mapping::suggest(
            &table.header,
            &target.attributes,
            &target.context_codes(),
            |attribute| {
                relationships
                    .get(&attribute.code)
                    .map(targets::TargetSet::default_match)
                    .unwrap_or(RelationshipMatch::Label)
            },
        );
        let columns: Vec<RecordImportFileColumn> = table
            .header
            .iter()
            .enumerate()
            .map(|(column, header)| RecordImportFileColumn {
                column,
                header: header.clone(),
                samples: table
                    .rows
                    .iter()
                    .map(|row| row.cells[column].trim())
                    .filter(|cell| !cell.is_empty())
                    .take(RECORD_IMPORT_SAMPLE_ROWS)
                    .map(str::to_owned)
                    .collect(),
            })
            .collect();
        let content = csv_text::content_text(bytes);
        let mut transaction = self.pool.begin().await?;
        let row = sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "INSERT INTO record_imports (id, workspace_id, blueprint_id, blueprint_code, created_by, token_id, file_name, content, separator, columns, row_count, status, suggested_mapping) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING {IMPORT_COLUMNS}"
        )))
        .bind(Uuid::new_v4())
        .bind(self.workspace_id.0)
        .bind(target.blueprint.blueprint.id)
        .bind(&target.blueprint.blueprint.code)
        .bind(actor.user_id)
        .bind(actor.token_id)
        .bind(file_name)
        .bind(content)
        .bind(table.separator.as_str())
        .bind(Json(&columns))
        .bind(i32::try_from(table.rows.len()).unwrap_or(i32::MAX))
        .bind(RecordImportStatus::Uploaded.as_str())
        .bind(Json(&suggested))
        .fetch_one(&mut *transaction)
        .await?;
        self.commit_mutation(transaction).await?;
        Ok(row.into_domain())
    }

    /// One of `user_id`'s imports. Imports are seen only by the person who
    /// uploaded them.
    pub async fn record_import(
        &self,
        user_id: Uuid,
        import_id: Uuid,
    ) -> Result<RecordImport, RepositoryError> {
        Ok(self.import_row(user_id, import_id).await?.into_domain())
    }

    async fn import_row(
        &self,
        user_id: Uuid,
        import_id: Uuid,
    ) -> Result<ImportRow, RepositoryError> {
        sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {IMPORT_COLUMNS} FROM record_imports WHERE workspace_id = $1 AND id = $2 AND created_by = $3"
        )))
        .bind(self.workspace_id.0)
        .bind(import_id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("record import"))
    }

    /// `user_id`'s most recent imports, optionally into one blueprint.
    pub async fn list_record_imports(
        &self,
        user_id: Uuid,
        blueprint_code: Option<&str>,
    ) -> Result<Vec<RecordImport>, RepositoryError> {
        Ok(sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {IMPORT_COLUMNS} FROM record_imports WHERE workspace_id = $1 AND created_by = $2 AND ($3::text IS NULL OR blueprint_code = $3) ORDER BY created_at DESC, id DESC LIMIT $4"
        )))
        .bind(self.workspace_id.0)
        .bind(user_id)
        .bind(blueprint_code)
        .bind(RECORD_IMPORT_LIST_LIMIT)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| RecordImport {
            // A list stays small; one import's own read has its issues.
            issues: Vec::new(),
            ..row.into_domain()
        })
        .collect())
    }

    /// Starts checking every row with `mapping`, without writing records.
    pub async fn preview_record_import(
        &self,
        user_id: Uuid,
        import_id: Uuid,
        mapping: RecordImportMapping,
    ) -> Result<RecordImport, RepositoryError> {
        let row = self.import_row(user_id, import_id).await?;
        if !row.status.accepts_preview() {
            return Err(RepositoryError::RecordImportState(row.status));
        }
        let target = self.import_target(&row.blueprint_code).await?;
        mapping::check_mapping(
            &mapping,
            row.columns.0.len(),
            &target.attributes,
            &target.context_codes(),
            &target.unique_keys,
        )
        .map_err(RepositoryError::InvalidRecordImport)?;
        self.enqueue_import_phase(
            &row,
            &[RecordImportStatus::Uploaded, RecordImportStatus::Previewed],
            RecordImportStatus::Previewing,
            Some(&mapping),
        )
        .await
    }

    /// Imports the previewed rows with the preview's mapping.
    pub async fn start_record_import(
        &self,
        user_id: Uuid,
        import_id: Uuid,
    ) -> Result<RecordImport, RepositoryError> {
        let row = self.import_row(user_id, import_id).await?;
        if row.status != RecordImportStatus::Previewed {
            return Err(RepositoryError::RecordImportState(row.status));
        }
        self.enqueue_import_phase(
            &row,
            &[RecordImportStatus::Previewed],
            RecordImportStatus::Queued,
            None,
        )
        .await
    }

    async fn enqueue_import_phase(
        &self,
        row: &ImportRow,
        from: &[RecordImportStatus],
        to: RecordImportStatus,
        mapping: Option<&RecordImportMapping>,
    ) -> Result<RecordImport, RepositoryError> {
        let from: Vec<&str> = from.iter().map(|status| status.as_str()).collect();
        let mut transaction = self.pool.begin().await?;
        let updated = sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "UPDATE record_imports SET status = $3, generation = generation + 1, mapping = COALESCE($4, mapping), preview = CASE WHEN $4::jsonb IS NULL THEN preview END, processed_rows = 0, created_count = 0, updated_count = 0, failed_count = 0, issues = '[]', failure_code = NULL, failure_message = NULL, updated_at = now() WHERE workspace_id = $1 AND id = $2 AND status = ANY($5) RETURNING {IMPORT_COLUMNS}"
        )))
        .bind(self.workspace_id.0)
        .bind(row.id)
        .bind(to.as_str())
        .bind(mapping.map(Json))
        .bind(&from)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(RepositoryError::RecordImportState(row.status))?;
        self.enqueue_task(
            &mut transaction,
            TaskInsert {
                workspace_id: self.workspace_id.0,
                kind: TaskKind::RecordImportV1,
                subject_id: updated.id,
                generation: updated.generation,
                payload: json!({ IMPORT_ID_KEY: updated.id.to_string() }),
                correlation_id: Some(updated.id),
                causation_id: None,
            },
        )
        .await?;
        self.commit_mutation(transaction).await?;
        Ok(updated.into_domain())
    }

    /// Stops an import that has not finished and drops its file. Rows
    /// already imported stay.
    pub async fn cancel_record_import(
        &self,
        user_id: Uuid,
        import_id: Uuid,
    ) -> Result<RecordImport, RepositoryError> {
        let row = self.import_row(user_id, import_id).await?;
        if row.status.is_finished() {
            return Err(RepositoryError::RecordImportState(row.status));
        }
        let mut transaction = self.pool.begin().await?;
        let updated = sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "UPDATE record_imports SET status = $3, content = NULL, updated_at = now(), completed_at = now() WHERE workspace_id = $1 AND id = $2 AND status = $4 RETURNING {IMPORT_COLUMNS}"
        )))
        .bind(self.workspace_id.0)
        .bind(import_id)
        .bind(RecordImportStatus::Cancelled.as_str())
        .bind(row.status.as_str())
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or(RepositoryError::RecordImportState(row.status))?;
        self.commit_mutation(transaction).await?;
        Ok(updated.into_domain())
    }

    /// Runs the preview or import a `record_import.v1` task names. A task
    /// for an earlier generation, or for an import that was cancelled,
    /// does nothing.
    pub async fn run_record_import_task(
        &self,
        import_id: Uuid,
        generation: i32,
    ) -> Result<(), RepositoryError> {
        let row = sqlx::query_as::<_, ImportRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {IMPORT_COLUMNS} FROM record_imports WHERE workspace_id = $1 AND id = $2"
        )))
        .bind(self.workspace_id.0)
        .bind(import_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row.filter(|row| row.generation == generation && row.status.is_working())
        else {
            return Ok(());
        };
        let phase = if row.status == RecordImportStatus::Previewing {
            RecordImportPhase::Preview
        } else {
            RecordImportPhase::Import
        };
        let content: Option<String> = sqlx::query_scalar(
            "SELECT content FROM record_imports WHERE workspace_id = $1 AND id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(import_id)
        .fetch_one(&self.pool)
        .await?;
        let actor = AuthorizationActor {
            user_id: row.created_by,
            token_id: row.token_id,
        };
        let repository = self
            .clone()
            .with_authorization_actor(actor)
            .with_audit_context(super::AuditContext {
                actor_user_id: Some(actor.user_id),
                actor_token_id: actor.token_id,
                request_id: Uuid::new_v4(),
                correlation_id: import_id,
                action: IMPORT_AUDIT_ACTION.to_owned(),
                authorization_scope: json!({ "permission": attricat_domain::permissions::Permission::RecordsWrite }),
                target: json!({ "type": "record_import", "id": import_id }),
                metadata: json!({ "record_import_id": import_id }),
                agent: None,
            });
        let outcome =
            planner::ImportRun::prepare(&repository, &row, phase, content.as_deref()).await?;
        let run = match outcome {
            Ok(run) => run,
            Err(failure) => return self.fail_import(&row, phase, failure).await,
        };
        run.execute().await
    }

    /// Ends a phase that cannot run: a preview returns to its upload so the
    /// mapping can change, and an import fails.
    async fn fail_import(
        &self,
        row: &ImportRow,
        phase: RecordImportPhase,
        failure: RecordImportIssue,
    ) -> Result<(), RepositoryError> {
        let (status, content) = match phase {
            RecordImportPhase::Preview => (RecordImportStatus::Uploaded, "content"),
            RecordImportPhase::Import => (RecordImportStatus::Failed, "NULL"),
        };
        let mut transaction = self.pool.begin().await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE record_imports SET status = $4, content = {content}, failure_code = $5, failure_message = $6, updated_at = now(), completed_at = CASE WHEN $4 = 'failed' THEN now() END WHERE workspace_id = $1 AND id = $2 AND generation = $3 AND status IN ('previewing', 'queued', 'running')"
        )))
        .bind(self.workspace_id.0)
        .bind(row.id)
        .bind(row.generation)
        .bind(status.as_str())
        .bind(&failure.code)
        .bind(&failure.message)
        .execute(&mut *transaction)
        .await?;
        self.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Marks an import whose task ran out of retries as failed.
    pub async fn dead_letter_record_import(&self, import_id: Uuid) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query(
            "UPDATE record_imports SET status = CASE WHEN status = 'previewing' THEN 'uploaded' ELSE 'failed' END, content = CASE WHEN status = 'previewing' THEN content END, failure_code = $3, failure_message = $4, updated_at = now(), completed_at = CASE WHEN status = 'previewing' THEN NULL ELSE now() END WHERE workspace_id = $1 AND id = $2 AND status IN ('previewing', 'queued', 'running')",
        )
        .bind(self.workspace_id.0)
        .bind(import_id)
        .bind(super::ErrorCode::InternalError.as_str())
        .bind("the import stopped after repeated failures")
        .execute(&mut *transaction)
        .await?;
        self.ensure_task_fence(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }
}

/// The import a `record_import.v1` task payload names.
pub fn record_import_task_id(payload: &Value) -> Option<Uuid> {
    super::tasks::task_payload_id(payload, IMPORT_ID_KEY)
}

/// Issues kept with an import, at most [`MAX_RECORD_IMPORT_ISSUES`].
fn bounded_issues(mut issues: Vec<RecordImportIssue>, kept: usize) -> Vec<RecordImportIssue> {
    issues.truncate(MAX_RECORD_IMPORT_ISSUES.saturating_sub(kept));
    issues
}

/// The default context's ID, or the context a column names.
pub(super) fn context_id(
    contexts: &ContextTree,
    code: Option<&str>,
) -> Result<Uuid, RepositoryError> {
    let code = code.unwrap_or(DEFAULT_CONTEXT_CODE);
    contexts
        .nodes()
        .iter()
        .find(|node| node.code == code)
        .map(|node| node.id)
        .ok_or(RepositoryError::InvalidContext)
}

/// Columns by attribute code, for pointing an issue at a column.
fn columns_by_attribute(mapping: &RecordImportMapping) -> HashMap<&str, usize> {
    let mut columns = HashMap::new();
    for column in &mapping.columns {
        let default = column
            .context_code
            .as_deref()
            .is_none_or(|context| context == DEFAULT_CONTEXT_CODE);
        if default || !columns.contains_key(column.attribute_code.as_str()) {
            columns.insert(column.attribute_code.as_str(), column.column);
        }
    }
    columns
}

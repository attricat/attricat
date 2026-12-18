//! Atomic changes across several records.
//!
//! A batch runs ordinary create, update and delete operations, in order, in
//! one transaction. Every operation applies the same validation, locking,
//! status-transition, unique-key and hierarchy rules as its single-record
//! endpoint, and stages its own audit evidence and domain event. Nothing is
//! committed, audited or published unless every operation succeeds.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attricat_domain::permissions::Permission;
use serde_json::{Value, json};
use uuid::Uuid;

use super::record_commands::{ChosenIdRecordCreate, CreateFileValues};
use super::{AttricatRepository, AuthorizationActor, RepositoryError, validate_code};
use crate::model::{
    MAX_RECORD_BATCH_OPERATIONS, MAX_RECORD_BATCH_VALUES, RecordBatchOperation,
    RecordBatchOperationResult, RecordBatchRequest, RecordBatchResponse, SearchBlueprint,
    UpdateRecordFormRequest,
};

/// How many times a batch runs when it keeps being chosen as a deadlock's victim.
const MAX_BATCH_DEADLOCK_ATTEMPTS: u32 = 3;
/// The batch memo slot of whether a create's chosen ID was taken when the
/// batch began.
const CHOSEN_ID_TAKEN_MEMO: &str = "chosen_id_taken";
/// The records table's primary key, which a create with a chosen ID that a
/// concurrent writer took violates.
const RECORDS_PRIMARY_KEY: &str = "records_pkey";

/// What a lenient batch did: one result per operation, in order, and the
/// repositories that staged the successful ones.
#[derive(Default)]
pub(super) struct LenientBatchOutcome {
    pub results: Vec<Result<RecordBatchOperationResult, RepositoryError>>,
    pub committed: Vec<AttricatRepository>,
}

impl AttricatRepository {
    /// Checks every operation's permission for one principal, and for a
    /// personal API token its live permissions, before a batch runs. Existing
    /// records are checked in one query per permission.
    pub async fn is_authorized_for_record_batch(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        token_id: Option<Uuid>,
        request: &RecordBatchRequest,
    ) -> Result<bool, RepositoryError> {
        let actor = AuthorizationActor { user_id, token_id };
        let mut targets: BTreeMap<Permission, Vec<Uuid>> = BTreeMap::new();
        let mut untargeted = BTreeSet::new();
        for operation in &request.operations {
            match operation.permission() {
                (permission, Some(record_id)) => {
                    targets.entry(permission).or_default().push(record_id);
                }
                (permission, None) => {
                    untargeted.insert(permission);
                }
            }
        }
        let mut connection = self.pool.acquire().await?;
        for permission in untargeted {
            if !Self::principal_may_on(&mut connection, actor, workspace_id, permission, None, None)
                .await?
            {
                return Ok(false);
            }
        }
        for (permission, record_ids) in targets {
            let permitted = Self::principal_record_ids_on(
                &mut connection,
                actor,
                workspace_id,
                permission,
                &record_ids,
            )
            .await?;
            if !record_ids.iter().all(|id| permitted.contains(id)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Applies every operation or none. A failing operation aborts the batch
    /// with [`RepositoryError::RecordBatchOperationFailed`], which names the
    /// operation and keeps its original error. Creates may claim files that
    /// `uploaded_by` staged; without an uploader none may be given.
    pub async fn apply_record_batch(
        &self,
        request: RecordBatchRequest,
        uploaded_by: Option<Uuid>,
    ) -> Result<RecordBatchResponse, RepositoryError> {
        validate_record_batch(&request)?;
        // A batch takes locks over its whole length, so it can lose a deadlock
        // to a single-record write that holds a row it needs while waiting for
        // the event outbox. The transaction rolled back, so it can run again.
        let mut attempts = 0;
        loop {
            attempts += 1;
            match self
                .apply_record_batch_once(request.clone(), uploaded_by)
                .await
            {
                Err(error) if error.is_deadlock() && attempts < MAX_BATCH_DEADLOCK_ATTEMPTS => {
                    tracing::warn!(attempts, "record batch lost a deadlock; retrying");
                }
                result => return result,
            }
        }
    }

    async fn apply_record_batch_once(
        &self,
        request: RecordBatchRequest,
        uploaded_by: Option<Uuid>,
    ) -> Result<RecordBatchResponse, RepositoryError> {
        let operation_count = request.operations.len();
        let batch = self.with_batch_memo();
        let (mut transaction, revisions) = batch.begin_record_batch(&request.operations).await?;
        batch.claim_batch_connection(&transaction, !request.operations.is_empty());
        // Counts each record the batch writes, and those its movements update.
        let repository = batch.tracking_record_mutations();
        let mut results = Vec::with_capacity(operation_count);
        for ((index, operation), revision) in
            request.operations.into_iter().enumerate().zip(revisions)
        {
            let record_id = operation.record_id();
            let failed = |source: RepositoryError| RepositoryError::RecordBatchOperationFailed {
                index,
                record_id,
                source: Box::new(source),
            };
            let result = repository
                .apply_record_batch_operation(
                    &mut transaction,
                    index,
                    operation_count,
                    operation,
                    revision,
                    uploaded_by,
                )
                .await
                .map_err(failed)?;
            results.push(result);
        }
        repository.flush_batch_memo(&mut transaction).await?;
        transaction.commit().await?;
        repository.count_committed_record_mutations();
        Ok(RecordBatchResponse {
            operations: results,
        })
    }

    /// Names the batch's connection in its memo, with the locks
    /// [`Self::begin_record_batch`] took on it.
    pub(super) fn claim_batch_connection(
        &self,
        transaction: &sqlx::PgConnection,
        relationship_locked: bool,
    ) {
        let Some(memo) = self.batch_memo() else {
            return;
        };
        memo.claim(transaction);
        memo.holds_lock(&super::record_commands::record_writes_lock_key(
            self.workspace_id.0,
        ));
        if relationship_locked {
            memo.holds_lock(&super::record_commands::relationship_cardinality_lock_key(
                self.workspace_id.0,
            ));
        }
    }

    /// Writes what the batch's operations staged in its memo: their usage
    /// change, audit events and domain events, in operation order.
    pub(super) async fn flush_batch_memo(
        &self,
        transaction: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    ) -> Result<(), RepositoryError> {
        let Some(memo) = self.batch_memo() else {
            return Ok(());
        };
        let (records, audit_events, domain_events) = memo.take_staged();
        super::usage::add_usage_change(transaction, self.workspace_id.0, records, 0).await?;
        super::insert_audit_events(transaction, &audit_events).await?;
        self.insert_domain_events(transaction, domain_events).await
    }

    /// Opens a batch's transaction, takes the locks single-record writes
    /// take in the same order, and resolves each create's revision.
    pub(super) async fn begin_record_batch(
        &self,
        operations: &[RecordBatchOperation],
    ) -> Result<
        (
            sqlx::Transaction<'static, sqlx::Postgres>,
            Vec<Option<Result<(Uuid, i64), RepositoryError>>>,
        ),
        RepositoryError,
    > {
        let mut transaction = self.pool.begin().await?;
        // Lock order matches single-record writes: the workspace relationship
        // lock first, then record rows in ID order, so concurrent batches that
        // touch the same records cannot deadlock. Besides relationship
        // values, a create or status write that applies movements and the
        // delete of an owner take the relationship lock too, after their
        // record rows, so every non-empty batch takes it up front.
        if !operations.is_empty() {
            self.lock_relationship_cardinality_writes(&mut transaction)
                .await?;
        }
        let mut existing: Vec<_> = operations
            .iter()
            .filter(|operation| !matches!(operation, RecordBatchOperation::Create { .. }))
            .filter_map(RecordBatchOperation::record_id)
            .collect();
        existing.sort();
        super::record_commands::lock_record_writes(&mut transaction, self.workspace_id.0, false)
            .await?;
        sqlx::query(
            "SELECT id FROM records WHERE workspace_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE",
        )
        .bind(self.workspace_id.0)
        .bind(&existing)
        .execute(&mut *transaction)
        .await?;
        if let Some(memo) = self.batch_memo() {
            self.prepare_batch_memo(&mut transaction, memo, operations, &existing)
                .await?;
        }
        // Creates resolve their revision once, here, so the counters locked
        // below are exactly the ones they number. A create on a missing
        // revision fails when its turn comes, after the operations before it.
        let mut resolved: HashMap<(&str, Option<i64>), (Uuid, i64)> = HashMap::new();
        let mut revisions = Vec::with_capacity(operations.len());
        for operation in operations {
            revisions.push(match operation {
                RecordBatchOperation::Create { blueprint, .. } => {
                    let key = (blueprint.code.as_str(), blueprint.version);
                    Some(match resolved.get(&key) {
                        Some(revision) => Ok(*revision),
                        None => {
                            let revision = self
                                .batch_blueprint_revision(&mut transaction, blueprint)
                                .await;
                            if let Ok(found) = &revision {
                                resolved.insert(key, *found);
                            }
                            revision
                        }
                    })
                }
                _ => None,
            });
        }
        // Creates on several blueprints would otherwise lock their counters in
        // operation order, and two batches in opposite orders would deadlock.
        let created: Vec<_> = revisions
            .iter()
            .filter_map(|revision| revision.as_ref()?.as_ref().ok().copied())
            .collect();
        self.lock_generated_sequences_in(&mut transaction, &created)
            .await?;
        Ok((transaction, revisions))
    }

    /// Runs a batch's operations in order inside `transaction`, each in its
    /// own savepoint: a failing operation is undone and reported in its
    /// place, and the others still apply. A deadlock or lost task lease ends
    /// the whole batch, which can then run again. The caller commits or
    /// rolls back; after a commit, call
    /// [`Self::count_committed_record_mutations`] on each returned
    /// repository of a successful operation.
    pub(super) async fn apply_record_batch_operations_leniently(
        &self,
        transaction: &mut sqlx::Transaction<'static, sqlx::Postgres>,
        operations: Vec<RecordBatchOperation>,
        revisions: Vec<Option<Result<(Uuid, i64), RepositoryError>>>,
    ) -> Result<LenientBatchOutcome, RepositoryError> {
        let operation_count = operations.len();
        let mut outcome = LenientBatchOutcome::default();
        self.claim_batch_connection(transaction, operation_count > 0);
        for ((index, operation), revision) in operations.into_iter().enumerate().zip(revisions) {
            let repository = self.tracking_record_mutations();
            let memo_savepoint = self
                .batch_memo()
                .map(super::batch_memo::BatchMemo::savepoint);
            let mut savepoint = sqlx::Acquire::begin(&mut **transaction).await?;
            let result = repository
                .apply_record_batch_operation(
                    &mut savepoint,
                    index,
                    operation_count,
                    operation,
                    revision,
                    None,
                )
                .await;
            match result {
                Ok(result) => {
                    savepoint.commit().await?;
                    outcome.results.push(Ok(result));
                    outcome.committed.push(repository);
                }
                Err(error)
                    if error.is_deadlock()
                        || matches!(error, RepositoryError::Task(_))
                        || matches!(error, RepositoryError::Database(sqlx::Error::Io(_))) =>
                {
                    return Err(error);
                }
                Err(error) => {
                    savepoint.rollback().await?;
                    if let (Some(memo), Some(memo_savepoint)) = (self.batch_memo(), memo_savepoint)
                    {
                        memo.rollback_to(memo_savepoint);
                    }
                    outcome.results.push(Err(error));
                }
            }
        }
        self.flush_batch_memo(transaction).await?;
        Ok(outcome)
    }

    async fn apply_record_batch_operation(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        index: usize,
        operation_count: usize,
        operation: RecordBatchOperation,
        revision: Option<Result<(Uuid, i64), RepositoryError>>,
        uploaded_by: Option<Uuid>,
    ) -> Result<RecordBatchOperationResult, RepositoryError> {
        Ok(match operation {
            RecordBatchOperation::Create {
                record_id,
                blueprint: _,
                values,
                files,
                system_tags,
                system_metadata,
            } => {
                let files = CreateFileValues::staged(files, uploaded_by)?;
                // A generated ID is new; a chosen one the batch checked when
                // it began is taken only if it was then (one a concurrent
                // writer takes since then fails on the primary key below).
                let taken = match record_id {
                    None => false,
                    Some(record_id) => match self
                        .batch_memo()
                        .and_then(|memo| memo.cached::<bool>(CHOSEN_ID_TAKEN_MEMO, &record_id))
                    {
                        Some(taken) => taken,
                        None => {
                            sqlx::query_scalar::<_, bool>(
                                // no-workspace-filter: record ids are global primary keys, so a chosen id must be free in every workspace
                                "SELECT EXISTS (SELECT 1 FROM records WHERE id = $1)",
                            )
                            .bind(record_id)
                            .fetch_one(&mut **transaction)
                            .await?
                        }
                    },
                };
                let record_id = record_id.unwrap_or_else(Uuid::new_v4);
                if taken {
                    return Err(RepositoryError::RecordIdTaken(record_id));
                }
                let (blueprint_id, blueprint_version) =
                    revision.expect("creates resolve their revision before the batch runs")?;
                let repository = self.for_batch_operation(index, operation_count, record_id);
                let (record, changes, event) = repository
                    .create_record_in_transaction(
                        transaction,
                        ChosenIdRecordCreate {
                            record_id,
                            blueprint_id,
                            blueprint_version,
                            values,
                            files,
                            system_tags,
                            system_metadata,
                            host_sample_marker: false,
                        },
                    )
                    .await
                    // A concurrent writer can take the ID after the check.
                    .map_err(|error| match error {
                        RepositoryError::Database(sqlx::Error::Database(database))
                            if database.constraint() == Some(RECORDS_PRIMARY_KEY) =>
                        {
                            RepositoryError::RecordIdTaken(record_id)
                        }
                        error => error,
                    })?;
                repository
                    .stage_record_mutation(transaction, changes, event)
                    .await?;
                RecordBatchOperationResult::Create { record }
            }
            RecordBatchOperation::Update {
                record_id,
                expected_updated_at,
                values,
                relationships,
                remove_values,
                system_tags,
                system_metadata,
            } => {
                let repository = self.for_batch_operation(index, operation_count, record_id);
                let (record, changes, event) = repository
                    .update_record_in_transaction(
                        transaction,
                        record_id,
                        UpdateRecordFormRequest {
                            expected_updated_at,
                            values,
                            relationships,
                            remove_values,
                            system_tags,
                            system_metadata,
                        },
                    )
                    .await?;
                repository
                    .stage_record_mutation(transaction, changes, event)
                    .await?;
                RecordBatchOperationResult::Update { record }
            }
            RecordBatchOperation::Delete {
                record_id,
                expected_updated_at,
            } => {
                let repository = self.for_batch_operation(index, operation_count, record_id);
                let (changes, event) = repository
                    .delete_record_in_transaction(transaction, record_id, expected_updated_at)
                    .await?;
                if let Some(memo) = self.batch_memo() {
                    memo.forget_targets();
                }
                repository
                    .stage_record_mutation(transaction, changes, event)
                    .await?;
                RecordBatchOperationResult::Delete { record_id }
            }
        })
    }

    /// Reads, once for the batch, what its operations would each read: which
    /// updated records have attributes of their own, and which chosen IDs
    /// of its creates are taken.
    async fn prepare_batch_memo(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        memo: &super::batch_memo::BatchMemo,
        operations: &[RecordBatchOperation],
        existing: &[Uuid],
    ) -> Result<(), RepositoryError> {
        if !existing.is_empty() {
            // The batch holds these rows locked; an operation can change
            // neither their revision nor (no batch operation publishes)
            // their publications.
            let rows = sqlx::query_as::<_, (Uuid, Uuid, i64, bool, bool, bool)>(
                r#"SELECT e.id, e.blueprint_id, e.blueprint_version,
                          EXISTS (SELECT 1 FROM attributes a WHERE a.workspace_id = e.workspace_id AND a.record_id = e.id AND a.deleted_at IS NULL),
                          EXISTS (SELECT 1 FROM record_channel_publications p WHERE p.workspace_id = e.workspace_id AND p.record_id = e.id AND p.published_at IS NOT NULL),
                          EXISTS (SELECT 1 FROM record_approvals ap WHERE ap.workspace_id = e.workspace_id AND ap.record_id = e.id AND ap.ended_at IS NULL)
                   FROM records e WHERE e.workspace_id = $1 AND e.id = ANY($2) AND e.deleted_at IS NULL"#,
            )
            .bind(self.workspace_id.0)
            .bind(existing)
            .fetch_all(&mut **transaction)
            .await?;
            let mut by_blueprint: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
            for (record_id, blueprint_id, blueprint_version, own_attributes, published, approved) in
                rows
            {
                memo.cache(
                    super::status::NO_ACTIVE_APPROVALS_MEMO,
                    &record_id,
                    !approved,
                );
                memo.cache(
                    super::write_context::OWN_ATTRIBUTE_RECORDS_MEMO,
                    &record_id,
                    own_attributes,
                );
                memo.cache(
                    super::batch_memo::EXISTING_RECORD_REVISION_MEMO,
                    &record_id,
                    (blueprint_id, blueprint_version),
                );
                memo.cache(
                    super::record_publications::UNPUBLISHED_RECORD_REVISION_MEMO,
                    &record_id,
                    (!published).then_some((blueprint_id, blueprint_version)),
                );
                by_blueprint
                    .entry(blueprint_id)
                    .or_default()
                    .push(record_id);
            }
            for (blueprint_id, records) in by_blueprint {
                memo.cache(
                    super::structural_constraints::BATCH_RECORDS_BY_BLUEPRINT_MEMO,
                    &blueprint_id,
                    records,
                );
            }
        }
        let chosen: Vec<Uuid> = operations
            .iter()
            .filter_map(|operation| match operation {
                RecordBatchOperation::Create {
                    record_id: Some(record_id),
                    ..
                } => Some(*record_id),
                _ => None,
            })
            .collect();
        if !chosen.is_empty() {
            let taken: HashSet<Uuid> = sqlx::query_scalar(
                // no-workspace-filter: record ids are global primary keys, so a chosen id must be free in every workspace
                "SELECT id FROM records WHERE id = ANY($1)",
            )
            .bind(&chosen)
            .fetch_all(&mut **transaction)
            .await?
            .into_iter()
            .collect();
            for record_id in chosen {
                memo.cache(CHOSEN_ID_TAKEN_MEMO, &record_id, taken.contains(&record_id));
            }
        }
        Ok(())
    }

    /// Resolves a published record blueprint revision inside the batch
    /// transaction, so the batch sees one consistent catalog state.
    async fn batch_blueprint_revision(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        blueprint: &SearchBlueprint,
    ) -> Result<(Uuid, i64), RepositoryError> {
        validate_code(&blueprint.code)?;
        sqlx::query_as::<_, (Uuid, i64)>(
            "SELECT id, version FROM blueprints WHERE workspace_id = $1 AND code = $2 AND ($3::bigint IS NULL OR version = $3) AND status = 'published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1",
        )
        .bind(self.workspace_id.0)
        .bind(&blueprint.code)
        .bind(blueprint.version)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(RepositoryError::NotFound("blueprint"))
    }

    /// Each operation is audited against its own record, with the batch
    /// position, while sharing the request and correlation IDs.
    fn for_batch_operation(&self, index: usize, operation_count: usize, record_id: Uuid) -> Self {
        let mut repository = self.clone();
        if let Some(audit) = repository.audit_context.as_mut() {
            audit.target = json!({ "type": "record", "id": record_id });
            if let Value::Object(metadata) = &mut audit.metadata {
                metadata.insert(
                    "batch".to_owned(),
                    json!({ "operation_index": index, "operation_count": operation_count }),
                );
            }
        }
        repository
    }
}

fn validate_record_batch(request: &RecordBatchRequest) -> Result<(), RepositoryError> {
    let operations = &request.operations;
    if operations.is_empty() || operations.len() > MAX_RECORD_BATCH_OPERATIONS {
        return Err(RepositoryError::InvalidRecordBatch(format!(
            "a batch holds 1 to {MAX_RECORD_BATCH_OPERATIONS} operations"
        )));
    }
    if operations
        .iter()
        .map(RecordBatchOperation::value_count)
        .sum::<usize>()
        > MAX_RECORD_BATCH_VALUES
    {
        return Err(RepositoryError::InvalidRecordBatch(format!(
            "a batch writes at most {MAX_RECORD_BATCH_VALUES} values, relationship targets and removals"
        )));
    }
    let mut records = HashSet::new();
    for (index, operation) in operations.iter().enumerate() {
        if let Some(record_id) = operation.record_id()
            && !records.insert(record_id)
        {
            return Err(RepositoryError::InvalidRecordBatch(format!(
                "operation {index} repeats record {record_id}; combine its changes into one operation"
            )));
        }
    }
    Ok(())
}

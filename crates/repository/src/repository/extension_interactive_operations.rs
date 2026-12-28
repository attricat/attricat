//! User-initiated extension operations bound to an explicit record selection.
//!
//! The initiating principal, release, operation, validated input, context and
//! ordered membership are frozen in one transaction. Membership is not an
//! authorization grant: the initiator's current access is checked again by
//! every selection read, catalog write and artifact download.

#[cfg(test)]
use super::RUN_REJECTED_ERROR_CODE;
use super::run_diagnostic_parts;
use attricat_domain::canonical_json::canonical_json_sha256;
use attricat_domain::states::RunStatus;
use sqlx::AssertSqlSafe;
use std::collections::{HashMap, HashSet, hash_map::Entry};

use attricat_domain::model::{Attribute, Record};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    extensions::InteractiveScope,
    persistence_rows::{Db, IntoDomain},
    task_queue::{TaskInsert, TaskKind},
};

use super::{
    AttricatRepository, AuthorizationActor, ClaimedTask, RepositoryError,
    extension_annotations::own_annotations, extension_operations::installed_release_manifest_on,
};
use attricat_domain::permissions::Permission;

/// Completed output remains downloadable for this long.
pub const OPERATION_OUTPUT_RETENTION_DAYS: i64 = 30;
const MAX_CLIENT_IDEMPOTENCY_BYTES: usize = 64;
const MAX_SELECTION_PAGE: u32 = 10;
/// The most records a search run may hold.
pub const MAX_SEARCH_RUN_RECORDS: usize = 50_000;
/// Leaves headroom below the 64 KiB host JSON bound for the page envelope.
const SELECTION_PAGE_BUDGET_BYTES: usize = 60 * 1024;
const MAX_USER_RUNS: i64 = 50;
/// How many relationship values an interactive run may follow from its
/// selection, or from the records that link to it, to read a related record:
/// enough for an order line's product's unit.
pub const MAX_SELECTION_LINK_HOPS: i32 = 3;
/// The most relationship values pointing at a selection that a linked-record
/// check follows. Each read re-runs the check, so past this a run reads only
/// its selected records rather than scan every link on each read.
pub const MAX_SELECTION_LINK_ANCHORS: i64 = 10_000;

/// Whether a record is linked from an interactive run's selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionLink {
    Linked,
    NotLinked,
    /// More than [`MAX_SELECTION_LINK_ANCHORS`] values point at the selection.
    TooManyLinks,
}
/// Safe failure code for an initiator who lost access to the workspace.
pub const INITIATOR_ACCESS_REVOKED: &str = "initiator_access_revoked";

#[derive(Clone, Debug)]
pub struct StartInteractiveOperation {
    pub extension_id: String,
    pub contribution_id: String,
    /// Resolved by the HTTP broker from the authorized contribution.
    pub expected_release_id: Uuid,
    pub operation_id: String,
    pub input: Value,
    pub idempotency_key: String,
    pub record_ids: Vec<Uuid>,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub context_id: Option<Uuid>,
    pub actor: AuthorizationActor,
    /// The media types the starting action accepts; a file is required when
    /// there are any and refused otherwise.
    pub accepts: Vec<String>,
    /// A file the actor uploaded for this extension, to become the run's input.
    pub input_file_id: Option<Uuid>,
}

/// The run scope enforced by host calls for an interactive run.
#[derive(Clone, Debug)]
pub struct InteractiveRunScope {
    pub actor: AuthorizationActor,
    pub scope: InteractiveScope,
    pub record_ids: Vec<Uuid>,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub context_id: Option<Uuid>,
}

#[derive(Clone, Debug, FromRow)]
struct InteractiveRunRow {
    id: Uuid,
    extension_id: String,
    contribution_id: Option<String>,
    operation_id: String,
    actor_user_id: Option<Uuid>,
    #[sqlx(try_from = "String")]
    status: RunStatus,
    cancellation_requested: bool,
    lifecycle_started: bool,
    attempts: i32,
    progress: Value,
    last_error_code: Option<String>,
    last_error_message: Option<String>,
    outputs_expired: bool,
    selection_blueprint_id: Option<Uuid>,
    selection_blueprint_version: Option<i64>,
    selection_context_id: Option<Uuid>,
    selection_scope: String,
    selection_count: i64,
    created_at: DateTime<Utc>,
    completed_at: Option<DateTime<Utc>>,
    cancelled_at: Option<DateTime<Utc>>,
}

/// Execution status of an interactive run. The extension's domain outcome is
/// reported separately, in its progress.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InteractiveRunStatus {
    Queued,
    Running,
    Cancelling,
    Cancelled,
    Completed,
    Failed,
}

/// Why a [`InteractiveRunStatus::Failed`] run failed, safe to show its user.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InteractiveRunFailure {
    /// The initiator lost access to the workspace while the run was queued.
    AccessRevoked,
    ExtensionFailed,
}

/// End-user projection of an interactive run. It omits input, configuration,
/// checkpoints, storage keys and component diagnostics, except the text
/// message of a rejection that failed the run, which the component wrote for
/// the person who started it.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct InteractiveRun {
    pub id: Uuid,
    pub extension_id: String,
    pub contribution_id: Option<String>,
    pub operation_id: String,
    #[serde(skip)]
    pub actor_user_id: Option<Uuid>,
    pub status: InteractiveRunStatus,
    pub progress: Value,
    pub failure: Option<InteractiveRunFailure>,
    /// Why an `extension_failed` run failed: the extension's own message, or
    /// the stored diagnostic, with the extension's secret values removed.
    pub failure_message: Option<String>,
    pub can_cancel: bool,
    pub scope: InteractiveScope,
    pub selection_count: i64,
    pub blueprint_id: Option<Uuid>,
    pub blueprint_version: Option<i64>,
    pub context_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    pub outputs_expire_at: Option<DateTime<Utc>>,
    pub outputs_expired: bool,
}

#[derive(Clone, Debug, FromRow, Serialize, schemars::JsonSchema)]
pub struct InteractiveRunArtifact {
    pub id: Uuid,
    pub name: Option<String>,
    pub media_type: String,
    pub content_length: i64,
    pub completed_at: Option<DateTime<Utc>>,
}

impl From<InteractiveRunRow> for InteractiveRun {
    fn from(row: InteractiveRunRow) -> Self {
        let started = row.lifecycle_started || row.attempts > 0;
        let status = match row.status {
            RunStatus::Completed => InteractiveRunStatus::Completed,
            RunStatus::Cancelled => InteractiveRunStatus::Cancelled,
            RunStatus::DeadLetter => InteractiveRunStatus::Failed,
            _ if row.cancellation_requested => InteractiveRunStatus::Cancelling,
            RunStatus::Leased => InteractiveRunStatus::Running,
            _ if started => InteractiveRunStatus::Running,
            _ => InteractiveRunStatus::Queued,
        };
        let failure = (status == InteractiveRunStatus::Failed).then_some(
            match row.last_error_code.as_deref() {
                Some(INITIATOR_ACCESS_REVOKED) => InteractiveRunFailure::AccessRevoked,
                _ => InteractiveRunFailure::ExtensionFailed,
            },
        );
        let failure_message = (failure == Some(InteractiveRunFailure::ExtensionFailed))
            .then(|| run_diagnostic_parts(None, row.last_error_message.clone()).1)
            .flatten();
        Self {
            id: row.id,
            extension_id: row.extension_id,
            contribution_id: row.contribution_id,
            operation_id: row.operation_id,
            actor_user_id: row.actor_user_id,
            can_cancel: matches!(
                status,
                InteractiveRunStatus::Queued | InteractiveRunStatus::Running
            ),
            status,
            progress: row.progress,
            failure,
            failure_message,
            scope: stored_scope(&row.selection_scope),
            selection_count: row.selection_count,
            blueprint_id: row.selection_blueprint_id,
            blueprint_version: row.selection_blueprint_version,
            context_id: row.selection_context_id,
            created_at: row.created_at,
            outputs_expire_at: (status == InteractiveRunStatus::Completed)
                .then_some(row.completed_at)
                .flatten()
                .map(|at| at + Duration::days(OPERATION_OUTPUT_RETENTION_DAYS)),
            completed_at: row.completed_at,
            cancelled_at: row.cancelled_at,
            outputs_expired: row.outputs_expired,
        }
    }
}

/// A run's stored scope. Anything but the widening value reads as the narrower
/// selection scope.
fn stored_scope(value: &str) -> InteractiveScope {
    InteractiveScope::parse(value).unwrap_or_default()
}

type RunScopeRow = (
    String,
    String,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<i64>,
    Option<Uuid>,
);

const RUN_COLUMNS: &str = "r.id,r.extension_id,r.contribution_id,r.operation_id,r.actor_user_id,r.status,r.cancellation_requested,r.lifecycle_started,r.attempts,r.progress,r.last_error_code,r.last_error_message,r.outputs_expired,r.selection_blueprint_id,r.selection_blueprint_version,r.selection_context_id,r.selection_scope,(SELECT COUNT(*) FROM extension_operation_run_records m WHERE m.operation_run_id=r.id) AS selection_count,r.created_at,r.completed_at,r.cancelled_at";

fn request_digest(input: &StartInteractiveOperation) -> String {
    let mut canonical = json!({
        "contribution_id": input.contribution_id,
        "operation_id": input.operation_id,
        "input": input.input,
        "record_ids": input.record_ids,
        "blueprint_id": input.blueprint_id,
        "blueprint_version": input.blueprint_version,
        "context_id": input.context_id,
    });
    if let Some(file_id) = input.input_file_id {
        canonical["input_file_id"] = json!(file_id);
    }
    canonical_json_sha256(&canonical).expect("request digest serializes")
}

impl AttricatRepository {
    /// A repository for one interactive run's host calls: catalog effects are
    /// bounded by the initiator's live grants and attributed to that user.
    pub fn for_interactive_run(
        &self,
        extension_id: &str,
        run_id: Uuid,
        scope: &InteractiveRunScope,
    ) -> Self {
        let mut repository = self.clone().with_authorization_actor(scope.actor);
        repository.actor_may_create_records = scope.scope == InteractiveScope::Blueprint;
        repository.audit_context = Some(super::AuditContext {
            actor_user_id: Some(scope.actor.user_id),
            actor_token_id: scope.actor.token_id,
            request_id: Uuid::new_v4(),
            correlation_id: run_id,
            action: "attricat.extensions.operations.write".to_owned(),
            authorization_scope: json!({
                "extension_id": extension_id,
                "operation_run_id": run_id,
                "invocation": "interactive",
            }),
            target: json!({"type": "extension_operation_run", "id": run_id}),
            metadata: json!({"extension_id": extension_id, "operation_run_id": run_id}),
            agent: None,
        });
        repository.for_extension(extension_id)
    }

    /// Starts, or returns the identical retry of, an interactive run. The whole
    /// selection is rejected if the actor cannot read any one record.
    pub async fn start_interactive_extension_operation(
        &self,
        input: StartInteractiveOperation,
    ) -> Result<Uuid, RepositoryError> {
        self.start_interactive_operation_attempt(input, false).await
    }

    async fn start_interactive_operation_attempt(
        &self,
        input: StartInteractiveOperation,
        retried: bool,
    ) -> Result<Uuid, RepositoryError> {
        if input.idempotency_key.is_empty()
            || input.idempotency_key.len() > MAX_CLIENT_IDEMPOTENCY_BYTES
            || !input.idempotency_key.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(RepositoryError::InvalidExtension(format!(
                "idempotency key must be 1-{MAX_CLIENT_IDEMPOTENCY_BYTES} visible ASCII bytes"
            )));
        }
        let digest = request_digest(&input);
        // Keys are scoped to the initiator: two users never share a run.
        let stored_key = format!(
            "interactive:{}:{}",
            input.actor.user_id, input.idempotency_key
        );
        let mut transaction = self.pool.begin().await?;
        // The manifest is read once the lock is held: joined here, a release
        // changed while waiting for it would match no row.
        let row: Option<(Uuid, Value)> = sqlx::query_as(
            concat!("SELECT i.installed_release_id, i.configuration FROM extension_installations i JOIN workspaces w ON w.id=i.workspace_id WHERE i.workspace_id=$1 AND i.extension_id=$2 AND i.state='enabled' AND ", crate::repository::workspace_admits_installation!(), " FOR SHARE OF i"),
        )
        .bind(self.workspace_id.0)
        .bind(&input.extension_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some((release, configuration)) = row else {
            return Err(RepositoryError::NotFound("enabled extension installation"));
        };
        if release != input.expected_release_id {
            return Err(RepositoryError::InvalidExtension(
                "extension release changed; reopen the action".into(),
            ));
        }
        // The key names one request whichever operation it targets; the
        // digest (which covers the operation) detects a changed request.
        let existing: Option<(Uuid, Option<String>)> = sqlx::query_as(
            "SELECT id, request_digest FROM extension_operation_runs WHERE workspace_id=$1 AND extension_id=$2 AND installed_release_id=$3 AND idempotency_key=$4 AND invocation='interactive'",
        )
        .bind(self.workspace_id.0)
        .bind(&input.extension_id)
        .bind(release)
        .bind(&stored_key)
        .fetch_optional(&mut *transaction)
        .await?;
        if let Some((id, stored_digest)) = existing {
            transaction.commit().await?;
            return if stored_digest.as_deref() == Some(digest.as_str()) {
                Ok(id)
            } else {
                Err(RepositoryError::IdempotencyKeyReused)
            };
        }
        let manifest = installed_release_manifest_on(&mut transaction, release).await?;
        let operation = manifest
            .server
            .as_ref()
            .and_then(|server| {
                server
                    .operations
                    .iter()
                    .find(|operation| operation.id == input.operation_id)
            })
            .ok_or(RepositoryError::NotFound("extension operation"))?;
        let interactive = operation.interactive.as_ref().ok_or_else(|| {
            RepositoryError::InvalidExtension("operation is not exposed for interactive use".into())
        })?;
        match interactive.scope {
            InteractiveScope::Selection => {
                let unique = input.record_ids.iter().collect::<HashSet<_>>().len();
                if input.record_ids.is_empty()
                    || input.record_ids.len() > interactive.max_selection as usize
                    || unique != input.record_ids.len()
                {
                    return Err(RepositoryError::InvalidExtension(format!(
                        "selection must contain 1-{} unique records",
                        interactive.max_selection
                    )));
                }
            }
            InteractiveScope::Blueprint if !input.record_ids.is_empty() => {
                return Err(RepositoryError::InvalidExtension(
                    "a blueprint operation selects no records".into(),
                ));
            }
            InteractiveScope::Blueprint => {}
            InteractiveScope::Search => {
                if input.record_ids.len() > MAX_SEARCH_RUN_RECORDS {
                    return Err(RepositoryError::ExtensionRunSearchTooLarge {
                        max: MAX_SEARCH_RUN_RECORDS,
                    });
                }
            }
        }
        if input.accepts.is_empty() == input.input_file_id.is_some() {
            return Err(RepositoryError::InvalidExtension(
                "an action sends a file exactly when it accepts one".into(),
            ));
        }
        if serde_json::to_vec(&input.input).map_or(true, |bytes| {
            bytes.len() > operation.max_request_bytes as usize
        }) || !input.input.is_object()
        {
            return Err(RepositoryError::InvalidExtension(
                "operation input exceeds its declared bound".into(),
            ));
        }
        if let Some(context_id) = input.context_id {
            // The share lock serializes with `delete_context`, which refuses
            // to delete a context that an active run reads from.
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM attribute_contexts WHERE id=$1 AND workspace_id=$2 FOR SHARE",
            )
            .bind(context_id)
            .bind(self.workspace_id.0)
            .fetch_optional(&mut *transaction)
            .await?;
            if exists.is_none() {
                return Err(RepositoryError::InvalidContext);
            }
        }
        match interactive.scope {
            InteractiveScope::Selection => {
                let members: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
                    "SELECT id, blueprint_id, blueprint_version FROM records WHERE workspace_id=$1 AND id = ANY($2) AND deleted_at IS NULL",
                )
                .bind(self.workspace_id.0)
                .bind(&input.record_ids)
                .fetch_all(&mut *transaction)
                .await?;
                if members.len() != input.record_ids.len()
                    || members.iter().any(|(_, blueprint_id, version)| {
                        *blueprint_id != input.blueprint_id || *version != input.blueprint_version
                    })
                {
                    return Err(RepositoryError::InvalidExtension(
                        "selection must contain saved records from one blueprint revision".into(),
                    ));
                }
                self.ensure_principal_may(
                    &mut transaction,
                    input.actor,
                    Permission::RecordsRead,
                    &input.record_ids,
                )
                .await?;
            }
            // Unreadable records are left out below instead of refused.
            InteractiveScope::Search => {}
            InteractiveScope::Blueprint => {
                let published: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM blueprints WHERE id=$1 AND version=$2 AND workspace_id=$3 AND status='published' AND kind='record' AND deleted_at IS NULL)",
                )
                .bind(input.blueprint_id)
                .bind(input.blueprint_version)
                .bind(self.workspace_id.0)
                .fetch_one(&mut *transaction)
                .await?;
                if !published {
                    return Err(RepositoryError::InvalidExtension(
                        "a blueprint operation needs a published blueprint revision".into(),
                    ));
                }
                // The run may create records, so only someone who could create
                // them may start it. Only a workspace grant covers an ID that
                // does not exist, and this one never will.
                self.ensure_principal_may(
                    &mut transaction,
                    input.actor,
                    Permission::RecordsWrite,
                    &[Uuid::new_v4()],
                )
                .await?;
            }
        }
        // A search run keeps the blueprint's records its initiator may read, in
        // the search's order; those deleted since the search are left out.
        let member_ids = if interactive.scope == InteractiveScope::Search {
            let live: HashSet<Uuid> = sqlx::query_scalar(
                "SELECT id FROM records WHERE workspace_id=$1 AND id = ANY($2) AND blueprint_id=$3 AND deleted_at IS NULL",
            )
            .bind(self.workspace_id.0)
            .bind(&input.record_ids)
            .bind(input.blueprint_id)
            .fetch_all(&mut *transaction)
            .await?
            .into_iter()
            .collect();
            let readable = Self::principal_record_ids_on(
                &mut transaction,
                input.actor,
                self.workspace_id.0,
                Permission::RecordsRead,
                &input.record_ids,
            )
            .await?;
            let mut seen = HashSet::new();
            input
                .record_ids
                .iter()
                .copied()
                .filter(|id| live.contains(id) && readable.contains(id) && seen.insert(*id))
                .collect()
        } else {
            input.record_ids.clone()
        };
        if let Some(file_id) = input.input_file_id {
            let media_type: Option<String> = sqlx::query_scalar(
                "SELECT mime_type FROM files WHERE id=$1 AND workspace_id=$2 AND extension_input_user_id=$3 AND extension_input_extension_id=$4 AND status='ready' AND deleted_at IS NULL AND attachment_expires_at > now() FOR SHARE",
            )
            .bind(file_id)
            .bind(self.workspace_id.0)
            .bind(input.actor.user_id)
            .bind(&input.extension_id)
            .fetch_optional(&mut *transaction)
            .await?;
            if !media_type.is_some_and(|media_type| input.accepts.contains(&media_type)) {
                return Err(RepositoryError::ExtensionInputFileUnavailable);
            }
        }
        let id = Uuid::new_v4();
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO extension_operation_runs(id,workspace_id,extension_id,installed_release_id,abi_version,operation_id,actor_user_id,actor_token_id,configuration_snapshot,input,idempotency_key,invocation,contribution_id,selection_blueprint_id,selection_blueprint_version,selection_context_id,request_digest,selection_scope) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'interactive',$12,$13,$14,$15,$16,$17) ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(id)
        .bind(self.workspace_id.0)
        .bind(&input.extension_id)
        .bind(release)
        .bind(crate::extensions::SUPPORTED_HOST_API)
        .bind(&input.operation_id)
        .bind(input.actor.user_id)
        .bind(input.actor.token_id)
        .bind(configuration)
        .bind(&input.input)
        .bind(&stored_key)
        .bind(&input.contribution_id)
        .bind(input.blueprint_id)
        .bind(input.blueprint_version)
        .bind(input.context_id)
        .bind(&digest)
        .bind(interactive.scope.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(run_id) = inserted else {
            // A concurrent submission with the same key won a unique index;
            // one retry returns its run or reports the key as reused. If the
            // key is still taken, it collides with a non-interactive run
            // (administrative keys are free-form), which no lookup here sees.
            transaction.rollback().await?;
            if retried {
                return Err(RepositoryError::IdempotencyKeyReused);
            }
            return Box::pin(self.start_interactive_operation_attempt(input, true)).await;
        };
        if let Some(file_id) = input.input_file_id {
            self.attach_extension_operation_input_file(
                &mut transaction,
                run_id,
                &input.extension_id,
                release,
                &json!({ "input_file_id": file_id }),
            )
            .await?;
        }
        // Positions are zero-based, in request order.
        sqlx::query(
            "INSERT INTO extension_operation_run_records(operation_run_id,workspace_id,position,record_id) SELECT $1,$2,(selection.ordinality-1)::int,selection.record_id FROM unnest($3::uuid[]) WITH ORDINALITY AS selection(record_id,ordinality)",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .bind(&member_ids)
        .execute(&mut *transaction)
        .await?;
        self.enqueue_task(
            &mut transaction,
            TaskInsert {
                workspace_id: self.workspace_id.0,
                kind: TaskKind::ExtensionOperationRunV1,
                subject_id: run_id,
                generation: 0,
                payload: json!({}),
                correlation_id: self
                    .audit_context
                    .as_ref()
                    .map(|audit| audit.correlation_id),
                causation_id: None,
            },
        )
        .await?;
        self.write_audit_event(&mut transaction).await?;
        transaction.commit().await?;
        Ok(run_id)
    }

    /// The initiator's recent interactive runs, newest first, whose whole
    /// selection they can still read; like the detail view, a run with any
    /// unreadable member is hidden.
    pub async fn interactive_extension_runs(
        &self,
        actor: AuthorizationActor,
        extension_id: Option<&str>,
    ) -> Result<Vec<InteractiveRun>, RepositoryError> {
        let rows: Vec<InteractiveRunRow> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT {RUN_COLUMNS} FROM extension_operation_runs r WHERE r.workspace_id=$1 AND r.invocation='interactive' AND r.actor_user_id=$2 AND ($3::text IS NULL OR r.extension_id=$3) ORDER BY r.created_at DESC, r.id DESC LIMIT $4"
        )))
        .bind(self.workspace_id.0)
        .bind(actor.user_id)
        .bind(extension_id)
        .bind(MAX_USER_RUNS)
        .fetch_all(&self.pool)
        .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        // A search run already left out what its initiator could not read.
        let run_ids: Vec<Uuid> = rows
            .iter()
            .filter(|row| stored_scope(&row.selection_scope) != InteractiveScope::Search)
            .map(|row| row.id)
            .collect();
        let mut connection = self.pool.acquire().await?;
        let members: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT operation_run_id, record_id FROM extension_operation_run_records WHERE workspace_id=$1 AND operation_run_id = ANY($2)",
        )
        .bind(self.workspace_id.0)
        .bind(&run_ids)
        .fetch_all(&mut *connection)
        .await?;
        let record_ids: Vec<Uuid> = members
            .iter()
            .map(|(_, record_id)| *record_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let readable = Self::principal_record_ids_on(
            &mut connection,
            actor,
            self.workspace_id.0,
            Permission::RecordsRead,
            &record_ids,
        )
        .await?;
        let hidden: HashSet<Uuid> = members
            .iter()
            .filter(|(_, record_id)| !readable.contains(record_id))
            .map(|(run_id, _)| *run_id)
            .collect();
        Ok(rows
            .into_iter()
            .filter(|row| !hidden.contains(&row.id))
            .map(Into::into)
            .collect())
    }

    pub async fn interactive_extension_run(
        &self,
        run_id: Uuid,
    ) -> Result<Option<InteractiveRun>, RepositoryError> {
        let row: Option<InteractiveRunRow> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT {RUN_COLUMNS} FROM extension_operation_runs r WHERE r.id=$1 AND r.workspace_id=$2 AND r.invocation='interactive'"
        )))
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    /// Completed, unexpired outputs of a completed run. Finalized output of a
    /// running, cancelled or failed run is never offered for download.
    pub async fn interactive_run_artifacts(
        &self,
        run_id: Uuid,
    ) -> Result<Vec<InteractiveRunArtifact>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT a.id,a.output_name AS name,a.media_type,a.content_length,a.completed_at FROM extension_operation_artifacts a JOIN extension_operation_runs r ON r.id=a.operation_run_id WHERE a.operation_run_id=$1 AND a.workspace_id=$2 AND a.direction='output' AND a.state='completed' AND r.status='completed' AND NOT r.outputs_expired ORDER BY a.created_at,a.id LIMIT 100",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Verifies that the actor can still read every member of a run. A
    /// combined artifact may contain any member, so loss of any one denies all.
    /// A search run is exempt: it wrote only records its initiator could read
    /// when it ran, and one lost among thousands must not take the file away.
    pub async fn ensure_principal_may_read_run_selection(
        &self,
        actor: AuthorizationActor,
        run_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        let members: Vec<Uuid> = sqlx::query_scalar(
            "SELECT m.record_id FROM extension_operation_run_records m JOIN extension_operation_runs r ON r.id=m.operation_run_id WHERE m.operation_run_id=$1 AND m.workspace_id=$2 AND r.selection_scope <> $3 ORDER BY m.position",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .bind(InteractiveScope::Search.as_str())
        .fetch_all(&mut *connection)
        .await?;
        self.ensure_principal_may(&mut connection, actor, Permission::RecordsRead, &members)
            .await
    }

    /// Host-call scope for a run. `None` means the run is administrative.
    pub async fn interactive_run_scope(
        &self,
        run_id: Uuid,
    ) -> Result<Option<InteractiveRunScope>, RepositoryError> {
        let row: Option<RunScopeRow> = sqlx::query_as(
                "SELECT invocation,selection_scope,actor_user_id,actor_token_id,selection_blueprint_id,selection_blueprint_version,selection_context_id FROM extension_operation_runs WHERE id=$1 AND workspace_id=$2",
            )
            .bind(run_id)
            .bind(self.workspace_id.0)
            .fetch_optional(&self.pool)
            .await?;
        let Some((
            invocation,
            selection_scope,
            Some(user_id),
            token_id,
            Some(blueprint_id),
            Some(blueprint_version),
            context_id,
        )) = row
        else {
            return Ok(None);
        };
        if invocation != "interactive" {
            return Ok(None);
        }
        // A search run's records are read a page at a time instead.
        let record_ids = if stored_scope(&selection_scope) == InteractiveScope::Search {
            Vec::new()
        } else {
            sqlx::query_scalar(
            "SELECT record_id FROM extension_operation_run_records WHERE operation_run_id=$1 AND workspace_id=$2 ORDER BY position",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        };
        Ok(Some(InteractiveRunScope {
            actor: AuthorizationActor { user_id, token_id },
            scope: stored_scope(&selection_scope),
            record_ids,
            blueprint_id,
            blueprint_version,
            context_id,
        }))
    }

    /// Whether `record_id` is linked from a selection: a selected record, a
    /// live record whose relationship points at one (such as an order's
    /// lines), or a live record reached from those through at most
    /// [`MAX_SELECTION_LINK_HOPS`] relationship values. Incoming links are
    /// followed only into the selection, so a run cannot walk from a shared
    /// record, such as a product, to every record that links to it.
    pub async fn selection_links_record(
        &self,
        selection: &[Uuid],
        record_id: Uuid,
    ) -> Result<SelectionLink, RepositoryError> {
        self.selection_links_record_within(selection, record_id, MAX_SELECTION_LINK_ANCHORS)
            .await
    }

    /// [`Self::selection_links_record`] with `max_links` in place of
    /// [`MAX_SELECTION_LINK_ANCHORS`], so tests can reach the limit cheaply.
    pub async fn selection_links_record_within(
        &self,
        selection: &[Uuid],
        record_id: Uuid,
        max_links: i64,
    ) -> Result<SelectionLink, RepositoryError> {
        if selection.contains(&record_id) {
            return Ok(SelectionLink::Linked);
        }
        // Bounds the walk below, which starts from every record linking in.
        let links: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ( \
               SELECT 1 FROM attribute_values av \
                 JOIN records source ON source.workspace_id=av.workspace_id AND source.id=av.record_id AND source.deleted_at IS NULL \
               WHERE av.workspace_id=$1 AND av.active AND av.relationship_target_record_id=ANY($2::uuid[]) \
               LIMIT $3 + 1 \
             ) links",
        )
        .bind(self.workspace_id.0)
        .bind(selection)
        .bind(max_links)
        .fetch_one(&self.pool)
        .await?;
        if links > max_links {
            return Ok(SelectionLink::TooManyLinks);
        }
        let linked: bool = sqlx::query_scalar(
            "WITH RECURSIVE anchors AS ( \
               SELECT unnest($2::uuid[]) AS id \
               UNION \
               SELECT av.record_id FROM attribute_values av \
                 JOIN records source ON source.workspace_id=av.workspace_id AND source.id=av.record_id AND source.deleted_at IS NULL \
               WHERE av.workspace_id=$1 AND av.active AND av.relationship_target_record_id=ANY($2::uuid[]) \
             ), reached(id, hops) AS ( \
               SELECT id, 0 FROM anchors \
               UNION \
               SELECT av.relationship_target_record_id, reached.hops + 1 FROM reached \
                 JOIN attribute_values av ON av.workspace_id=$1 AND av.record_id=reached.id AND av.active \
                 JOIN records target ON target.workspace_id=av.workspace_id AND target.id=av.relationship_target_record_id AND target.deleted_at IS NULL \
               WHERE reached.hops < $3 \
             ) \
             SELECT EXISTS(SELECT 1 FROM reached WHERE id=$4)",
        )
        .bind(self.workspace_id.0)
        .bind(selection)
        .bind(MAX_SELECTION_LINK_HOPS)
        .bind(record_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(if linked {
            SelectionLink::Linked
        } else {
            SelectionLink::NotLinked
        })
    }

    /// The workspace's default attribute context.
    pub async fn default_attribute_context_id(&self) -> Result<Uuid, RepositoryError> {
        self.default_context_id(&self.pool).await
    }

    /// Whether the initiator is still an active workspace member and, for a
    /// token-initiated run, the token remains live.
    pub async fn interactive_actor_active(
        &self,
        actor: AuthorizationActor,
    ) -> Result<bool, RepositoryError> {
        if !self
            .is_active_principal(actor.user_id, self.workspace_id.0)
            .await?
        {
            return Ok(false);
        }
        let Some(token_id) = actor.token_id else {
            return Ok(true);
        };
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM personal_api_tokens WHERE id=$1 AND user_id=$2 AND workspace_id=$3 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp()))",
        )
        .bind(token_id)
        .bind(actor.user_id)
        .bind(self.workspace_id.0)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Ends a run whose initiator lost workspace access. It fails closed with a
    /// safe reason instead of continuing under the installer's grants. An
    /// operator can replay the dead-lettered run after access is restored.
    pub async fn fail_extension_operation_for_revoked_initiator(
        &self,
        task: &ClaimedTask,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        self.ensure_task_fence(&mut transaction).await?;
        let changed = sqlx::query(
            "UPDATE extension_operation_runs SET status='dead_letter',last_error_code=$3,last_error_message='the initiating user no longer has access',lease_token=NULL,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='leased' AND lease_token=$4",
        )
        .bind(task.subject_id)
        .bind(self.workspace_id.0)
        .bind(INITIATOR_ACCESS_REVOKED)
        .bind(task.lease_token)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidExtension(
                "operation run lost its lease".into(),
            ));
        }
        self.dead_letter_task_in_transaction(
            &mut transaction,
            task,
            INITIATOR_ACCESS_REVOKED,
            "the initiating user no longer has access",
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Reads one bounded page of a run's frozen selection, resolving saved
    /// values in the pinned context. Members the initiator can no longer read
    /// are returned without data as `unavailable`.
    pub async fn interactive_selection_page(
        &self,
        extension_id: &str,
        scope: &InteractiveRunScope,
        cursor: &str,
        limit: u32,
    ) -> Result<Value, RepositoryError> {
        if limit == 0 || limit > MAX_SELECTION_PAGE {
            return Err(RepositoryError::InvalidExtension(format!(
                "selection page limit must be 1-{MAX_SELECTION_PAGE}"
            )));
        }
        let start: usize = if cursor.is_empty() {
            0
        } else {
            cursor
                .parse()
                .ok()
                .filter(|start| *start < scope.record_ids.len())
                .ok_or_else(|| {
                    RepositoryError::InvalidExtension("selection cursor is invalid".into())
                })?
        };
        let context_id = match scope.context_id {
            Some(context_id) => context_id,
            None => self.default_context_id(&self.pool).await?,
        };
        let read_at: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
            .fetch_one(&self.pool)
            .await?;
        // One authorization query for the page; the connection is released
        // before the record reads below, which acquire their own, so a run
        // never holds two pool connections.
        let readable = {
            let page: Vec<Uuid> = scope
                .record_ids
                .iter()
                .skip(start)
                .take(limit as usize)
                .copied()
                .collect();
            let mut connection = self.pool.acquire().await?;
            Self::principal_record_ids_on(
                &mut connection,
                scope.actor,
                self.workspace_id.0,
                Permission::RecordsRead,
                &page,
            )
            .await?
        };
        // The page's readable records, annotation revisions, attributes per
        // revision and preview scope are loaded once for the page.
        let readable_ids: Vec<Uuid> = scope
            .record_ids
            .iter()
            .skip(start)
            .take(limit as usize)
            .filter(|record_id| readable.contains(record_id))
            .copied()
            .collect();
        let mut loaded: HashMap<Uuid, Record> = HashMap::new();
        let mut revisions: HashMap<Uuid, i64> = HashMap::new();
        let mut attributes: HashMap<(Uuid, i64), Vec<Attribute>> = HashMap::new();
        let mut preview_scope = None;
        if !readable_ids.is_empty() {
            loaded = sqlx::query_as::<_, Db<Record>>(
                "SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at FROM records WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL",
            )
            .bind(&readable_ids)
            .bind(self.workspace_id.0)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|row| {
                let record: Record = row.into_domain();
                (record.id, record)
            })
            .collect();
            revisions = sqlx::query_as::<_, (Uuid, i64)>(
                "SELECT record_id, revision FROM record_extension_annotation_revisions WHERE workspace_id=$1 AND record_id = ANY($2) AND extension_id=$3",
            )
            .bind(self.workspace_id.0)
            .bind(&readable_ids)
            .bind(extension_id)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .collect();
            for record in loaded.values() {
                let revision = (record.blueprint_id, record.blueprint_version);
                if let Entry::Vacant(entry) = attributes.entry(revision) {
                    entry.insert(self.list_attributes(revision.0, revision.1).await?);
                }
            }
            if !loaded.is_empty() {
                preview_scope = Some(self.preview_scope(context_id).await?);
            }
        }
        let mut records = Vec::new();
        let mut bytes = 0;
        let mut next = None;
        for (position, record_id) in scope
            .record_ids
            .iter()
            .enumerate()
            .skip(start)
            .take(limit as usize)
        {
            let item = if !readable.contains(record_id) {
                json!({"position": position, "record_id": record_id, "status": "unavailable"})
            } else {
                match (loaded.get(record_id), preview_scope.as_ref()) {
                    (Some(record), Some(preview_scope)) => {
                        let resolved = self
                            .resolved_preview_for(
                                record,
                                &attributes[&(record.blueprint_id, record.blueprint_version)],
                                preview_scope,
                                0,
                            )
                            .await?;
                        let revision = revisions.get(record_id).copied().unwrap_or(0);
                        // Stored per record, so the revision's attributes omit them.
                        let reusable_values = self.reusable_form_values(*record_id).await?;
                        json!({
                            "position": position,
                            "record_id": record_id,
                            "status": "available",
                            "blueprint_id": record.blueprint_id,
                            "blueprint_version": record.blueprint_version,
                            "updated_at": record.updated_at,
                            "values": resolved.values,
                            "reusable_values": reusable_values,
                            "annotations": own_annotations(extension_id, &record.system_tags, &record.system_metadata, revision),
                        })
                    }
                    _ => json!({"position": position, "record_id": record_id, "status": "deleted"}),
                }
            };
            let mut size = serde_json::to_vec(&item).map_or(usize::MAX, |value| value.len());
            let item = if size > SELECTION_PAGE_BUDGET_BYTES {
                let truncated =
                    json!({"position": position, "record_id": record_id, "status": "too_large"});
                size = serde_json::to_vec(&truncated).map_or(0, |value| value.len());
                truncated
            } else {
                item
            };
            if !records.is_empty() && bytes + size > SELECTION_PAGE_BUDGET_BYTES {
                next = Some(position);
                break;
            }
            bytes += size;
            records.push(item);
        }
        let consumed = start + records.len();
        let next = next.or((consumed < scope.record_ids.len()).then_some(consumed));
        Ok(json!({
            "records": records,
            "context_id": context_id,
            "read_at": read_at,
            "next_cursor": next.map(|position| position.to_string()),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(status: RunStatus) -> InteractiveRunRow {
        InteractiveRunRow {
            id: Uuid::nil(),
            extension_id: "acme".into(),
            contribution_id: Some("bulk".into()),
            operation_id: "generate".into(),
            actor_user_id: None,
            status,
            cancellation_requested: false,
            lifecycle_started: false,
            attempts: 0,
            progress: json!({}),
            last_error_code: None,
            last_error_message: None,
            outputs_expired: false,
            selection_blueprint_id: None,
            selection_blueprint_version: None,
            selection_context_id: None,
            selection_scope: InteractiveScope::Selection.as_str().to_owned(),
            selection_count: 1,
            created_at: Utc::now(),
            completed_at: Some(Utc::now()),
            cancelled_at: None,
        }
    }

    #[test]
    fn a_failed_run_explains_itself_to_its_user() {
        let failed = |code: &str, diagnostic: &str| {
            let mut run = row(RunStatus::DeadLetter);
            run.last_error_code = Some(code.into());
            run.last_error_message = Some(diagnostic.into());
            InteractiveRun::from(run).failure_message
        };
        assert_eq!(
            failed(
                RUN_REJECTED_ERROR_CODE,
                r#"{"message":"NIP is invalid","rejection_code":"client_rejected"}"#
            )
            .as_deref(),
            Some("NIP is invalid")
        );
        // Any failure's message is shown; a diagnostic without one, whole.
        assert_eq!(
            failed(
                "operation",
                r#"{"code":"configuration_invalid","message":"no published blueprint has the code x"}"#
            )
            .as_deref(),
            Some("no published blueprint has the code x")
        );
        assert_eq!(
            failed(RUN_REJECTED_ERROR_CODE, r#"{"status":422}"#).as_deref(),
            Some(r#"{"status":422}"#)
        );
        assert_eq!(
            failed("operation", "extension runtime failed: wasm trap").as_deref(),
            Some("extension runtime failed: wasm trap")
        );
        let mut running = row(RunStatus::Pending);
        running.last_error_code = Some(RUN_REJECTED_ERROR_CODE.into());
        running.last_error_message = Some(r#"{"message":"later"}"#.into());
        assert_eq!(InteractiveRun::from(running).failure_message, None);
    }

    #[test]
    fn execution_status_is_separate_from_domain_outcome() {
        assert_eq!(
            InteractiveRun::from(row(RunStatus::Pending)).status,
            InteractiveRunStatus::Queued
        );
        let mut started = row(RunStatus::Pending);
        started.lifecycle_started = true;
        assert_eq!(
            InteractiveRun::from(started).status,
            InteractiveRunStatus::Running
        );
        let mut cancelling = row(RunStatus::Leased);
        cancelling.cancellation_requested = true;
        let cancelling = InteractiveRun::from(cancelling);
        assert_eq!(cancelling.status, InteractiveRunStatus::Cancelling);
        assert!(!cancelling.can_cancel);
        let completed = InteractiveRun::from(row(RunStatus::Completed));
        assert_eq!(completed.status, InteractiveRunStatus::Completed);
        assert!(completed.outputs_expire_at.is_some());
        let mut revoked = row(RunStatus::DeadLetter);
        revoked.last_error_code = Some(INITIATOR_ACCESS_REVOKED.into());
        assert_eq!(
            InteractiveRun::from(revoked).failure,
            Some(InteractiveRunFailure::AccessRevoked)
        );
        assert_eq!(
            InteractiveRun::from(row(RunStatus::DeadLetter)).failure,
            Some(InteractiveRunFailure::ExtensionFailed)
        );
    }
}

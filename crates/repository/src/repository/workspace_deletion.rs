//! Deleting a workspace for the operator: every row of every table with a
//! `workspace_id`, the rows that hang off those through a foreign key, every
//! stored object those rows named, and the accounts nobody else needs.
//!
//! Only a suspended workspace can be deleted, so nothing new starts in it
//! meanwhile. The deletion is a leased job in `workspace_deletions` that a
//! worker advances in small, separately committed steps; each step checks the
//! lease in its own transaction, so a lost lease or a restart costs at most
//! one step, and repeating a step is harmless:
//!
//! 1. **Rows.** Tables are emptied children first, in an order derived from
//!    the schema's foreign keys ([`DeletionPlan::load`]), so a table added
//!    later is covered without being listed. A row that names a stored object
//!    has its key recorded in `workspace_deletion_objects` in the transaction
//!    that deletes it ([`OBJECT_KEY_SOURCES`]). When no row is left, the
//!    workspace row goes, and with it the accounts of its former members that
//!    no other workspace refers to.
//! 2. **Objects.** The recorded keys are deleted from object storage. A
//!    storage outage leaves them recorded and the job retries later.
//! 3. **Completed.** Only the `workspace_deletions` row stays: the ID, that
//!    the operator asked, when, and counts.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use attricat_domain::states::WorkspaceDeletionPhase;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Acquire, AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, operator_workspaces::OPERATOR_ACTOR, stored_code,
};
use crate::extension_installer::{dev_artifact_key, installed_artifact_key};

/// Who asked for a deletion, as `workspace_deletions.requested_by` stores it.
const REQUESTED_BY_OPERATOR: &str = OPERATOR_ACTOR;

/// Rows one step deletes from a table.
pub const WORKSPACE_DELETION_ROW_BATCH: i64 = 500;

/// Recorded objects one step hands to object storage.
pub const WORKSPACE_DELETION_OBJECT_BATCH: i64 = 100;

const MAX_LEASE_OWNER_BYTES: usize = 128;

/// Why a deletion step could not finish, as `last_error_code` stores it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceDeletionError {
    /// A database step failed; the job tries it again.
    Rows,
    /// Object storage refused a deletion; the job tries it again.
    ObjectStorage,
}

impl WorkspaceDeletionError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rows => "row_deletion_failed",
            Self::ObjectStorage => "object_storage_unavailable",
        }
    }
}

/// How each table with stored objects names them. Every text column of a
/// workspace table whose name ends in `_key` is either listed here or in
/// [`NOT_OBJECT_KEY_COLUMNS`]; a test compares both with the schema.
#[derive(Clone, Copy, Debug)]
pub enum ObjectKeys {
    /// The column holds the object key.
    Column(&'static str),
    /// An installed release's packaged artifacts, named by its manifest.
    ReleaseArtifacts,
    /// A development build's artifact, named by its release and revision.
    DevArtifact,
}

pub const OBJECT_KEY_SOURCES: &[(&str, ObjectKeys)] = &[
    ("extension_dev_artifacts", ObjectKeys::DevArtifact),
    ("extension_dev_server_artifacts", ObjectKeys::DevArtifact),
    (
        "extension_operation_artifacts",
        ObjectKeys::Column("object_key"),
    ),
    (
        "extension_operation_object_cleanup",
        ObjectKeys::Column("object_key"),
    ),
    (
        "extension_operation_output_chunks",
        ObjectKeys::Column("object_key"),
    ),
    ("file_upload_intents", ObjectKeys::Column("object_key")),
    ("file_variants", ObjectKeys::Column("object_key")),
    ("files", ObjectKeys::Column("original_key")),
    ("installed_extension_releases", ObjectKeys::ReleaseArtifacts),
    ("presentation_assets", ObjectKeys::Column("object_key")),
    (
        "solution_pack_plan_asset_objects",
        ObjectKeys::Column("object_key"),
    ),
    (
        "solution_pack_plan_sample_files",
        ObjectKeys::Column("object_key"),
    ),
    ("workspace_exports", ObjectKeys::Column("object_key")),
];

/// `(table, column)` text columns ending in `_key` that name no stored object.
pub const NOT_OBJECT_KEY_COLUMNS: &[(&str, &str)] = &[
    ("extension_attricat_batch_intents", "batch_key"),
    ("extension_attricat_batch_intents", "intent_key"),
    ("extension_export_retry_requests", "request_key"),
    ("extension_operation_http_deliveries", "delivery_key"),
    ("extension_operation_http_exchanges", "exchange_key"),
    ("extension_operation_http_inputs", "transfer_key"),
    ("extension_operation_output_chunks", "batch_key"),
    ("extension_operation_runs", "idempotency_key"),
    ("extension_webhook_receipts", "dedupe_key"),
    ("rule_dry_run_failures", "evaluation_key"),
    ("rule_findings", "evaluation_key"),
    ("rule_runs", "idempotency_key"),
    ("solution_pack_application_check_definitions", "check_key"),
    ("solution_pack_application_steps", "logical_key"),
    ("solution_pack_check_results", "check_key"),
    ("solution_pack_plan_actions", "logical_key"),
    ("solution_pack_plan_asset_objects", "logical_key"),
    ("solution_pack_plan_check_definitions", "check_key"),
    ("solution_pack_plan_extension_releases", "logical_key"),
    ("solution_pack_plan_extension_requirements", "logical_key"),
    ("solution_pack_plan_mappings", "logical_key"),
    (
        "solution_pack_plan_sample_evidence",
        "blueprint_logical_key",
    ),
    ("solution_pack_plan_sample_evidence", "logical_key"),
    ("solution_pack_plan_sample_records", "blueprint_logical_key"),
    ("solution_pack_plan_sample_records", "logical_key"),
    ("workflow_runs", "idempotency_key"),
];

/// A deletion as the operator sees it.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct WorkspaceDeletion {
    #[sqlx(rename = "id")]
    pub workspace_id: Uuid,
    #[sqlx(try_from = "String")]
    pub phase: WorkspaceDeletionPhase,
    pub requested_by: String,
    pub requested_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub rows_deleted: i64,
    pub objects_deleted: i64,
    /// Recorded objects that object storage has not confirmed deleted yet.
    pub objects_remaining: i64,
    pub users_deleted: i64,
    pub attempts: i32,
    pub last_error_code: Option<String>,
    pub last_error_at: Option<DateTime<Utc>>,
}

const DELETION_COLUMNS: &str = "d.id, d.phase, d.requested_by, d.requested_at, d.completed_at, \
     d.rows_deleted, d.objects_deleted, \
     (SELECT count(*) FROM workspace_deletion_objects o WHERE o.deletion_id = d.id) AS objects_remaining, \
     d.users_deleted, d.attempts, d.last_error_code, d.last_error_at";

/// A claimed deletion. Every step proves it still holds this lease.
#[derive(Clone, Debug)]
pub struct WorkspaceDeletionLease {
    pub workspace_id: Uuid,
    pub phase: WorkspaceDeletionPhase,
    pub owner: String,
    pub token: Uuid,
    lease_seconds: i64,
}

/// What one step of the rows phase did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RowStep {
    /// Deleted this many rows; more may remain.
    Deleted(u64),
    /// Work that was running when the workspace was suspended still holds
    /// a lease; nothing was deleted.
    WaitingForRunningWork,
    /// No row is left: the workspace and its unneeded accounts are gone, and
    /// the job moved on to stored objects.
    Finished,
}

/// How one table's rows are found and deleted.
#[derive(Clone, Debug)]
struct TableDeletion {
    table: String,
    /// The rows: `t` is the table; `p` the parent a dependent table reaches
    /// the workspace through. Binds the workspace as `$1`.
    from: String,
    /// The table has no `workspace_id` of its own.
    dependent: bool,
    /// Whether a row can name another row of the same table, so that a batch
    /// could break a reference; such a table is emptied in one statement.
    self_referencing: bool,
    object_keys: Option<ObjectKeys>,
}

/// The order and statements that empty a workspace, read from the schema.
#[derive(Clone, Debug)]
pub struct DeletionPlan {
    tables: Vec<TableDeletion>,
}

#[derive(sqlx::FromRow)]
struct ForeignKey {
    child: String,
    parent: String,
    child_columns: Vec<String>,
    parent_columns: Vec<String>,
    child_not_null: bool,
    /// `pg_constraint.confdeltype`: `a` no action, `r` restrict, `c`
    /// cascade, `n` set null, `d` set default.
    on_delete: String,
}

/// `ON DELETE` actions that make a referenced row undeletable while the
/// reference exists.
const BLOCKING_DELETE_ACTIONS: [&str; 2] = ["a", "r"];

impl DeletionPlan {
    /// Reads which tables belong to a workspace and how they reference each
    /// other. Tables with a `workspace_id` belong to it directly; a table
    /// without one belongs to it through a required foreign key to one that
    /// has it. Partitions are deleted through their partitioned table.
    pub async fn load(pool: &sqlx::PgPool) -> Result<Self, RepositoryError> {
        let owned: BTreeSet<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'workspace_id' AND NOT a.attisdropped \
             WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition AND c.relname <> 'workspaces'",
        )
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
        let keys: Vec<ForeignKey> = sqlx::query_as(
            "SELECT COALESCE(pg_partition_root(c.conrelid), c.conrelid)::regclass::text AS child, COALESCE(pg_partition_root(c.confrelid), c.confrelid)::regclass::text AS parent, \
               ARRAY(SELECT a.attname::text FROM unnest(c.conkey) WITH ORDINALITY k(n, i) JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.n ORDER BY k.i) AS child_columns, \
               ARRAY(SELECT a.attname::text FROM unnest(c.confkey) WITH ORDINALITY k(n, i) JOIN pg_attribute a ON a.attrelid = c.confrelid AND a.attnum = k.n ORDER BY k.i) AS parent_columns, \
               (SELECT bool_and(a.attnotnull) FROM unnest(c.conkey) k(n) JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.n) AS child_not_null, \
               c.confdeltype::text AS on_delete \
             FROM pg_constraint c JOIN pg_class r ON r.oid = c.conrelid \
             WHERE c.contype = 'f' AND c.connamespace = 'public'::regnamespace AND NOT r.relispartition",
        )
        .fetch_all(pool)
        .await?;
        Self::from_schema(&owned, &keys)
    }

    fn from_schema(owned: &BTreeSet<String>, keys: &[ForeignKey]) -> Result<Self, RepositoryError> {
        let invalid = |reason: String| -> RepositoryError {
            sqlx::Error::Protocol(format!("workspace deletion plan: {reason}")).into()
        };
        // A table without `workspace_id` that a required key ties to one
        // with it. Deeper chains would need a join per level; none exist,
        // and a new one fails here rather than being skipped.
        let mut dependents: BTreeMap<&str, &ForeignKey> = BTreeMap::new();
        for key in keys {
            if !owned.contains(&key.child)
                && key.child != "workspaces"
                && owned.contains(&key.parent)
                && key.child_not_null
            {
                dependents.entry(key.child.as_str()).or_insert(key);
            }
        }
        for key in keys {
            if !owned.contains(&key.child)
                && !dependents.contains_key(key.child.as_str())
                && key.child != "workspaces"
                && (owned.contains(&key.parent) || dependents.contains_key(key.parent.as_str()))
            {
                return Err(invalid(format!(
                    "{} refers to workspace data through {} but has no workspace_id and no required key to a table with one",
                    key.child, key.parent
                )));
            }
        }
        let tables: BTreeSet<&str> = owned
            .iter()
            .map(String::as_str)
            .chain(dependents.keys().copied())
            .collect();
        // Children before parents: a table is emptied once nothing left
        // refers to it.
        let mut parents: BTreeMap<&str, BTreeSet<&str>> = tables
            .iter()
            .map(|table| (*table, BTreeSet::new()))
            .collect();
        let mut self_referencing = BTreeSet::new();
        for key in keys {
            let (child, parent) = (key.child.as_str(), key.parent.as_str());
            if !tables.contains(child) || !tables.contains(parent) {
                continue;
            }
            if child == parent {
                if BLOCKING_DELETE_ACTIONS.contains(&key.on_delete.as_str()) {
                    self_referencing.insert(child);
                }
            } else {
                parents.entry(child).or_default().insert(parent);
            }
        }
        let mut referrers: BTreeMap<&str, usize> = tables.iter().map(|table| (*table, 0)).collect();
        for table_parents in parents.values() {
            for parent in table_parents {
                *referrers.entry(parent).or_default() += 1;
            }
        }
        let mut ready: Vec<&str> = referrers
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(table, _)| *table)
            .collect();
        let mut order = Vec::with_capacity(tables.len());
        while let Some(table) = ready.pop() {
            order.push(table);
            for parent in &parents[table] {
                let count = referrers.get_mut(parent).expect("every parent is a table");
                *count -= 1;
                if *count == 0 {
                    ready.push(parent);
                }
            }
        }
        if order.len() != tables.len() {
            let cyclic: Vec<_> = tables
                .iter()
                .filter(|table| !order.contains(table))
                .collect();
            return Err(invalid(format!(
                "foreign keys form a cycle among {cyclic:?}"
            )));
        }
        let object_keys: BTreeMap<&str, ObjectKeys> = OBJECT_KEY_SOURCES.iter().copied().collect();
        let tables = order
            .into_iter()
            .map(|table| {
                let from = match dependents.get(table) {
                    None => format!("{table} t WHERE t.workspace_id = $1"),
                    Some(key) => {
                        let on = key
                            .child_columns
                            .iter()
                            .zip(&key.parent_columns)
                            .map(|(child, parent)| format!("t.{child} = p.{parent}"))
                            .collect::<Vec<_>>()
                            .join(" AND ");
                        format!(
                            "{table} t JOIN {} p ON {on} WHERE p.workspace_id = $1",
                            key.parent
                        )
                    }
                };
                TableDeletion {
                    table: table.to_owned(),
                    from,
                    dependent: dependents.contains_key(table),
                    self_referencing: self_referencing.contains(table),
                    object_keys: object_keys.get(table).copied(),
                }
            })
            .collect();
        Ok(Self { tables })
    }

    /// The tables in the order they are emptied.
    pub fn tables(&self) -> impl Iterator<Item = &str> {
        self.tables.iter().map(|table| table.table.as_str())
    }
}

/// The keys of the objects a row names, from the row as JSON.
fn row_object_keys(source: ObjectKeys, row: &Value) -> Vec<String> {
    let text = |name: &str| row.get(name).and_then(Value::as_str);
    match source {
        ObjectKeys::Column(column) => text(column).map(str::to_owned).into_iter().collect(),
        ObjectKeys::ReleaseArtifacts => {
            let Some(release) = text("id").and_then(|id| id.parse::<Uuid>().ok()) else {
                return Vec::new();
            };
            row.pointer("/manifest/artifacts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|artifact| artifact.get("id").and_then(Value::as_str))
                .map(|artifact| installed_artifact_key(release, artifact))
                .collect()
        }
        ObjectKeys::DevArtifact => {
            match (
                text("installed_release_id").and_then(|id| id.parse::<Uuid>().ok()),
                text("revision"),
            ) {
                (Some(release), Some(revision)) => vec![dev_artifact_key(release, revision)],
                _ => Vec::new(),
            }
        }
    }
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Starts deleting a suspended workspace, or reports the deletion an
    /// earlier request started. Members are noted now, while their
    /// memberships still say who they are. `protected` is a workspace that
    /// must never be deleted: the deployment's bootstrap workspace.
    pub async fn request_workspace_deletion(
        &self,
        workspace_id: Uuid,
        protected: Uuid,
    ) -> Result<WorkspaceDeletion, RepositoryError> {
        if workspace_id == protected {
            return Err(RepositoryError::BootstrapWorkspaceProtected);
        }
        let mut tx = self.pool.begin().await?;
        let suspended: Option<bool> = sqlx::query_scalar(
            "SELECT suspended_at IS NOT NULL FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?;
        match suspended {
            // Already gone: a repeated request reports the finished deletion.
            None if Self::was_deleted_on(&mut tx, workspace_id).await? => {}
            None => return Err(RepositoryError::NotFound("workspace")),
            Some(false) => return Err(RepositoryError::WorkspaceNotSuspended),
            Some(true) => {
                sqlx::query("UPDATE workspaces SET deletion_requested_at = clock_timestamp(), updated_at = clock_timestamp() WHERE id = $1 AND deletion_requested_at IS NULL")
                    .bind(workspace_id)
                    .execute(&mut *tx)
                    .await?;
                let started = sqlx::query("INSERT INTO workspace_deletions (id, requested_by) VALUES ($1, $2) ON CONFLICT (id) DO NOTHING")
                    .bind(workspace_id)
                    .bind(REQUESTED_BY_OPERATOR)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected()
                    == 1;
                if started {
                    // Members, invitees with an account, and the workspace's
                    // own system user.
                    sqlx::query(
                        "INSERT INTO workspace_deletion_users (deletion_id, user_id) \
                         SELECT $1, user_id FROM workspace_memberships WHERE workspace_id = $1 \
                         UNION SELECT $1, system_user_id FROM workspaces WHERE id = $1 AND system_user_id IS NOT NULL \
                         UNION SELECT $1, u.id FROM workspace_invitations i JOIN users u ON u.email = i.invitee_email WHERE i.workspace_id = $1 \
                         ON CONFLICT DO NOTHING",
                    )
                    .bind(workspace_id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        let deletion = Self::workspace_deletion_on(&mut tx, workspace_id)
            .await?
            .ok_or(RepositoryError::NotFound("workspace deletion"))?;
        tx.commit().await?;
        Ok(deletion)
    }

    /// How this schema's workspace tables are emptied.
    pub async fn workspace_deletion_plan(&self) -> Result<DeletionPlan, RepositoryError> {
        DeletionPlan::load(&self.pool).await
    }

    /// A deletion's progress, including a finished one.
    pub async fn workspace_deletion(
        &self,
        workspace_id: Uuid,
    ) -> Result<Option<WorkspaceDeletion>, RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        Self::workspace_deletion_on(&mut connection, workspace_id).await
    }

    async fn workspace_deletion_on(
        connection: &mut sqlx::PgConnection,
        workspace_id: Uuid,
    ) -> Result<Option<WorkspaceDeletion>, RepositoryError> {
        Ok(sqlx::query_as(AssertSqlSafe(format!(
            "SELECT {DELETION_COLUMNS} FROM workspace_deletions d WHERE d.id = $1"
        )))
        .bind(workspace_id)
        .fetch_optional(&mut *connection)
        .await?)
    }

    /// Leases one due, unfinished deletion. A lease that ran out is taken
    /// over, so a deletion survives the process that was running it.
    pub async fn claim_workspace_deletion(
        &self,
        owner: &str,
        lease: Duration,
    ) -> Result<Option<WorkspaceDeletionLease>, RepositoryError> {
        if owner.is_empty() || owner.len() > MAX_LEASE_OWNER_BYTES {
            return Err(sqlx::Error::Protocol("lease owner must be 1 to 128 bytes".into()).into());
        }
        let lease_seconds = i64::try_from(lease.as_secs().max(1)).unwrap_or(i64::MAX);
        let token = Uuid::new_v4();
        let claimed: Option<(Uuid, String)> = sqlx::query_as(
            "UPDATE workspace_deletions d SET lease_owner = $1, lease_token = $2, lease_until = clock_timestamp() + ($3 * interval '1 second'), attempts = d.attempts + 1, updated_at = clock_timestamp() \
             FROM (SELECT id FROM workspace_deletions WHERE phase <> 'completed' AND available_at <= clock_timestamp() AND (lease_until IS NULL OR lease_until <= clock_timestamp()) ORDER BY available_at, id FOR UPDATE SKIP LOCKED LIMIT 1) due \
             WHERE d.id = due.id RETURNING d.id, d.phase",
        )
        .bind(owner)
        .bind(token)
        .bind(lease_seconds)
        .fetch_optional(&self.pool)
        .await?;
        claimed
            .map(|(workspace_id, phase)| {
                Ok(WorkspaceDeletionLease {
                    workspace_id,
                    phase: stored_code(phase)?,
                    owner: owner.to_owned(),
                    token,
                    lease_seconds,
                })
            })
            .transpose()
    }

    /// Locks the deletion row and renews the lease, or fails when another
    /// worker took it over.
    async fn hold_lease_on(
        tx: &mut Transaction<'_, Postgres>,
        lease: &WorkspaceDeletionLease,
    ) -> Result<WorkspaceDeletionPhase, RepositoryError> {
        let phase: Option<String> = sqlx::query_scalar(
            "UPDATE workspace_deletions SET lease_until = clock_timestamp() + ($4 * interval '1 second'), updated_at = clock_timestamp() \
             WHERE id = $1 AND lease_owner = $2 AND lease_token = $3 AND lease_until > clock_timestamp() RETURNING phase",
        )
        .bind(lease.workspace_id)
        .bind(&lease.owner)
        .bind(lease.token)
        .bind(lease.lease_seconds)
        .fetch_optional(&mut **tx)
        .await?;
        stored_code(phase.ok_or(RepositoryError::NotFound("workspace deletion lease"))?)
    }

    /// Deletes one batch of the workspace's rows, the first table in `plan`
    /// order that still has any. Once none is left, deletes the workspace row
    /// and its former members' accounts that nothing else refers to, and
    /// moves on to objects.
    pub async fn delete_workspace_rows_step(
        &self,
        lease: &WorkspaceDeletionLease,
        plan: &DeletionPlan,
        batch: i64,
    ) -> Result<RowStep, RepositoryError> {
        let workspace_id = lease.workspace_id;
        let mut tx = self.pool.begin().await?;
        if Self::hold_lease_on(&mut tx, lease).await? != WorkspaceDeletionPhase::Rows {
            tx.commit().await?;
            return Ok(RowStep::Finished);
        }
        // A task leased before the suspension may still be committing. Its
        // rows would outlive the deletion, so wait for its lease to end.
        let running: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tasks WHERE workspace_id = $1 AND status = 'leased' AND lease_until > clock_timestamp())",
        )
        .bind(workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        if running {
            tx.commit().await?;
            return Ok(RowStep::WaitingForRunningWork);
        }
        for table in &plan.tables {
            let deleted = delete_table_batch(&mut tx, lease, table, batch).await?;
            if deleted > 0 {
                sqlx::query(
                    "UPDATE workspace_deletions SET rows_deleted = rows_deleted + $2 WHERE id = $1",
                )
                .bind(workspace_id)
                .bind(i64::try_from(deleted).unwrap_or(i64::MAX))
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                return Ok(RowStep::Deleted(deleted));
            }
        }
        let deleted = sqlx::query("DELETE FROM workspaces WHERE id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let users_deleted = delete_unneeded_users(&mut tx, workspace_id).await?;
        sqlx::query("UPDATE workspace_deletions SET phase = $2, rows_deleted = rows_deleted + $3, users_deleted = users_deleted + $4 WHERE id = $1")
            .bind(workspace_id)
            .bind(WorkspaceDeletionPhase::Objects.as_str())
            .bind(i64::try_from(deleted).unwrap_or(i64::MAX))
            .bind(users_deleted)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(RowStep::Finished)
    }

    /// Stored objects still to delete, at most `limit`.
    pub async fn workspace_deletion_object_keys(
        &self,
        lease: &WorkspaceDeletionLease,
        limit: i64,
    ) -> Result<Vec<String>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT object_key FROM workspace_deletion_objects WHERE deletion_id = $1 ORDER BY object_key LIMIT $2",
        )
        .bind(lease.workspace_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Forgets objects that storage confirmed deleted. Returns whether the
    /// deletion is complete, which it is once no object is left.
    pub async fn confirm_workspace_deletion_objects(
        &self,
        lease: &WorkspaceDeletionLease,
        keys: &[String],
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::hold_lease_on(&mut tx, lease).await?;
        let confirmed = sqlx::query(
            "DELETE FROM workspace_deletion_objects WHERE deletion_id = $1 AND object_key = ANY($2)",
        )
        .bind(lease.workspace_id)
        .bind(keys)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let remaining: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM workspace_deletion_objects WHERE deletion_id = $1)",
        )
        .bind(lease.workspace_id)
        .fetch_one(&mut *tx)
        .await?;
        let completed = !remaining;
        sqlx::query(
            "UPDATE workspace_deletions SET objects_deleted = objects_deleted + $2, \
               phase = CASE WHEN $3 THEN $4 ELSE phase END, \
               completed_at = CASE WHEN $3 THEN clock_timestamp() ELSE completed_at END, \
               last_error_code = CASE WHEN $3 THEN NULL ELSE last_error_code END, \
               last_error_at = CASE WHEN $3 THEN NULL ELSE last_error_at END, \
               lease_owner = CASE WHEN $3 THEN NULL ELSE lease_owner END, \
               lease_token = CASE WHEN $3 THEN NULL ELSE lease_token END, \
               lease_until = CASE WHEN $3 THEN NULL ELSE lease_until END \
             WHERE id = $1",
        )
        .bind(lease.workspace_id)
        .bind(i64::try_from(confirmed).unwrap_or(i64::MAX))
        .bind(completed)
        .bind(WorkspaceDeletionPhase::Completed.as_str())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(completed)
    }

    /// Hands the deletion back until `retry_at`, noting why when a step
    /// failed. The next claim, by any worker, carries on where it stopped.
    pub async fn release_workspace_deletion(
        &self,
        lease: &WorkspaceDeletionLease,
        retry_at: DateTime<Utc>,
        error: Option<WorkspaceDeletionError>,
    ) -> Result<(), RepositoryError> {
        sqlx::query(
            "UPDATE workspace_deletions SET lease_owner = NULL, lease_token = NULL, lease_until = NULL, available_at = $4, \
               last_error_code = COALESCE($5, last_error_code), last_error_at = CASE WHEN $5 IS NULL THEN last_error_at ELSE clock_timestamp() END, \
               updated_at = clock_timestamp() \
             WHERE id = $1 AND lease_owner = $2 AND lease_token = $3 AND phase <> 'completed'",
        )
        .bind(lease.workspace_id)
        .bind(&lease.owner)
        .bind(lease.token)
        .bind(retry_at)
        .bind(error.map(WorkspaceDeletionError::as_str))
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

/// Deletes up to `batch` of the workspace's rows from one table, recording
/// the objects they name first.
async fn delete_table_batch(
    tx: &mut Transaction<'_, Postgres>,
    lease: &WorkspaceDeletionLease,
    table: &TableDeletion,
    batch: i64,
) -> Result<u64, RepositoryError> {
    let TableDeletion {
        table: name, from, ..
    } = table;
    if let Some(source) = table.object_keys {
        // Lock the batch, record what its rows name, then delete exactly
        // those rows.
        let rows: Vec<(String, Value)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT t.ctid::text, to_jsonb(t) FROM {from} LIMIT $2 FOR UPDATE OF t"
        )))
        .bind(lease.workspace_id)
        .bind(if table.self_referencing {
            i64::MAX
        } else {
            batch
        })
        .fetch_all(&mut **tx)
        .await?;
        if rows.is_empty() {
            return Ok(0);
        }
        let keys: Vec<String> = rows
            .iter()
            .flat_map(|(_, row)| row_object_keys(source, row))
            .collect();
        sqlx::query("INSERT INTO workspace_deletion_objects (deletion_id, object_key) SELECT $1, unnest($2::text[]) ON CONFLICT DO NOTHING")
            .bind(lease.workspace_id)
            .bind(&keys)
            .execute(&mut **tx)
            .await?;
        let positions: Vec<String> = rows.into_iter().map(|(position, _)| position).collect();
        return Ok(sqlx::query(AssertSqlSafe(format!(
            "DELETE FROM {name} WHERE ctid = ANY($1::text[]::tid[])"
        )))
        .bind(&positions)
        .execute(&mut **tx)
        .await?
        .rows_affected());
    }
    // `ctid` is unique only within one partition, so a table's own
    // workspace column is checked again on the rows the positions find.
    let own_rows = if table.dependent {
        "TRUE"
    } else {
        "workspace_id = $1"
    };
    // One statement checks references only at its end, so rows of a table
    // that refer to each other go together.
    let limit = if table.self_referencing {
        i64::MAX
    } else {
        batch
    };
    Ok(sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM {name} WHERE ctid = ANY(ARRAY(SELECT t.ctid FROM {from} LIMIT $2)) AND {own_rows}"
    )))
    .bind(lease.workspace_id)
    .bind(limit)
    .execute(&mut **tx)
    .await?
    .rows_affected())
}

/// Deletes the accounts of the workspace's former people that no remaining
/// row refers to: no membership, invitation, history or audit entry in
/// another workspace. An account that something still needs is kept, which
/// the foreign keys decide; a pending invitation elsewhere, which names its
/// invitee by email, keeps it too.
async fn delete_unneeded_users(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<i64, RepositoryError> {
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM workspace_deletion_users WHERE deletion_id = $1 ORDER BY user_id",
    )
    .bind(workspace_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut deleted = 0;
    for user_id in candidates {
        let mut savepoint = (&mut **tx).begin().await?;
        let result = sqlx::query(
            // no-workspace-filter: users belong to no workspace; a pending invitation in any workspace keeps the user
            "DELETE FROM users u WHERE u.id = $1 AND NOT EXISTS (SELECT 1 FROM workspace_invitations i WHERE i.invitee_email = u.email AND i.accepted_at IS NULL AND i.revoked_at IS NULL)",
        )
        .bind(user_id)
        .execute(&mut *savepoint)
        .await;
        match result {
            Ok(done) => {
                savepoint.commit().await?;
                deleted += i64::try_from(done.rows_affected()).unwrap_or(0);
            }
            Err(sqlx::Error::Database(error)) if error.is_foreign_key_violation() => {
                savepoint.rollback().await?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    sqlx::query("DELETE FROM workspace_deletion_users WHERE deletion_id = $1")
        .bind(workspace_id)
        .execute(&mut **tx)
        .await?;
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn key(child: &str, parent: &str, on_delete: &str) -> ForeignKey {
        ForeignKey {
            child: child.to_owned(),
            parent: parent.to_owned(),
            child_columns: vec![format!("{parent}_id")],
            parent_columns: vec!["id".to_owned()],
            child_not_null: true,
            on_delete: on_delete.to_owned(),
        }
    }

    fn owned(tables: &[&str]) -> BTreeSet<String> {
        tables.iter().map(|table| (*table).to_owned()).collect()
    }

    #[test]
    fn children_are_emptied_before_their_parents() {
        let plan = DeletionPlan::from_schema(
            &owned(&["records", "values", "comments"]),
            &[
                key("values", "records", "a"),
                key("comments", "records", "c"),
                key("deliveries", "comments", "a"),
            ],
        );
        // `deliveries` has no workspace_id and reaches it through `comments`.
        let plan = plan.unwrap();
        let order: Vec<_> = plan.tables().collect();
        let position = |table| order.iter().position(|name| *name == table).unwrap();
        assert!(position("values") < position("records"));
        assert!(position("comments") < position("records"));
        assert!(position("deliveries") < position("comments"));
        let deliveries = plan
            .tables
            .iter()
            .find(|t| t.table == "deliveries")
            .unwrap();
        assert_eq!(
            deliveries.from,
            "deliveries t JOIN comments p ON t.comments_id = p.id WHERE p.workspace_id = $1"
        );
    }

    #[test]
    fn self_references_and_cycles_are_handled_or_refused() {
        let plan =
            DeletionPlan::from_schema(&owned(&["contexts"]), &[key("contexts", "contexts", "a")])
                .unwrap();
        assert!(plan.tables[0].self_referencing);
        assert!(
            DeletionPlan::from_schema(
                &owned(&["a", "b"]),
                &[key("a", "b", "a"), key("b", "a", "a")]
            )
            .is_err()
        );
        // Two levels without a workspace_id are refused, not skipped.
        assert!(
            DeletionPlan::from_schema(&owned(&["a"]), &[key("b", "a", "c"), key("c", "b", "c")])
                .is_err()
        );
    }

    #[test]
    fn object_keys_come_from_columns_manifests_and_revisions() {
        let release = Uuid::new_v4();
        assert_eq!(
            row_object_keys(
                ObjectKeys::ReleaseArtifacts,
                &json!({ "id": release, "manifest": { "artifacts": [{ "id": "server" }, { "id": "ui" }] } }),
            ),
            vec![
                installed_artifact_key(release, "server"),
                installed_artifact_key(release, "ui")
            ]
        );
        assert_eq!(
            row_object_keys(
                ObjectKeys::DevArtifact,
                &json!({ "installed_release_id": release, "revision": "abc" }),
            ),
            vec![dev_artifact_key(release, "abc")]
        );
        assert_eq!(
            row_object_keys(
                ObjectKeys::Column("object_key"),
                &json!({ "object_key": null })
            ),
            Vec::<String>::new()
        );
    }
}

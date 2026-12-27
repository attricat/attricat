//! Workspace usage: the records and stored file bytes a workspace counts
//! toward the limits the deployment operator sets. See `docs/usage-limits.md`.
//!
//! # Counting
//!
//! A record counts while it is live, unless it is sample data a solution pack
//! installed (the `attricat.sample` tag), a stock movement (its revision
//! declares `movements`), or part of another record (its blueprint is owned
//! through an `owned_records` attribute of a latest published revision).
//! `uncounted_revisions_sql` and `counted_records_sql` say the same in SQL:
//! reconciliation counts with them, and
//! [`AttricatRepository::record_counts_toward_usage`] asks them about the one
//! record being written.
//!
//! File bytes count the original and every variant of each file until a purge
//! removes its stored objects (`files.purged_at`).
//!
//! # Counters
//!
//! Counting a 250,000-record workspace on every create would cost tens of
//! milliseconds, so usage is a counter maintained in the transaction that
//! changes it. A single counter row per workspace would serialize every
//! writer in a workspace from its first create to its commit, and its lock
//! would sit awkwardly in the record lock order (see `repository/mod.rs`),
//! so each transaction instead upserts its own row of
//! `workspace_usage_changes`, keyed by its transaction ID. Writers never wait
//! for one another, a rollback discards the change with the write, and a read
//! sums the folded total in `workspace_usage` with the rows not yet folded.
//!
//! Maintenance ([`AttricatRepository::refresh_usage`]) folds committed rows
//! into the total, and reconciliation recounts the stored data and replaces
//! the total: at startup, after the catalog generation changes (publishing
//! can make a blueprint's records owned), and every
//! [`USAGE_RECONCILE_INTERVAL`]. Both take the `workspace_usage` row first, and
//! then run one statement, whose single snapshot sees each committed change
//! together with the data it changed.
//!
//! Because writers do not serialize, writes that start at the same moment can
//! together pass the allowance by the records they create; the count itself
//! is always exact.

use std::collections::HashMap;

use attricat_domain::{permissions::Permission, states::RevisionStatus};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgConnection, Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, SAMPLE_SYSTEM_TAG, SystemRepository,
    error::UsageLimitReached,
    notifications::{NewNotification, kinds as notification_kinds},
    operator_workspaces::operator_metadata,
};

/// The share of a limit at which owners and administrators are warned.
pub const USAGE_WARNING_PERCENT: i64 = 80;
/// The share of a limit at which they are warned that it is reached.
const USAGE_FULL_PERCENT: i64 = 100;
/// How far past its limit a workspace may go during the grace period.
pub const USAGE_GRACE_OVERAGE_PERCENT: i64 = 10;
/// How long the grace period lasts from the first time usage passes a limit.
pub const USAGE_GRACE_PERIOD: TimeDelta = TimeDelta::days(30);
/// The batch memo slot of the records meter a batch read first.
const RECORDS_METER_MEMO: &str = "records_meter";
/// The batch memo slot of whether a revision's records are uncounted.
const UNCOUNTED_REVISION_MEMO: &str = "uncounted_revision";
/// How often maintenance recounts a workspace whose catalog did not change.
const USAGE_RECONCILE_INTERVAL: TimeDelta = TimeDelta::hours(6);
const USAGE_LIMITS_UPDATED_ACTION: &str = "workspace.usage_limits.update";

attricat_domain::code_enum! {
    /// What a usage limit measures.
    pub enum UsageMeter (UnknownUsageMeter: "usage meter") {
        Records => "records",
        Files => "files",
    }
}

attricat_domain::code_enum! {
    /// Where a workspace stands against one limit.
    pub enum UsageState (UnknownUsageState: "usage state") {
        /// Unlimited, or below the warning threshold.
        Ok => "ok",
        /// At or above [`USAGE_WARNING_PERCENT`] of the limit.
        Warning => "warning",
        /// Past the limit, within the grace allowance.
        OverLimit => "over_limit",
        /// Nothing more can be created or uploaded.
        Blocked => "blocked",
    }
}

/// Revisions whose records do not count, for workspace `$1`: those that
/// declare movements, and those of a blueprint that a latest published record
/// blueprint owns. Mirrors the owner lookup in `blueprints/cached.rs`.
fn uncounted_revisions_sql() -> String {
    format!(
        r#"SELECT b.id, b.version FROM blueprints b
    WHERE b.workspace_id = $1
      AND (b.movements <> '[]'::jsonb OR b.code IN (
        SELECT a.owned_blueprint_code FROM (
            SELECT DISTINCT ON (id) id, version, code FROM blueprints
            WHERE workspace_id = $1 AND kind = '{record}' AND status = '{published}' AND deleted_at IS NULL
            ORDER BY id, version DESC) latest
        JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
         AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
        WHERE a.owned_blueprint_code IS NOT NULL AND a.back_link IS NOT NULL
          AND a.owned_blueprint_code <> latest.code))"#,
        record = attricat_blueprint::BlueprintKind::Record.as_str(),
        published = RevisionStatus::Published.as_str(),
    )
}

/// The records of workspace `$1` that count, given `$2`, the sample tag.
fn counted_records_sql() -> String {
    format!(
        "SELECT count(*) FROM records r WHERE r.workspace_id = $1 AND r.deleted_at IS NULL \
         AND NOT ($2 = ANY (r.system_tags)) \
         AND (r.blueprint_id, r.blueprint_version) NOT IN ({uncounted})",
        uncounted = uncounted_revisions_sql(),
    )
}

/// The stored bytes of workspace `$1`: originals and variants of every file
/// whose objects have not been purged.
const STORED_FILE_BYTES: &str = "(SELECT coalesce(sum(f.byte_size), 0) FROM files f WHERE f.workspace_id = $1 AND f.purged_at IS NULL) \
     + (SELECT coalesce(sum(v.byte_size), 0) FROM file_variants v JOIN files f ON f.id = v.file_id AND f.workspace_id = v.workspace_id \
        WHERE v.workspace_id = $1 AND f.purged_at IS NULL)";

/// The columns of [`UsageRow`], over `w` (the workspace), `u` (its usage
/// row) and `c` (its changes not yet folded), shared by the single and the
/// batch query.
macro_rules! usage_columns {
    () => {
        "coalesce(u.record_count, 0) + coalesce(c.records, 0) AS records, \
         coalesce(u.file_bytes, 0) + coalesce(c.file_bytes, 0) AS file_bytes, \
         u.record_limit, u.file_bytes_limit, u.records_exceeded_at, u.files_exceeded_at, \
         u.records_warned_percent, u.files_warned_percent, u.reconciled_at, u.reconciled_generation, \
         w.attricat_generation"
    };
}

/// Usage and limits of workspace `$1`, with the changes not yet folded.
const USAGE_SQL: &str = concat!(
    "SELECT ",
    usage_columns!(),
    " FROM workspaces w \
     LEFT JOIN workspace_usage u ON u.workspace_id = $1 \
     LEFT JOIN LATERAL (SELECT sum(records)::bigint AS records, sum(file_bytes)::bigint AS file_bytes \
                        FROM workspace_usage_changes WHERE workspace_id = $1) c ON true \
     WHERE w.id = $1"
);

/// [`USAGE_SQL`] for every workspace in `$1`, each row led by its ID.
const USAGES_SQL: &str = concat!(
    "SELECT w.id AS workspace_id, ",
    usage_columns!(),
    " FROM workspaces w \
     LEFT JOIN workspace_usage u ON u.workspace_id = w.id \
     LEFT JOIN LATERAL (SELECT sum(records)::bigint AS records, sum(file_bytes)::bigint AS file_bytes \
                        FROM workspace_usage_changes WHERE workspace_id = w.id) c ON true \
     WHERE w.id = ANY($1)"
);

#[derive(sqlx::FromRow)]
struct WorkspaceUsageRow {
    workspace_id: Uuid,
    #[sqlx(flatten)]
    usage: UsageRow,
}

#[derive(sqlx::FromRow)]
struct UsageRow {
    records: i64,
    file_bytes: i64,
    record_limit: Option<i64>,
    file_bytes_limit: Option<i64>,
    records_exceeded_at: Option<DateTime<Utc>>,
    files_exceeded_at: Option<DateTime<Utc>>,
    records_warned_percent: Option<i16>,
    files_warned_percent: Option<i16>,
    reconciled_at: Option<DateTime<Utc>>,
    reconciled_generation: Option<i64>,
    attricat_generation: i64,
}

impl UsageRow {
    fn meter(&self, meter: UsageMeter) -> Meter {
        match meter {
            UsageMeter::Records => Meter {
                used: self.records,
                limit: self.record_limit,
                exceeded_at: self.records_exceeded_at,
            },
            UsageMeter::Files => Meter {
                used: self.file_bytes,
                limit: self.file_bytes_limit,
                exceeded_at: self.files_exceeded_at,
            },
        }
    }

    fn warned_percent(&self, meter: UsageMeter) -> i64 {
        i64::from(
            match meter {
                UsageMeter::Records => self.records_warned_percent,
                UsageMeter::Files => self.files_warned_percent,
            }
            .unwrap_or_default(),
        )
    }
}

/// One measure against its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Meter {
    used: i64,
    limit: Option<i64>,
    exceeded_at: Option<DateTime<Utc>>,
}

impl Meter {
    fn grace_ends_at(&self) -> Option<DateTime<Utc>> {
        self.exceeded_at.map(|at| at + USAGE_GRACE_PERIOD)
    }

    /// The most the workspace may use now: the limit plus the grace overage
    /// until the grace period that the first overage starts has ended.
    fn allowed(&self, now: DateTime<Utc>) -> Option<i64> {
        let limit = self.limit?;
        let in_grace = self.grace_ends_at().is_none_or(|ends| now < ends);
        Some(if in_grace {
            limit.saturating_add(
                limit / 100 * USAGE_GRACE_OVERAGE_PERCENT
                    + limit % 100 * USAGE_GRACE_OVERAGE_PERCENT / 100,
            )
        } else {
            limit
        })
    }

    /// Refuses `additional` usage the allowance cannot take.
    fn admit(&self, additional: i64, now: DateTime<Utc>) -> Result<(), Box<UsageLimitReached>> {
        match (self.limit, self.allowed(now)) {
            (Some(limit), Some(allowed)) if self.used.saturating_add(additional) > allowed => {
                Err(Box::new(UsageLimitReached {
                    used: self.used,
                    limit,
                    allowed,
                    requested: additional,
                    grace_ends_at: self.grace_ends_at(),
                }))
            }
            _ => Ok(()),
        }
    }

    /// The highest warning threshold usage has reached: 0, 80 or 100.
    fn threshold_percent(&self) -> i64 {
        let Some(limit) = self.limit else { return 0 };
        let used = i128::from(self.used) * 100;
        if used >= i128::from(limit) * i128::from(USAGE_FULL_PERCENT) {
            USAGE_FULL_PERCENT
        } else if used >= i128::from(limit) * i128::from(USAGE_WARNING_PERCENT) {
            USAGE_WARNING_PERCENT
        } else {
            0
        }
    }

    fn state(&self, now: DateTime<Utc>) -> UsageState {
        let Some(limit) = self.limit else {
            return UsageState::Ok;
        };
        if self.admit(1, now).is_err() {
            UsageState::Blocked
        } else if self.used > limit {
            UsageState::OverLimit
        } else if self.threshold_percent() >= USAGE_WARNING_PERCENT {
            UsageState::Warning
        } else {
            UsageState::Ok
        }
    }

    fn usage(&self, now: DateTime<Utc>) -> MeterUsage {
        MeterUsage {
            used: self.used,
            limit: self.limit,
            allowed: self.allowed(now),
            state: self.state(now),
            exceeded_at: self.exceeded_at,
            grace_ends_at: self.grace_ends_at(),
        }
    }
}

/// One measure as clients see it. Records are a count, files are bytes.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct MeterUsage {
    pub used: i64,
    /// `None` means unlimited.
    pub limit: Option<i64>,
    /// The most that can be used now, counting the grace allowance.
    pub allowed: Option<i64>,
    pub state: UsageState,
    /// When usage first went past the limit.
    pub exceeded_at: Option<DateTime<Utc>>,
    pub grace_ends_at: Option<DateTime<Utc>>,
}

/// A workspace's usage against its limits.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct WorkspaceUsage {
    pub records: MeterUsage,
    pub files: MeterUsage,
    /// When the counts were last recounted from the stored data.
    pub reconciled_at: Option<DateTime<Utc>>,
}

/// The limits the operator sets. `None` means unlimited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UsageLimits {
    pub records: Option<i64>,
    pub file_bytes: Option<i64>,
}

/// Adds `records` and `file_bytes` to this transaction's usage change for
/// `workspace_id`. The row belongs to the transaction alone, so this never
/// waits for another writer.
pub(crate) async fn add_usage_change(
    connection: &mut PgConnection,
    workspace_id: Uuid,
    records: i64,
    file_bytes: i64,
) -> Result<(), RepositoryError> {
    if records == 0 && file_bytes == 0 {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO workspace_usage_changes (workspace_id, transaction_id, records, file_bytes) \
         VALUES ($1, pg_current_xact_id()::text::bigint, $2, $3) \
         ON CONFLICT (workspace_id, transaction_id) DO UPDATE SET \
           records = workspace_usage_changes.records + EXCLUDED.records, \
           file_bytes = workspace_usage_changes.file_bytes + EXCLUDED.file_bytes",
    )
    .bind(workspace_id)
    .bind(records)
    .bind(file_bytes)
    .execute(connection)
    .await?;
    Ok(())
}

/// Counts the stored bytes a file variant replaces or adds, in the caller's
/// transaction. `previous` is the variant's size before, if it existed.
pub async fn count_file_variant_bytes(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    previous: Option<i64>,
    current: Option<i64>,
) -> Result<(), RepositoryError> {
    add_usage_change(
        transaction,
        workspace_id,
        0,
        current.unwrap_or_default() - previous.unwrap_or_default(),
    )
    .await
}

async fn usage_row(
    connection: &mut PgConnection,
    workspace_id: Uuid,
) -> Result<UsageRow, RepositoryError> {
    sqlx::query_as(USAGE_SQL)
        .bind(workspace_id)
        .fetch_optional(connection)
        .await?
        .ok_or(RepositoryError::NotFound("workspace"))
}

/// Ensures the workspace's usage row and locks it, or returns `false` when
/// `skip_locked` and another transaction holds it.
async fn lock_usage_row(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    skip_locked: bool,
) -> Result<bool, RepositoryError> {
    sqlx::query("INSERT INTO workspace_usage (workspace_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(workspace_id)
        .execute(&mut **transaction)
        .await?;
    let sql = if skip_locked {
        "SELECT 1 FROM workspace_usage WHERE workspace_id = $1 FOR UPDATE SKIP LOCKED"
    } else {
        "SELECT 1 FROM workspace_usage WHERE workspace_id = $1 FOR UPDATE"
    };
    Ok(sqlx::query(sql)
        .bind(workspace_id)
        .fetch_optional(&mut **transaction)
        .await?
        .is_some())
}

/// Folds the workspace's committed changes into its total. The caller holds
/// the usage row.
async fn fold_changes(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<(), RepositoryError> {
    sqlx::query(
        "WITH folded AS (DELETE FROM workspace_usage_changes WHERE workspace_id = $1 RETURNING records, file_bytes) \
         UPDATE workspace_usage SET \
           record_count = record_count + (SELECT coalesce(sum(records), 0) FROM folded), \
           file_bytes = file_bytes + (SELECT coalesce(sum(file_bytes), 0) FROM folded), \
           updated_at = now() \
         WHERE workspace_id = $1",
    )
    .bind(workspace_id)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// Recounts the workspace from its stored data and discards the changes the
/// recount already includes. The caller holds the usage row, so this
/// statement's snapshot is taken after every earlier fold committed.
async fn reconcile_counts(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<(), RepositoryError> {
    sqlx::query(AssertSqlSafe(format!(
        "WITH folded AS (DELETE FROM workspace_usage_changes WHERE workspace_id = $1) \
         UPDATE workspace_usage SET \
           record_count = ({counted}), \
           file_bytes = {STORED_FILE_BYTES}, \
           reconciled_at = now(), \
           reconciled_generation = (SELECT attricat_generation FROM workspaces WHERE id = $1), \
           updated_at = now() \
         WHERE workspace_id = $1",
        counted = counted_records_sql(),
    )))
    .bind(workspace_id)
    .bind(SAMPLE_SYSTEM_TAG)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

impl AttricatRepository {
    /// Whether a record of this revision with these tags counts toward the
    /// workspace's record limit. See the module documentation.
    pub(crate) async fn record_counts_toward_usage(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        blueprint_version: i64,
        system_tags: &[String],
    ) -> Result<bool, RepositoryError> {
        if system_tags.iter().any(|tag| tag == SAMPLE_SYSTEM_TAG) {
            return Ok(false);
        }
        let key = (blueprint_id, blueprint_version);
        if let Some(uncounted) = self
            .batch_memo()
            .and_then(|memo| memo.cached::<bool>(UNCOUNTED_REVISION_MEMO, &key))
        {
            return Ok(!uncounted);
        }
        // The same rule as reconciliation, read in the writer's transaction
        // so that it needs no second connection.
        let uncounted: bool = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM ({uncounted}) u WHERE u.id = $2 AND u.version = $3)",
            uncounted = uncounted_revisions_sql(),
        )))
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_one(&mut **transaction)
        .await?;
        if let Some(memo) = self.batch_memo() {
            memo.cache(UNCOUNTED_REVISION_MEMO, &key, uncounted);
        }
        Ok(!uncounted)
    }

    /// Counts a record this transaction creates, refusing it when the
    /// workspace's record limit allows no more. Edits that create records
    /// as a side effect ([`Self::editing_past_usage_limits`]) are counted but
    /// never refused.
    pub(crate) async fn count_created_record(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        if let Some(memo) = self.batch_memo_on(transaction) {
            // A batch reads its usage once and counts its own records on
            // top, as the rows it would otherwise add one by one.
            if !self.editing_past_usage_limits {
                let meter = match memo.cached::<Meter>(RECORDS_METER_MEMO, &()) {
                    Some(meter) => meter,
                    None => {
                        let meter = usage_row(transaction, self.workspace_id.0)
                            .await?
                            .meter(UsageMeter::Records);
                        memo.cache(RECORDS_METER_MEMO, &(), meter);
                        meter
                    }
                };
                Meter {
                    used: meter.used.saturating_add(memo.pending_records()),
                    ..meter
                }
                .admit(1, Utc::now())
                .map_err(RepositoryError::RecordLimitReached)?;
            }
            memo.add_records(1);
            return Ok(());
        }
        if !self.editing_past_usage_limits {
            let usage = usage_row(transaction, self.workspace_id.0).await?;
            usage
                .meter(UsageMeter::Records)
                .admit(1, Utc::now())
                .map_err(RepositoryError::RecordLimitReached)?;
        }
        add_usage_change(transaction, self.workspace_id.0, 1, 0).await
    }

    /// Counts `records` (negative to remove) in this transaction, without a
    /// limit check: deletes, and changes that move records in or out of the
    /// count, are never refused.
    pub(crate) async fn count_record_change(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        records: i64,
    ) -> Result<(), RepositoryError> {
        if let Some(memo) = self.batch_memo_on(transaction) {
            memo.add_records(records);
            return Ok(());
        }
        add_usage_change(transaction, self.workspace_id.0, records, 0).await
    }

    /// Counts a record that drops (or gains) the sample marker: it starts (or
    /// stops) counting, if nothing else excludes it. Never refused, since it
    /// is an edit.
    pub(crate) async fn count_sample_marker_change(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &super::Record,
        before: &[String],
        after: &[String],
    ) -> Result<(), RepositoryError> {
        let is_sample = |tags: &[String]| tags.iter().any(|tag| tag == SAMPLE_SYSTEM_TAG);
        let (was, is) = (is_sample(before), is_sample(after));
        if was == is
            || !self
                .record_counts_toward_usage(
                    transaction,
                    record.blueprint_id,
                    record.blueprint_version,
                    &[],
                )
                .await?
        {
            return Ok(());
        }
        self.count_record_change(transaction, if was { 1 } else { -1 })
            .await
    }

    /// Refuses uploads of `byte_size` bytes in all that the file allowance
    /// has no room for, before any bytes are written. A caller that does not
    /// know the size yet passes 1. [`Self::count_uploaded_file`] checks each
    /// file again when it is persisted.
    pub async fn check_file_uploads_allowed(&self, byte_size: i64) -> Result<(), RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        let usage = usage_row(&mut connection, self.workspace_id.0).await?;
        usage
            .meter(UsageMeter::Files)
            .admit(byte_size.max(1), Utc::now())
            .map_err(RepositoryError::FileStorageLimitReached)
    }

    /// Counts a stored file of `byte_size` bytes, refusing it when the file
    /// limit allows no more.
    pub(crate) async fn count_uploaded_file(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        byte_size: i64,
    ) -> Result<(), RepositoryError> {
        let usage = usage_row(transaction, self.workspace_id.0).await?;
        usage
            .meter(UsageMeter::Files)
            .admit(byte_size, Utc::now())
            .map_err(RepositoryError::FileStorageLimitReached)?;
        add_usage_change(transaction, self.workspace_id.0, 0, byte_size).await
    }

    /// The workspace's usage against its limits.
    pub async fn workspace_usage(&self) -> Result<WorkspaceUsage, RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        operator_workspace_usage(&mut connection, self.workspace_id.0).await
    }

    /// Recounts the workspace from its stored data now.
    pub async fn reconcile_usage(&self) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        lock_usage_row(&mut transaction, self.workspace_id.0, false).await?;
        reconcile_counts(&mut transaction, self.workspace_id.0).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Recounts after a committed catalog change, such as a publication that
    /// makes one blueprint's records part of another's. The change stands
    /// either way; maintenance recounts when this fails.
    pub(crate) async fn recount_usage_after_catalog_change(&self) {
        if let Err(error) = self.reconcile_usage().await {
            tracing::warn!(%error, workspace_id = %self.workspace_id.0, "usage recount after a catalog change failed");
        }
    }

    /// Sets the workspace's limits. A changed limit starts afresh: its grace
    /// period starts now if usage is already past it, and its warnings are
    /// sent again. Repeating the same limits changes nothing.
    pub async fn set_usage_limits(&self, limits: UsageLimits) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        lock_usage_row(&mut transaction, workspace_id, false).await?;
        let usage = usage_row(&mut transaction, workspace_id).await?;
        let changed = sqlx::query(
            "UPDATE workspace_usage SET \
               records_exceeded_at = CASE WHEN record_limit IS NOT DISTINCT FROM $2 THEN records_exceeded_at \
                 WHEN $2 IS NOT NULL AND $4 > $2 THEN now() END, \
               records_warned_percent = CASE WHEN record_limit IS NOT DISTINCT FROM $2 THEN records_warned_percent ELSE 0 END, \
               files_exceeded_at = CASE WHEN file_bytes_limit IS NOT DISTINCT FROM $3 THEN files_exceeded_at \
                 WHEN $3 IS NOT NULL AND $5 > $3 THEN now() END, \
               files_warned_percent = CASE WHEN file_bytes_limit IS NOT DISTINCT FROM $3 THEN files_warned_percent ELSE 0 END, \
               record_limit = $2, file_bytes_limit = $3, updated_at = now() \
             WHERE workspace_id = $1 \
               AND (record_limit IS DISTINCT FROM $2 OR file_bytes_limit IS DISTINCT FROM $3)",
        )
        .bind(workspace_id)
        .bind(limits.records)
        .bind(limits.file_bytes)
        .bind(usage.records)
        .bind(usage.file_bytes)
        .execute(&mut *transaction)
        .await?
        .rows_affected()
            == 1;
        if !changed {
            return Ok(());
        }
        self.with_workspace_audit_action(
            USAGE_LIMITS_UPDATED_ACTION,
            json!({ "type": "workspace", "id": workspace_id }),
            operator_metadata(json!({
                "record_limit": limits.records,
                "file_bytes_limit": limits.file_bytes,
            })),
        )
        .commit_mutation(transaction)
        .await?;
        self.refresh_usage().await
    }

    /// Maintenance for one workspace: folds committed changes, recounts when
    /// the catalog changed or the last recount is old, starts the grace period
    /// of a limit usage has passed, and warns owners and administrators of a
    /// threshold it reached. Skips the workspace when another transaction
    /// holds its usage row, which the next run retries.
    pub async fn refresh_usage(&self) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        if !lock_usage_row(&mut transaction, workspace_id, true).await? {
            return Ok(());
        }
        let before = usage_row(&mut transaction, workspace_id).await?;
        let now = Utc::now();
        let stale = before.reconciled_generation != Some(before.attricat_generation)
            || before
                .reconciled_at
                .is_none_or(|at| now - at >= USAGE_RECONCILE_INTERVAL);
        if stale {
            reconcile_counts(&mut transaction, workspace_id).await?;
        } else {
            fold_changes(&mut transaction, workspace_id).await?;
        }
        let usage = usage_row(&mut transaction, workspace_id).await?;
        sqlx::query(
            "UPDATE workspace_usage SET \
               records_exceeded_at = CASE WHEN record_limit IS NOT NULL AND $2 > record_limit \
                 THEN coalesce(records_exceeded_at, now()) ELSE records_exceeded_at END, \
               files_exceeded_at = CASE WHEN file_bytes_limit IS NOT NULL AND $3 > file_bytes_limit \
                 THEN coalesce(files_exceeded_at, now()) ELSE files_exceeded_at END, \
               records_warned_percent = $4, files_warned_percent = $5 \
             WHERE workspace_id = $1",
        )
        .bind(workspace_id)
        .bind(usage.records)
        .bind(usage.file_bytes)
        .bind(usage.meter(UsageMeter::Records).threshold_percent() as i16)
        .bind(usage.meter(UsageMeter::Files).threshold_percent() as i16)
        .execute(&mut *transaction)
        .await?;
        for meter in [UsageMeter::Records, UsageMeter::Files] {
            let measured = usage.meter(meter);
            let percent = measured.threshold_percent();
            if percent > usage.warned_percent(meter) {
                self.warn_usage_threshold(&mut transaction, meter, measured, percent)
                    .await?;
            }
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn warn_usage_threshold(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        meter: UsageMeter,
        measured: Meter,
        percent: i64,
    ) -> Result<(), RepositoryError> {
        let Some(limit) = measured.limit else {
            return Ok(());
        };
        let managers = Self::workspace_members_with_permission_on(
            transaction,
            self.workspace_id.0,
            Permission::UsageRead,
        )
        .await?;
        let what = match meter {
            UsageMeter::Records => "records",
            UsageMeter::Files => "bytes of files",
        };
        let title = if percent >= USAGE_FULL_PERCENT {
            format!(
                "This workspace reached its limit of {limit} {what}: {} are in use",
                measured.used
            )
        } else {
            format!(
                "This workspace uses {percent}% of its limit: {} of {limit} {what}",
                measured.used
            )
        };
        let notification = NewNotification {
            kind: notification_kinds::WORKSPACE_USAGE_LIMIT,
            title,
            body: None,
            actor_user_id: None,
            subject: None,
            data: json!({
                "meter": meter.as_str(),
                "percent": percent,
                "used": measured.used,
                "limit": limit,
            }),
        };
        self.notify_on(transaction, &managers, &notification)
            .await?;
        Ok(())
    }
}

impl SystemRepository {
    /// Every active workspace, which maintenance refreshes in turn.
    pub async fn usage_refresh_workspaces(&self) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(
            // A suspended workspace's background work waits, and one being
            // deleted must not get its usage row back.
            sqlx::query_scalar(
                "SELECT id FROM workspaces WHERE deleted_at IS NULL AND suspended_at IS NULL ORDER BY id",
            )
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Marks a file's objects purged, once it is deleted or found infected,
    /// and stops counting its bytes.
    /// Returns whether this call marked it, so a repeated purge counts once.
    pub async fn mark_file_purged(
        &self,
        workspace_id: Uuid,
        file_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let bytes: Option<i64> = sqlx::query_scalar(
            "UPDATE files f SET purged_at = now() WHERE f.id = $1 AND f.workspace_id = $2 AND f.purged_at IS NULL \
             RETURNING f.byte_size + (SELECT coalesce(sum(v.byte_size), 0) FROM file_variants v WHERE v.file_id = f.id AND v.workspace_id = f.workspace_id)::bigint",
        )
        .bind(file_id)
        .bind(workspace_id)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(bytes) = bytes else {
            return Ok(false);
        };
        add_usage_change(&mut transaction, workspace_id, 0, -bytes).await?;
        transaction.commit().await?;
        Ok(true)
    }
}

fn workspace_usage(usage: &UsageRow, now: DateTime<Utc>) -> WorkspaceUsage {
    WorkspaceUsage {
        records: usage.meter(UsageMeter::Records).usage(now),
        files: usage.meter(UsageMeter::Files).usage(now),
        reconciled_at: usage.reconciled_at,
    }
}

/// The usage of workspace `workspace_id`, for the operator, who reads any
/// workspace.
pub(crate) async fn operator_workspace_usage(
    connection: &mut PgConnection,
    workspace_id: Uuid,
) -> Result<WorkspaceUsage, RepositoryError> {
    let usage = usage_row(connection, workspace_id).await?;
    Ok(workspace_usage(&usage, Utc::now()))
}

/// The usage of each of `workspace_ids`, for the operator, in one query.
/// Fails like [`operator_workspace_usage`] when any of them is gone.
pub(crate) async fn operator_workspace_usages(
    connection: &mut PgConnection,
    workspace_ids: &[Uuid],
) -> Result<HashMap<Uuid, WorkspaceUsage>, RepositoryError> {
    let rows: Vec<WorkspaceUsageRow> = sqlx::query_as(USAGES_SQL)
        .bind(workspace_ids)
        .fetch_all(connection)
        .await?;
    let now = Utc::now();
    let usages: HashMap<Uuid, WorkspaceUsage> = rows
        .iter()
        .map(|row| (row.workspace_id, workspace_usage(&row.usage, now)))
        .collect();
    if workspace_ids.iter().any(|id| !usages.contains_key(id)) {
        return Err(RepositoryError::NotFound("workspace"));
    }
    Ok(usages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meter(
        used: i64,
        limit: Option<i64>,
        exceeded_days_ago: Option<i64>,
    ) -> (Meter, DateTime<Utc>) {
        let now = Utc::now();
        (
            Meter {
                used,
                limit,
                exceeded_at: exceeded_days_ago.map(|days| now - TimeDelta::days(days)),
            },
            now,
        )
    }

    #[test]
    fn unlimited_admits_everything() {
        let (meter, now) = meter(i64::MAX - 1, None, None);
        assert!(meter.admit(1, now).is_ok());
        assert_eq!(meter.state(now), UsageState::Ok);
        assert_eq!(meter.threshold_percent(), 0);
    }

    #[test]
    fn thresholds_warn_at_eighty_and_one_hundred_percent() {
        assert_eq!(meter(79, Some(100), None).0.threshold_percent(), 0);
        assert_eq!(meter(80, Some(100), None).0.threshold_percent(), 80);
        assert_eq!(meter(99, Some(100), None).0.threshold_percent(), 80);
        assert_eq!(meter(100, Some(100), None).0.threshold_percent(), 100);
        assert_eq!(meter(150, Some(100), None).0.threshold_percent(), 100);
        let (warning, now) = meter(80, Some(100), None);
        assert_eq!(warning.state(now), UsageState::Warning);
    }

    #[test]
    fn grace_allows_ten_percent_over_for_thirty_days() {
        let (before, now) = meter(100, Some(100), None);
        assert_eq!(before.allowed(now), Some(110));
        assert!(before.admit(10, now).is_ok());
        assert!(before.admit(11, now).is_err());

        let (during, now) = meter(105, Some(100), Some(29));
        assert_eq!(during.state(now), UsageState::OverLimit);
        assert!(during.admit(5, now).is_ok());
        let (full, now) = meter(110, Some(100), Some(29));
        assert_eq!(full.state(now), UsageState::Blocked);

        let (after, now) = meter(105, Some(100), Some(30));
        assert_eq!(after.allowed(now), Some(100));
        assert_eq!(after.state(now), UsageState::Blocked);
        let refused = after.admit(1, now).unwrap_err();
        assert_eq!(
            (refused.used, refused.limit, refused.allowed),
            (105, 100, 100)
        );

        // Back under the limit after the grace period: up to the limit again.
        let (under, now) = meter(99, Some(100), Some(60));
        assert!(under.admit(1, now).is_ok());
        assert!(under.admit(2, now).is_err());
    }

    #[test]
    fn the_allowance_does_not_overflow() {
        let (huge, now) = meter(0, Some(i64::MAX), None);
        assert_eq!(huge.allowed(now), Some(i64::MAX));
        assert_eq!(meter(0, Some(1_000), None).0.allowed(now), Some(1_100));
        assert_eq!(meter(0, Some(5), None).0.allowed(now), Some(5));
        let (zero, now) = meter(0, Some(0), None);
        assert_eq!(zero.state(now), UsageState::Blocked);
    }
}

//! Rule findings: listing, acknowledging and the needs-attention tag.

use super::*;

/// Binds `$1` to `$9` of [`FINDING_FILTER`] to any query.
macro_rules! bind_finding_filter {
    ($query:expr, $workspace_id:expr, $filter:expr) => {{
        let filter: &RuleFindingFilter = $filter;
        $query
            .bind($workspace_id)
            .bind(filter.record_id)
            .bind(filter.unresolved)
            .bind(RuleFindingState::Resolved.as_str())
            .bind(filter.rule_id)
            .bind(filter.context_id)
            .bind(filter.severity.map(RuleFindingSeverity::as_str))
            .bind(filter.state.map(RuleFindingState::as_str))
            .bind(filter.blueprint_id)
    }};
}

/// The findings [`RuleFindingFilter`] matches, over `rule_findings f` with
/// binds `$1` to `$9` from [`bind_finding_filter`].
const FINDING_FILTER: &str = "f.workspace_id=$1 AND ($2::uuid IS NULL OR f.record_id=$2) AND (NOT $3 OR f.state <> $4) AND ($5::uuid IS NULL OR f.rule_id=$5) AND ($6::uuid IS NULL OR f.context_id=$6) AND ($7::text IS NULL OR f.severity=$7) AND ($8::text IS NULL OR f.state=$8) AND ($9::uuid IS NULL OR EXISTS (SELECT 1 FROM records r WHERE r.workspace_id=f.workspace_id AND r.id=f.record_id AND r.blueprint_id=$9))";

impl AttricatRepository {
    pub async fn list_rule_findings(
        &self,
        record_id: Option<Uuid>,
    ) -> Result<Vec<RuleFinding>, RepositoryError> {
        let ws = self.workspace_id.0;
        Ok(sqlx::query_as::<_, Db<RuleFinding>>("SELECT id,rule_id,rule_version,record_id,context_id,severity,message,evidence,state,acknowledged_at,resolved_at,created_at,updated_at FROM rule_findings WHERE workspace_id=$1 AND ($2::uuid IS NULL OR record_id=$2) ORDER BY updated_at DESC").bind(ws).bind(record_id).fetch_all(&self.pool).await?.into_domain())
    }

    /// Findings matching `filter`, most severe first and then newest first.
    /// The order does not depend on re-checks, so offset pages stay stable
    /// while rules run again.
    pub async fn rule_findings_page(
        &self,
        filter: &RuleFindingFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<RuleFinding>, bool), RepositoryError> {
        let ws = self.workspace_id.0;
        let query = format!(
            "SELECT f.id,f.rule_id,f.rule_version,f.record_id,f.context_id,f.severity,f.message,f.evidence,f.state,f.acknowledged_at,f.resolved_at,f.created_at,f.updated_at FROM rule_findings f WHERE {FINDING_FILTER} ORDER BY array_position($12::text[],f.severity),f.created_at DESC,f.id DESC LIMIT $10 OFFSET $11"
        );
        let mut rows = bind_finding_filter!(
            sqlx::query_as::<_, Db<RuleFinding>>(AssertSqlSafe(query.as_str())),
            ws,
            filter
        )
        .bind(limit + 1)
        .bind(offset)
        .bind(severities_most_severe_first())
        .fetch_all(&self.pool)
        .await?;
        let has_more = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        Ok((rows.into_domain(), has_more))
    }

    /// How many findings match `filter`.
    pub async fn rule_finding_count(
        &self,
        filter: &RuleFindingFilter,
    ) -> Result<i64, RepositoryError> {
        let query = format!("SELECT count(*) FROM rule_findings f WHERE {FINDING_FILTER}");
        Ok(bind_finding_filter!(
            sqlx::query_scalar(AssertSqlSafe(query.as_str())),
            self.workspace_id.0,
            filter
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Acknowledges the open findings `selection` names, at most
    /// [`MAX_BULK_ACKNOWLEDGE`] at a time, and returns how many it
    /// acknowledged. Findings already acknowledged or resolved are left.
    pub async fn acknowledge_rule_findings(
        &self,
        selection: &FindingSelection,
    ) -> Result<i64, RepositoryError> {
        let ws = self.workspace_id.0;
        let actor = self.actor_user_id();
        let mut tx = self.pool.begin().await?;
        let ids: Vec<Uuid> = match selection {
            FindingSelection::Ids(ids) => ids.clone(),
            FindingSelection::Matching(filter) => {
                let filter = RuleFindingFilter {
                    state: Some(RuleFindingState::Open),
                    unresolved: false,
                    ..filter.clone()
                };
                let query = format!(
                    "SELECT f.id FROM rule_findings f WHERE {FINDING_FILTER} ORDER BY f.id LIMIT $10"
                );
                bind_finding_filter!(
                    sqlx::query_scalar(AssertSqlSafe(query.as_str())),
                    ws,
                    &filter
                )
                .bind(MAX_BULK_ACKNOWLEDGE)
                .fetch_all(&mut *tx)
                .await?
            }
        };
        let record_ids: Vec<Uuid> = sqlx::query_scalar("UPDATE rule_findings SET state=$4,acknowledged_at=COALESCE(acknowledged_at,clock_timestamp()),acknowledged_by_user_id=COALESCE(acknowledged_by_user_id,$3),updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=ANY($2) AND state=$5 RETURNING record_id")
            .bind(ws)
            .bind(&ids)
            .bind(actor)
            .bind(RuleFindingState::Acknowledged.as_str())
            .bind(RuleFindingState::Open.as_str())
            .fetch_all(&mut *tx)
            .await?;
        let acknowledged = record_ids.len() as i64;
        let mut records = record_ids;
        records.sort();
        records.dedup();
        sync_needs_attention_tags(&mut tx, ws, &records).await?;
        self.commit_mutation(tx).await?;
        Ok(acknowledged)
    }

    /// Open and acknowledged findings, optionally of one record.
    pub async fn unresolved_rule_finding_count(
        &self,
        record_id: Option<Uuid>,
    ) -> Result<i64, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT count(*) FROM rule_findings WHERE workspace_id=$1 AND ($2::uuid IS NULL OR record_id=$2) AND state <> 'resolved'")
            .bind(self.workspace_id.0).bind(record_id).fetch_one(&self.pool).await?)
    }

    pub async fn acknowledge_rule_finding(&self, id: Uuid) -> Result<RuleFinding, RepositoryError> {
        let ws = self.workspace_id.0;
        let actor = self.actor_user_id();
        let mut tx = self.pool.begin().await?;
        let updated = sqlx::query("UPDATE rule_findings SET state='acknowledged',acknowledged_at=COALESCE(acknowledged_at,clock_timestamp()),acknowledged_by_user_id=COALESCE(acknowledged_by_user_id,$3),updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state='open'").bind(ws).bind(id).bind(actor).execute(&mut *tx).await?;
        if updated.rows_affected() == 0 {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM rule_findings WHERE workspace_id=$1 AND id=$2)",
            )
            .bind(ws)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if !exists {
                return Err(RepositoryError::NotFound("rule finding"));
            }
        }
        let finding = sqlx::query_as::<_, Db<RuleFinding>>("SELECT id,rule_id,rule_version,record_id,context_id,severity,message,evidence,state,acknowledged_at,resolved_at,created_at,updated_at FROM rule_findings WHERE workspace_id=$1 AND id=$2").bind(ws).bind(id).fetch_one(&mut *tx).await?.into_domain();
        sync_needs_attention_tags(&mut tx, ws, &[finding.record_id]).await?;
        self.commit_mutation(tx).await?;
        Ok(finding)
    }
}

/// The most findings one bulk acknowledgement changes.
pub const MAX_BULK_ACKNOWLEDGE: i64 = 5_000;

/// Which findings a bulk acknowledgement covers.
#[derive(Clone, Debug)]
pub enum FindingSelection {
    Ids(Vec<Uuid>),
    /// The open findings matching the filter; its state is ignored.
    Matching(RuleFindingFilter),
}

/// Which findings a page lists. Every set field narrows it.
#[derive(Clone, Debug, Default)]
pub struct RuleFindingFilter {
    pub record_id: Option<Uuid>,
    pub rule_id: Option<Uuid>,
    /// Findings about records of this blueprint.
    pub blueprint_id: Option<Uuid>,
    /// Findings for this context; record-wide findings have none.
    pub context_id: Option<Uuid>,
    pub severity: Option<RuleFindingSeverity>,
    pub state: Option<RuleFindingState>,
    /// Leaves out resolved findings.
    pub unresolved: bool,
}

/// Finding severity codes in the order findings are listed. A code outside
/// them has no position and sorts last.
pub(super) fn severities_most_severe_first() -> Vec<&'static str> {
    RuleFindingSeverity::ALL
        .iter()
        .rev()
        .map(|severity| severity.as_str())
        .collect()
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Brings every record's needs-attention tag in line with its findings,
    /// in pages. [`Self::initialize_workspace`] runs it at startup, which
    /// tags records whose findings predate the tag. Safe to run repeatedly.
    pub async fn reconcile_needs_attention_tags(
        &self,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        loop {
            let record_ids: Vec<Uuid> = sqlx::query_scalar(
                "SELECT DISTINCT f.record_id FROM rule_findings f
                   JOIN records e ON e.workspace_id = f.workspace_id AND e.id = f.record_id
                  WHERE f.workspace_id = $1 AND f.state = $2
                    AND NOT e.system_tags @> ARRAY[$3]
                 UNION
                 SELECT e.id FROM records e
                  WHERE e.workspace_id = $1 AND e.system_tags @> ARRAY[$3]
                    AND NOT EXISTS (SELECT 1 FROM rule_findings f
                                     WHERE f.workspace_id = e.workspace_id
                                       AND f.record_id = e.id AND f.state = $2)
                 LIMIT $4",
            )
            .bind(workspace_id)
            .bind(RuleFindingState::Open.as_str())
            .bind(NEEDS_ATTENTION_SYSTEM_TAG)
            .bind(NEEDS_ATTENTION_RECONCILE_PAGE)
            .fetch_all(&self.pool)
            .await?;
            if record_ids.is_empty() {
                return Ok(());
            }
            let mut tx = self.pool.begin().await?;
            sync_needs_attention_tags(&mut tx, workspace_id, &record_ids).await?;
            tx.commit().await?;
        }
    }
}

/// Records [`AttricatRepository::reconcile_needs_attention_tags`] fixes per
/// transaction.
const NEEDS_ATTENTION_RECONCILE_PAGE: i64 = 1_000;

/// Adds or removes [`NEEDS_ATTENTION_SYSTEM_TAG`] on `record_ids` so it shows
/// whether each record has an open finding. Rows are locked in ID order so
/// concurrent rule pages cannot deadlock. `updated_at` stays: the tag follows
/// the findings and is not an edit.
///
/// The lock and the update are separate statements on purpose: under READ
/// COMMITTED a single statement evaluates the open-finding `EXISTS` against
/// its starting snapshot even after waiting for a newer row version, so a
/// concurrent run that committed a finding meanwhile would be missed and the
/// tag dropped. Locking first makes the second statement's fresh snapshot see
/// every finding committed by the transactions it waited for.
pub(in super::super) async fn sync_needs_attention_tags(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: Uuid,
    record_ids: &[Uuid],
) -> Result<(), RepositoryError> {
    if record_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "SELECT e.id FROM records e
          WHERE e.workspace_id = $1 AND e.id = ANY($2)
          ORDER BY e.id
            FOR NO KEY UPDATE",
    )
    .bind(workspace_id)
    .bind(record_ids)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "WITH state AS (
             SELECT e.id, $3 = ANY(e.system_tags) AS tagged,
                    EXISTS (SELECT 1 FROM rule_findings f
                             WHERE f.workspace_id = e.workspace_id AND f.record_id = e.id
                               AND f.state = $4) AS open
               FROM records e
              WHERE e.workspace_id = $1 AND e.id = ANY($2))
         UPDATE records e
            SET system_tags = CASE WHEN state.open THEN array_append(e.system_tags, $3)
                                   ELSE array_remove(e.system_tags, $3) END
           FROM state
          WHERE e.workspace_id = $1 AND e.id = state.id AND state.tagged <> state.open",
    )
    .bind(workspace_id)
    .bind(record_ids)
    .bind(NEEDS_ATTENTION_SYSTEM_TAG)
    .bind(RuleFindingState::Open.as_str())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

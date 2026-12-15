use super::generations::{Generation, advance_generation};
use super::notifications::{
    NewNotification, NotificationSubject, NotificationSubjectKind, kinds as notification_kinds,
};
use super::*;
use crate::persistence_rows::{Db, IntoDomain};
use crate::{
    domain_events::DomainEvent,
    model::{
        CreateManualRuleRun, CreateRule, EnableRule, RevisionNotApplicable, Rule, RuleDetails,
        RuleDryRunFailure, RuleFinding, RuleRevision, RuleRun, RuleRunDetails, RuleWarning,
        UpdateRule,
    },
    task_queue::{TaskInsert, TaskKind},
};
use attricat_domain::states::{RevisionStatus, RuleFindingSeverity, RuleFindingState, RunStatus};
use attricat_rules::CompiledRule;
use chrono::Utc;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

mod findings;
mod runs;

pub(super) use findings::sync_needs_attention_tags;
pub use findings::{FindingSelection, MAX_BULK_ACKNOWLEDGE, RuleFindingFilter};

/// How many of the records a dry run flags it names. The rest are counted.
pub const DRY_RUN_FAILURE_SAMPLE: i64 = 50;

/// A rule as its current revision, with whether it is enabled. Select it
/// from [`CURRENT_RULES`].
const RULE_FIELDS: &str = "r.id,r.blueprint_id,r.context_id,r.code,r.name,r.version,r.definition,r.definition_hash,r.compiled_plan,l.enabled,(SELECT min(x.created_at) FROM rules x WHERE x.workspace_id=r.workspace_id AND x.id=r.id) AS created_at,r.created_at AS updated_at";
/// Each rule joined to its current revision.
const CURRENT_RULES: &str = "rule_lifecycles l JOIN rules r ON r.workspace_id=l.workspace_id AND r.id=l.rule_id AND r.version=l.current_version";
/// How [`AttricatRepository::lock_rule_lifecycle`] locks a rule.
#[derive(Clone, Copy)]
pub(super) enum LifecycleLock {
    /// For changing the rule.
    Update,
    /// For reading its current revision while it must not change.
    Share,
}

const REVISION_FIELDS: &str =
    "id AS rule_id,version,name,definition,definition_hash,created_by_user_id,created_at";

/// Immutable rule execution input loaded only for the task subject named by a
/// currently leased rule envelope.
pub struct ClaimedRuleRun {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_version: i64,
    pub dry_run: bool,
    pub scope_record_id: Option<Uuid>,
    pub candidate_cursor: Option<Uuid>,
    pub candidates_evaluated: i64,
    pub blueprint_id: Uuid,
    pub context_id: Option<Uuid>,
    /// The definition the run evaluates: its rule revision's, or the unsaved
    /// one a dry run was given.
    pub compiled_plan: serde_json::Value,
}

/// Evaluation reads happen before the fenced checkpoint transaction. This is
/// deliberately data-only: all findings and run progress are persisted later
/// under the task token.
pub struct RuleCandidateResult {
    pub record_id: Uuid,
    pub failed: bool,
    /// The record's blueprint revision does not fit the rule. It is neither
    /// checked nor reported, and passes.
    pub skipped: bool,
    pub message: String,
    pub evidence: serde_json::Value,
    pub evaluation_key: String,
    pub severity: String,
}

impl AttricatRepository {
    /// Locks every enabled rule's lifecycle row in share mode and returns
    /// their IDs, for reading their current revisions afterwards (see
    /// [`Self::lock_rule_lifecycle`]). A waiter rechecks `enabled` on the
    /// new row, so a rule disabled meanwhile is left out.
    pub(super) async fn lock_enabled_rule_lifecycles(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT rule_id FROM rule_lifecycles WHERE workspace_id=$1 AND enabled ORDER BY rule_id FOR SHARE",
        )
        .bind(self.workspace_id.0)
        .fetch_all(&mut **tx)
        .await?)
    }

    /// Locks a rule's lifecycle row on its own, before its current revision
    /// is read. A locking read over [`CURRENT_RULES`] would, after waiting
    /// for a concurrent revision, recheck the new lifecycle row against the
    /// superseded revision row and find no rule at all.
    pub(super) async fn lock_rule_lifecycle(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        lock: LifecycleLock,
    ) -> Result<(), RepositoryError> {
        let sql = match lock {
            LifecycleLock::Update => {
                "SELECT 1 FROM rule_lifecycles WHERE workspace_id=$1 AND rule_id=$2 FOR UPDATE"
            }
            LifecycleLock::Share => {
                "SELECT 1 FROM rule_lifecycles WHERE workspace_id=$1 AND rule_id=$2 FOR SHARE"
            }
        };
        sqlx::query(sql)
            .bind(self.workspace_id.0)
            .bind(id)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Rules, optionally of one blueprint, with the revisions they skip.
    pub async fn list_rules(
        &self,
        blueprint_id: Option<Uuid>,
    ) -> Result<Vec<RuleDetails>, RepositoryError> {
        let ws = self.workspace_id.0;
        let rules: Vec<Rule> = sqlx::query_as::<_, Db<Rule>>(AssertSqlSafe(format!(
            "SELECT {RULE_FIELDS} FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND ($2::uuid IS NULL OR r.blueprint_id=$2) ORDER BY r.name,r.id"
        )))
        .bind(ws)
        .bind(blueprint_id)
        .fetch_all(&self.pool)
        .await?
        .into_domain();
        let mut conn = self.pool.acquire().await?;
        with_applicability(&mut conn, ws, rules).await
    }

    /// The rules of a record's blueprint, with the revisions they skip, so
    /// the record's readers can name the rules its findings come from.
    pub async fn list_record_rules(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<RuleDetails>, RepositoryError> {
        let blueprint_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT blueprint_id FROM records WHERE workspace_id=$1 AND id=$2 AND deleted_at IS NULL",
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(blueprint_id) = blueprint_id else {
            return Err(RepositoryError::NotFound("record"));
        };
        // The counts span records the reader may not see.
        let mut rules = self.list_rules(Some(blueprint_id)).await?;
        for rule in &mut rules {
            rule.open_findings = None;
            rule.acknowledged_findings = None;
        }
        Ok(rules)
    }

    pub async fn get_rule(&self, id: Uuid) -> Result<Option<Rule>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Rule>>(AssertSqlSafe(format!(
            "SELECT {RULE_FIELDS} FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.rule_id=$2"
        )))
        .bind(self.workspace_id.0)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    /// The rule a mutation just committed.
    async fn saved_rule(&self, id: Uuid) -> Result<Rule, RepositoryError> {
        self.get_rule(id)
            .await?
            .ok_or(RepositoryError::NotFound("rule"))
    }

    /// A rule with the revisions of its blueprint it skips.
    pub async fn get_rule_details(&self, id: Uuid) -> Result<Option<RuleDetails>, RepositoryError> {
        let Some(rule) = self.get_rule(id).await? else {
            return Ok(None);
        };
        let mut conn = self.pool.acquire().await?;
        Ok(
            with_applicability(&mut conn, self.workspace_id.0, vec![rule])
                .await?
                .pop(),
        )
    }

    /// Every saved revision of a rule, newest first: its changelog.
    pub async fn list_rule_revisions(
        &self,
        id: Uuid,
    ) -> Result<Vec<RuleRevision>, RepositoryError> {
        let revisions: Vec<RuleRevision> = sqlx::query_as::<_, Db<RuleRevision>>(AssertSqlSafe(format!(
            "SELECT {REVISION_FIELDS} FROM rules WHERE workspace_id=$1 AND id=$2 ORDER BY version DESC"
        )))
        .bind(self.workspace_id.0)
        .bind(id)
        .fetch_all(&self.pool)
        .await?
        .into_domain();
        if revisions.is_empty() {
            return Err(RepositoryError::NotFound("rule"));
        }
        Ok(revisions)
    }

    pub async fn get_rule_revision(
        &self,
        id: Uuid,
        version: i64,
    ) -> Result<Option<RuleRevision>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<RuleRevision>>(AssertSqlSafe(format!(
            "SELECT {REVISION_FIELDS} FROM rules WHERE workspace_id=$1 AND id=$2 AND version=$3"
        )))
        .bind(self.workspace_id.0)
        .bind(id)
        .bind(version)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn create_rule(&self, input: CreateRule) -> Result<Rule, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let id = self
            .create_rule_in_transaction(&mut tx, Uuid::new_v4(), input)
            .await?;
        self.commit_mutation(tx).await?;
        self.saved_rule(id).await
    }

    /// Runs the checks `create_rule` applies to a definition and its blueprint
    /// and context, without storing anything.
    pub async fn validate_rule(&self, input: &CreateRule) -> Result<CompiledRule, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let compiled = self.check_new_rule(&mut tx, input).await?;
        tx.rollback().await?;
        Ok(compiled)
    }

    /// Compiles a new rule and checks it against its blueprint and optional
    /// context.
    async fn check_new_rule(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        input: &CreateRule,
    ) -> Result<CompiledRule, RepositoryError> {
        let compiled = compile_rule(&input.definition)?;
        let ws = self.workspace_id.0;
        check_rule_fits(tx, ws, input.blueprint_id, &compiled).await?;
        if let Some(context_id) = input.context_id {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM attribute_contexts WHERE id=$1 AND workspace_id=$2)",
            )
            .bind(context_id)
            .bind(ws)
            .fetch_one(&mut **tx)
            .await?;
            if !exists {
                return Err(RepositoryError::InvalidContext);
            }
        }
        Ok(compiled)
    }

    /// Serializes every writer of a rule code in this workspace until the
    /// transaction ends and returns the rules that already use it. A rule
    /// code names one rule per workspace.
    pub(super) async fn lock_rule_code(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        code: &str,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let ws = self.workspace_id.0;
        lock_rule_code_writers(tx, ws, code).await?;
        Ok(
            sqlx::query_scalar("SELECT DISTINCT id FROM rules WHERE workspace_id=$1 AND code=$2")
                .bind(ws)
                .bind(code)
                .fetch_all(&mut **tx)
                .await?,
        )
    }

    /// Shared mutation seam for callers that create a rule with a chosen id
    /// as part of a larger transaction, such as seed application. The rule
    /// starts disabled with its first revision current.
    pub(super) async fn create_rule_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        input: CreateRule,
    ) -> Result<Uuid, RepositoryError> {
        let compiled = self.check_new_rule(tx, &input).await?;
        let ws = self.workspace_id.0;
        if !self.lock_rule_code(tx, &compiled.code).await?.is_empty() {
            return Err(RepositoryError::CodeTaken(CodedResource::Rule));
        }
        let plan = compiled_plan(&compiled)?;
        sqlx::query("INSERT INTO rules(id,workspace_id,blueprint_id,context_id,code,name,version,definition,definition_hash,compiled_plan,created_by_user_id) VALUES($1,$2,$3,$4,$5,$6,1,$7,$8,$9,$10)").bind(id).bind(ws).bind(input.blueprint_id).bind(input.context_id).bind(&compiled.code).bind(&compiled.name).bind(input.definition).bind(&compiled.raw_definition_hash).bind(plan).bind(self.actor_user_id()).execute(&mut **tx).await?;
        sqlx::query(
            "INSERT INTO rule_lifecycles(rule_id,workspace_id,current_version) VALUES($1,$2,1)",
        )
        .bind(id)
        .bind(ws)
        .execute(&mut **tx)
        .await?;
        Ok(id)
    }

    /// Saves a changed definition as the rule's new current revision. Findings
    /// of earlier definitions are resolved; an enabled rule moves its
    /// schedules to the new revision and re-checks every record. An enforcing
    /// definition of an enabled rule passes the same dry-run gate as enabling.
    pub async fn update_rule(&self, id: Uuid, input: UpdateRule) -> Result<Rule, RepositoryError> {
        let compiled = compile_rule(&input.definition)?;
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        self.lock_rule_lifecycle(&mut tx, id, LifecycleLock::Update)
            .await?;
        let current: Option<(i64, String, Uuid, String, bool)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT r.version,r.code,r.blueprint_id,r.definition_hash,l.enabled FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.rule_id=$2"
        )))
        .bind(ws)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((version, code, blueprint_id, definition_hash, enabled)) = current else {
            return Err(RepositoryError::NotFound("rule"));
        };
        if input
            .expected_version
            .is_some_and(|expected| expected != version)
        {
            return Err(RepositoryError::StaleRule { version });
        }
        if code != compiled.code {
            return Err(RepositoryError::InvalidRuleDefinition(
                "rule code cannot change across revisions".into(),
            ));
        }
        // Only the current revision counts, as for blueprints: returning to
        // an earlier definition is a change.
        if definition_hash == compiled.raw_definition_hash {
            return Err(RepositoryError::RuleRevisionUnchanged { version });
        }
        check_rule_fits(&mut tx, ws, blueprint_id, &compiled).await?;
        if enabled && compiled.enforcement.is_some() {
            self.dry_run_gate(
                &mut tx,
                id,
                blueprint_id,
                &compiled.raw_definition_hash,
                input.accept_existing_violations,
            )
            .await?;
        }
        let next: i64 =
            sqlx::query_scalar("SELECT max(version)+1 FROM rules WHERE workspace_id=$1 AND id=$2")
                .bind(ws)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        let plan = compiled_plan(&compiled)?;
        sqlx::query("INSERT INTO rules(id,workspace_id,blueprint_id,context_id,code,name,version,definition,definition_hash,compiled_plan,created_by_user_id) SELECT id,workspace_id,blueprint_id,context_id,$3,$4,$5,$6,$7,$8,$9 FROM rules WHERE workspace_id=$1 AND id=$2 AND version=$10").bind(ws).bind(id).bind(&compiled.code).bind(&compiled.name).bind(next).bind(&input.definition).bind(&compiled.raw_definition_hash).bind(plan).bind(self.actor_user_id()).bind(version).execute(&mut *tx).await?;
        sqlx::query("UPDATE rule_lifecycles SET current_version=$3,updated_at=now() WHERE workspace_id=$1 AND rule_id=$2")
            .bind(ws).bind(id).bind(next).execute(&mut *tx).await?;
        // Before the record rows below, the order `disable_rule` locks them in.
        advance_generation(&mut tx, ws, Generation::Attricat).await?;
        // Findings belong to the definition that reported them.
        let superseded: Vec<Uuid> = sqlx::query_scalar("UPDATE rule_findings SET state=$4,resolved_at=clock_timestamp(),resolved_by_run_id=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND rule_id=$2 AND evaluation_key<>$3 AND state<>$4 RETURNING record_id")
            .bind(ws).bind(id).bind(&compiled.raw_definition_hash).bind(RuleFindingState::Resolved.as_str()).fetch_all(&mut *tx).await?;
        sync_needs_attention_tags(&mut tx, ws, &superseded).await?;
        // Unfinished runs would report against the previous definition.
        self.cancel_unfinished_rule_runs(&mut tx, id, false).await?;
        if enabled {
            sqlx::query("DELETE FROM rule_schedule_states WHERE workspace_id=$1 AND rule_id=$2")
                .bind(ws)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            self.start_rule_schedules(&mut tx, id, next, &compiled)
                .await?;
            self.start_full_rule_run(
                &mut tx,
                Uuid::new_v4(),
                id,
                next,
                &compiled.raw_definition_hash,
                format!("revision:{next}"),
            )
            .await?;
        }
        self.commit_mutation(tx).await?;
        self.saved_rule(id).await
    }

    /// Enables a rule's current revision. An enforcing rule first needs a
    /// completed full dry run of that definition, unless its blueprint has no
    /// live records; existing violations must be accepted explicitly.
    pub async fn enable_rule(
        &self,
        id: Uuid,
        options: EnableRule,
    ) -> Result<Rule, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.enable_rule_in_transaction(&mut tx, id, options.accept_existing_violations)
            .await?;
        self.commit_mutation(tx).await?;
        self.saved_rule(id).await
    }

    /// The enable path shared by every caller, gate included.
    pub(super) async fn enable_rule_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        accept_existing_violations: bool,
    ) -> Result<(), RepositoryError> {
        let ws = self.workspace_id.0;
        self.lock_rule_lifecycle(tx, id, LifecycleLock::Update)
            .await?;
        let current: Option<(i64, Uuid, serde_json::Value, bool)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT r.version,r.blueprint_id,r.compiled_plan,(NOT l.enabled AND l.disabled_at IS NOT NULL) FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.rule_id=$2"
        )))
        .bind(ws)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((version, blueprint_id, plan, re_enabling)) = current else {
            return Err(RepositoryError::NotFound("rule"));
        };
        let compiled = stored_rule(plan)?;
        if compiled.enforcement.is_some() {
            self.dry_run_gate(
                tx,
                id,
                blueprint_id,
                &compiled.raw_definition_hash,
                accept_existing_violations,
            )
            .await?;
        }
        // Occurrences missed while disabled are not owed; catching up one at a
        // time would hold back the schedule for hours.
        if re_enabling {
            sqlx::query("DELETE FROM rule_schedule_states WHERE workspace_id=$1 AND rule_id=$2")
                .bind(ws)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        sqlx::query("UPDATE rule_lifecycles SET activation_sequence=CASE WHEN enabled THEN activation_sequence ELSE (SELECT COALESCE(max(sequence),0) FROM domain_events WHERE workspace_id=$1) END,enabled=true,enabled_at=now(),disabled_at=NULL,updated_at=now() WHERE workspace_id=$1 AND rule_id=$2").bind(ws).bind(id).execute(&mut **tx).await?;
        advance_generation(tx, ws, Generation::Attricat).await?;
        self.start_rule_schedules(tx, id, version, &compiled)
            .await?;
        // Disabling resolved the rule's findings; check every record again
        // so they come back at once rather than on the next trigger. A new
        // rule waits for its triggers.
        if re_enabling {
            let run_id = Uuid::new_v4();
            self.start_full_rule_run(
                tx,
                run_id,
                id,
                version,
                &compiled.raw_definition_hash,
                format!("enable:{run_id}"),
            )
            .await?;
        }
        Ok(())
    }

    /// Queues a manual run that checks every record against a rule revision.
    async fn start_full_rule_run(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run_id: Uuid,
        rule_id: Uuid,
        version: i64,
        definition_hash: &str,
        idempotency_key: String,
    ) -> Result<(), RepositoryError> {
        sqlx::query("INSERT INTO rule_runs(id,workspace_id,rule_id,rule_version,definition_hash,source,idempotency_key) VALUES($1,$2,$3,$4,$5,'manual',$6)")
            .bind(run_id)
            .bind(self.workspace_id.0)
            .bind(rule_id)
            .bind(version)
            .bind(definition_hash)
            .bind(idempotency_key)
            .execute(&mut **tx)
            .await?;
        self.enqueue_rule_task(tx, run_id).await
    }

    /// The dry-run gate for an enforcing definition, by its hash. A blueprint
    /// without live records needs none; otherwise the latest completed full
    /// dry run of the definition decides.
    async fn dry_run_gate(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        rule_id: Uuid,
        blueprint_id: Uuid,
        definition_hash: &str,
        accept_existing_violations: bool,
    ) -> Result<(), RepositoryError> {
        let ws = self.workspace_id.0;
        let has_records: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND blueprint_id=$2 AND deleted_at IS NULL)")
            .bind(ws).bind(blueprint_id).fetch_one(&mut **tx).await?;
        if !has_records {
            return Ok(());
        }
        let latest: Option<(i64, bool)> = sqlx::query_as("SELECT findings_created,truncated FROM rule_runs WHERE workspace_id=$1 AND rule_id=$2 AND definition_hash=$3 AND dry_run AND scope_record_id IS NULL AND status='completed' ORDER BY completed_at DESC LIMIT 1")
            .bind(ws).bind(rule_id).bind(definition_hash).fetch_optional(&mut **tx).await?;
        dry_run_verdict(latest, accept_existing_violations)
    }

    /// Starts the schedule cursors of a rule revision's schedule triggers.
    async fn start_rule_schedules(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        version: i64,
        compiled: &CompiledRule,
    ) -> Result<(), RepositoryError> {
        for (index, trigger) in compiled.triggers.iter().enumerate() {
            let attricat_rules::Trigger::Schedule { cron, .. } = trigger else {
                continue;
            };
            let schedule = attricat_rules::parse_six_field_cron(cron).map_err(|_| {
                RepositoryError::InvalidRuleDefinition("stored schedule cron is invalid".into())
            })?;
            let next = schedule.after(&Utc::now()).next().ok_or_else(|| {
                RepositoryError::InvalidRuleDefinition("schedule has no future occurrence".into())
            })?;
            sqlx::query("INSERT INTO rule_schedule_states(workspace_id,rule_id,rule_version,trigger_index,next_run_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING").bind(self.workspace_id.0).bind(id).bind(version).bind(index as i32).bind(next).execute(&mut **tx).await?;
        }
        Ok(())
    }

    pub async fn disable_rule(&self, id: Uuid) -> Result<Rule, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        if sqlx::query("UPDATE rule_lifecycles SET enabled=false,disabled_at=now(),updated_at=now() WHERE workspace_id=$1 AND rule_id=$2").bind(ws).bind(id).execute(&mut *tx).await?.rows_affected()==0{return Err(RepositoryError::NotFound("rule"));}
        advance_generation(&mut tx, ws, Generation::Attricat).await?;
        self.cancel_unfinished_rule_runs(&mut tx, id, true).await?;
        // A disabled rule reports nothing, so its findings no longer count
        // against records. Enabling it checks every record again.
        let mut released: Vec<Uuid> = sqlx::query_scalar("UPDATE rule_findings SET state=$3,resolved_at=clock_timestamp(),resolved_by_run_id=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND rule_id=$2 AND state<>$3 RETURNING record_id")
            .bind(ws).bind(id).bind(RuleFindingState::Resolved.as_str()).fetch_all(&mut *tx).await?;
        released.sort();
        released.dedup();
        sync_needs_attention_tags(&mut tx, ws, &released).await?;
        self.commit_mutation(tx).await?;
        self.saved_rule(id).await
    }

    /// Cancels a rule's pending and leased runs, and their queued tasks.
    /// Dry runs are kept unless `dry_runs` is set: they report nothing.
    async fn cancel_unfinished_rule_runs(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        dry_runs: bool,
    ) -> Result<(), RepositoryError> {
        let ws = self.workspace_id.0;
        sqlx::query("UPDATE rule_runs SET status='cancelled',cancelled_at=clock_timestamp(),lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND rule_id=$2 AND status IN ('pending','leased') AND ($3 OR NOT dry_run)").bind(ws).bind(id).bind(dry_runs).execute(&mut **tx).await?;
        let queued_tasks: Vec<Uuid> = sqlx::query_scalar("SELECT t.id FROM tasks t JOIN rule_runs rr ON rr.id=t.subject_id WHERE t.workspace_id=$1 AND t.kind='rule_run.v1' AND t.status='queued' AND rr.rule_id=$2 AND rr.status='cancelled' FOR UPDATE OF t")
            .bind(ws).bind(id).fetch_all(&mut **tx).await?;
        for task_id in queued_tasks {
            self.cancel_queued_task(tx, task_id).await?;
        }
        Ok(())
    }

    /// Finds the enabled rules of a blueprint that do not fit a revision just
    /// published, and tells every member who manages rules, except the
    /// publisher. Publishing goes ahead; the rules skip the revision's records.
    pub(super) async fn warn_about_rules_not_fitting(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        blueprint: &crate::model::Blueprint,
    ) -> Result<Vec<RuleWarning>, RepositoryError> {
        let ws = self.workspace_id.0;
        let rules: Vec<(Uuid, String, String, serde_json::Value)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT r.id,r.code,r.name,r.compiled_plan FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.enabled AND r.blueprint_id=$2 ORDER BY r.name,r.id"
        )))
        .bind(ws)
        .bind(blueprint.id)
        .fetch_all(&mut **tx)
        .await?;
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        let attributes = super::checks::revision_attributes(tx, ws, &[blueprint.id])
            .await?
            .remove(&(blueprint.id, blueprint.version))
            .unwrap_or_default();
        let mut warnings = Vec::new();
        for (rule_id, code, name, plan) in rules {
            if let Err(error) = attricat_rules::applicability(&stored_rule(plan)?, &attributes) {
                warnings.push(RuleWarning {
                    rule_id,
                    code,
                    name,
                    reason: error.reason,
                    message: error.message,
                });
            }
        }
        if warnings.is_empty() {
            return Ok(warnings);
        }
        let managers = Self::workspace_members_with_permission_on(
            tx,
            ws,
            attricat_domain::permissions::Permission::RulesManage,
        )
        .await?;
        for warning in &warnings {
            let notification = NewNotification {
                kind: notification_kinds::RULE_NOT_APPLICABLE,
                title: format!(
                    "Revision {} of {} no longer fits the data quality rule \"{}\"",
                    blueprint.version, blueprint.name, warning.name
                ),
                body: Some(warning.message.clone()),
                actor_user_id: self.actor_user_id(),
                subject: Some(NotificationSubject {
                    kind: NotificationSubjectKind::Rule,
                    id: warning.rule_id,
                }),
                data: serde_json::json!({
                    "rule_name": warning.name,
                    "blueprint_id": blueprint.id,
                    "blueprint_name": blueprint.name,
                    "blueprint_version": blueprint.version,
                    "reason": warning.reason,
                }),
            };
            self.notify_on(tx, &managers, &notification).await?;
        }
        Ok(warnings)
    }

    /// The signed-in user who causes this request's writes, if any.
    pub(crate) fn actor_user_id(&self) -> Option<Uuid> {
        self.audit_context
            .as_ref()
            .and_then(|context| context.actor_user_id)
    }
}

/// Decides the dry-run gate from the latest completed full dry run, given as
/// its violation count and whether it stopped at the candidate cap. A
/// truncated dry run missed candidates, so it counts only when existing
/// violations are accepted.
fn dry_run_verdict(
    latest: Option<(i64, bool)>,
    accept_existing_violations: bool,
) -> Result<(), RepositoryError> {
    match latest {
        None => Err(RepositoryError::RuleDryRunRequired),
        Some((count, true)) if !accept_existing_violations => {
            Err(RepositoryError::RuleDryRunTruncated(count))
        }
        Some((count, _)) if count > 0 && !accept_existing_violations => {
            Err(RepositoryError::RuleHasExistingViolations(count))
        }
        Some(_) => Ok(()),
    }
}

fn compile_rule(definition: &str) -> Result<CompiledRule, RepositoryError> {
    attricat_rules::compile(definition)
        .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))
}

/// The compiled plan stored with a rule revision or an unsaved dry run.
fn compiled_plan(compiled: &CompiledRule) -> Result<serde_json::Value, RepositoryError> {
    serde_json::to_value(compiled)
        .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))
}

/// A rule revision's stored compiled plan.
fn stored_rule(plan: serde_json::Value) -> Result<CompiledRule, RepositoryError> {
    serde_json::from_value(plan)
        .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))
}

/// The newest published revision of a blueprint, which a rule being saved
/// must fit.
async fn latest_published_revision(
    conn: &mut sqlx::PgConnection,
    workspace_id: Uuid,
    blueprint_id: Uuid,
) -> Result<i64, RepositoryError> {
    sqlx::query_scalar::<_, Option<i64>>(
        "SELECT max(version) FROM blueprints WHERE workspace_id=$1 AND id=$2 AND status=$3 AND deleted_at IS NULL",
    )
    .bind(workspace_id)
    .bind(blueprint_id)
    .bind(RevisionStatus::Published.as_str())
    .fetch_one(conn)
    .await?
    .ok_or(RepositoryError::BlueprintNotPublished)
}

/// Checks a rule being saved against its blueprint's latest published
/// revision. Earlier revisions it does not fit are skipped, not refused.
async fn check_rule_fits(
    conn: &mut sqlx::PgConnection,
    workspace_id: Uuid,
    blueprint_id: Uuid,
    rule: &CompiledRule,
) -> Result<(), RepositoryError> {
    let version = latest_published_revision(conn, workspace_id, blueprint_id).await?;
    let attributes = super::checks::revision_attributes(conn, workspace_id, &[blueprint_id])
        .await?
        .remove(&(blueprint_id, version))
        .unwrap_or_default();
    attricat_rules::applicability(rule, &attributes)
        .map_err(|error| RepositoryError::InvalidRuleDefinition(error.message))?;
    attricat_rules::check_option_values(rule, &attributes)
        .map_err(RepositoryError::InvalidRuleDefinition)
}

/// Adds to each rule the revisions of its blueprint it does not fit, among
/// the latest published revision and those with live records.
async fn with_applicability(
    conn: &mut sqlx::PgConnection,
    workspace_id: Uuid,
    rules: Vec<Rule>,
) -> Result<Vec<RuleDetails>, RepositoryError> {
    let mut blueprint_ids: Vec<Uuid> = rules.iter().map(|rule| rule.blueprint_id).collect();
    blueprint_ids.sort();
    blueprint_ids.dedup();
    let revisions: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT b.id, b.version FROM blueprints b
          WHERE b.workspace_id = $1 AND b.id = ANY($2) AND b.deleted_at IS NULL
            AND (EXISTS (SELECT 1 FROM records e
                          WHERE e.workspace_id = b.workspace_id AND e.blueprint_id = b.id
                            AND e.blueprint_version = b.version AND e.deleted_at IS NULL)
                 OR b.version = (SELECT max(p.version) FROM blueprints p
                                  WHERE p.workspace_id = b.workspace_id AND p.id = b.id
                                    AND p.status = $3 AND p.deleted_at IS NULL))
          ORDER BY b.id, b.version",
    )
    .bind(workspace_id)
    .bind(&blueprint_ids)
    .bind(RevisionStatus::Published.as_str())
    .fetch_all(&mut *conn)
    .await?;
    let attributes = super::checks::revision_attributes(conn, workspace_id, &blueprint_ids).await?;
    let rule_ids: Vec<Uuid> = rules.iter().map(|rule| rule.id).collect();
    let finding_counts: std::collections::HashMap<Uuid, (i64, i64)> =
        sqlx::query_as::<_, (Uuid, i64, i64)>(
            "SELECT rule_id, count(*) FILTER (WHERE state = $3), count(*) FILTER (WHERE state = $4)
           FROM rule_findings
          WHERE workspace_id = $1 AND rule_id = ANY($2) AND state IN ($3, $4)
          GROUP BY rule_id",
        )
        .bind(workspace_id)
        .bind(&rule_ids)
        .bind(RuleFindingState::Open.as_str())
        .bind(RuleFindingState::Acknowledged.as_str())
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|(rule_id, open, acknowledged)| (rule_id, (open, acknowledged)))
        .collect();
    let none = attricat_rules::RevisionAttributes::default();
    rules
        .into_iter()
        .map(|rule| {
            let compiled = stored_rule(rule.compiled_plan.clone())?;
            let not_applicable = revisions
                .iter()
                .filter(|(blueprint_id, _)| *blueprint_id == rule.blueprint_id)
                .filter_map(|key| {
                    let revision = attributes.get(key).unwrap_or(&none);
                    attricat_rules::applicability(&compiled, revision)
                        .err()
                        .map(|error| RevisionNotApplicable {
                            blueprint_version: key.1,
                            reason: error.reason,
                            message: error.message,
                        })
                })
                .collect();
            let (open_findings, acknowledged_findings) =
                finding_counts.get(&rule.id).copied().unwrap_or_default();
            Ok(RuleDetails {
                rule,
                not_applicable,
                open_findings: Some(open_findings),
                acknowledged_findings: Some(acknowledged_findings),
            })
        })
        .collect()
}

/// Which runs a page lists. Every set field narrows it.
#[derive(Clone, Debug, Default)]
pub struct RuleRunFilter {
    pub rule_id: Option<Uuid>,
    pub record_id: Option<Uuid>,
    /// `true` keeps runs that checked one record, such as after an edit;
    /// `false` keeps runs over every record.
    pub record_scoped: Option<bool>,
}

/// Serializes the revisions of one rule code in a workspace.
pub(super) async fn lock_rule_code_writers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: Uuid,
    code: &str,
) -> Result<(), RepositoryError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("rule-code:{workspace_id}:{code}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::findings::severities_most_severe_first;
    use super::*;

    #[test]
    fn findings_list_the_most_severe_first() {
        assert_eq!(
            severities_most_severe_first(),
            ["critical", "error", "warning", "info"]
        );
    }

    #[test]
    fn dry_run_gate_requires_a_complete_dry_run_or_accepted_violations() {
        assert!(matches!(
            dry_run_verdict(None, true),
            Err(RepositoryError::RuleDryRunRequired)
        ));
        assert!(dry_run_verdict(Some((0, false)), false).is_ok());
        assert!(matches!(
            dry_run_verdict(Some((3, false)), false),
            Err(RepositoryError::RuleHasExistingViolations(3))
        ));
        assert!(dry_run_verdict(Some((3, false)), true).is_ok());
        // A dry run that stopped at the candidate cap never proves the
        // remaining records pass.
        assert!(matches!(
            dry_run_verdict(Some((0, true)), false),
            Err(RepositoryError::RuleDryRunTruncated(0))
        ));
        assert!(matches!(
            dry_run_verdict(Some((3, true)), false),
            Err(RepositoryError::RuleDryRunTruncated(3))
        ));
        assert!(dry_run_verdict(Some((0, true)), true).is_ok());
    }
}

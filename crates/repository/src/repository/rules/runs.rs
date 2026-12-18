//! Rule runs: starting, scheduling, evaluating and checkpointing them.

use super::*;

type RuleRunTaskRow = (
    String,
    Uuid,
    Uuid,
    i64,
    bool,
    Option<Uuid>,
    Option<Uuid>,
    i64,
    Uuid,
    Option<Uuid>,
    serde_json::Value,
);

/// The columns of a [`RuleRun`].
const RUN_FIELDS: &str = "id,rule_id,rule_version,definition_hash,source,dry_run,scope_record_id,status,candidate_cursor,candidates_evaluated,candidates_skipped,findings_created,findings_resolved,attempts,last_error,truncated,completed_at,created_at";

/// A durable run to create: `(rule, rule version, definition hash, scope
/// record, idempotency key)`.
type NewRuleRun = (Uuid, i64, String, Uuid, String);

/// A manual run to create, identified by its rule revision and idempotency
/// key.
struct ManualRuleRun<'a> {
    rule_id: Uuid,
    version: i64,
    definition_hash: &'a str,
    /// The compiled definition a dry run checks instead of the revision's.
    unsaved_plan: Option<serde_json::Value>,
    dry_run: bool,
    record_id: Option<Uuid>,
    idempotency_key: &'a str,
}

impl AttricatRepository {
    pub(super) async fn enqueue_rule_task(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run_id: Uuid,
    ) -> Result<(), RepositoryError> {
        self.enqueue_task(
            tx,
            TaskInsert {
                workspace_id: self.workspace_id.0,
                kind: TaskKind::RuleRunV1,
                subject_id: run_id,
                generation: 0,
                payload: serde_json::json!({}),
                correlation_id: None,
                causation_id: None,
            },
        )
        .await?;
        Ok(())
    }

    /// Creates a durable, idempotent manual run of the rule's current
    /// revision. A normal run needs the rule enabled; a dry run may instead
    /// check an unsaved `definition`. An optional record scope is checked
    /// before enqueueing, so callers cannot turn a manual request into an
    /// arbitrary cross-workspace scan.
    pub async fn create_manual_rule_run(
        &self,
        rule_id: Uuid,
        input: CreateManualRuleRun,
    ) -> Result<Uuid, RepositoryError> {
        check_manual_idempotency_key(&input.idempotency_key)?;
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        self.lock_rule_lifecycle(&mut tx, rule_id, LifecycleLock::Share)
            .await?;
        let current: Option<(i64, String, Uuid, String, bool)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT r.version,r.code,r.blueprint_id,r.definition_hash,l.enabled FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.rule_id=$2"
        )))
        .bind(ws)
        .bind(rule_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((version, code, blueprint_id, current_hash, enabled)) = current else {
            return Err(RepositoryError::NotFound("rule"));
        };
        let (definition_hash, plan) = match &input.definition {
            Some(_) if !input.dry_run => {
                return Err(RepositoryError::InvalidRuleDefinition(
                    "only a dry run can check an unsaved definition".into(),
                ));
            }
            Some(definition) => {
                let compiled = compile_rule(definition)?;
                if compiled.code != code {
                    return Err(RepositoryError::InvalidRuleDefinition(
                        "rule code cannot change across revisions".into(),
                    ));
                }
                check_rule_fits(&mut tx, ws, blueprint_id, &compiled).await?;
                let plan = compiled_plan(&compiled)?;
                (compiled.raw_definition_hash, Some(plan))
            }
            None => (current_hash, None),
        };
        if !input.dry_run && !enabled {
            return Err(RepositoryError::RuleNotEnabled);
        }
        if let Some(record_id) = input.record_id {
            let matches: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM records WHERE id=$2 AND workspace_id=$1 AND deleted_at IS NULL AND blueprint_id=$3)")
                .bind(ws).bind(record_id).bind(blueprint_id).fetch_one(&mut *tx).await?;
            if !matches {
                return Err(RepositoryError::NotFound("record in rule blueprint"));
            }
        }
        let (id, created) = self
            .ensure_manual_rule_run(
                &mut tx,
                ManualRuleRun {
                    rule_id,
                    version,
                    definition_hash: &definition_hash,
                    unsaved_plan: plan,
                    dry_run: input.dry_run,
                    record_id: input.record_id,
                    idempotency_key: &input.idempotency_key,
                },
            )
            .await?;
        if created {
            self.commit_mutation(tx).await?;
        } else {
            tx.commit().await?;
        }
        Ok(id)
    }

    /// Creates and queues a manual run unless one with its idempotency key
    /// exists. Returns the run and whether it is new.
    async fn ensure_manual_rule_run(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run: ManualRuleRun<'_>,
    ) -> Result<(Uuid, bool), RepositoryError> {
        let ws = self.workspace_id.0;
        let inserted: Option<Uuid> = sqlx::query_scalar("INSERT INTO rule_runs(id,workspace_id,rule_id,rule_version,definition_hash,compiled_plan,source,dry_run,scope_record_id,idempotency_key) VALUES($1,$2,$3,$4,$5,$6,'manual',$7,$8,$9) ON CONFLICT(workspace_id,rule_id,rule_version,source,idempotency_key) DO NOTHING RETURNING id")
            .bind(Uuid::new_v4())
            .bind(ws)
            .bind(run.rule_id)
            .bind(run.version)
            .bind(run.definition_hash)
            .bind(run.unsaved_plan)
            .bind(run.dry_run)
            .bind(run.record_id)
            .bind(run.idempotency_key)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some(id) = inserted {
            self.enqueue_rule_task(tx, id).await?;
            return Ok((id, true));
        }
        let existing = sqlx::query_scalar("SELECT id FROM rule_runs WHERE workspace_id=$1 AND rule_id=$2 AND rule_version=$3 AND source='manual' AND idempotency_key=$4")
            .bind(ws)
            .bind(run.rule_id)
            .bind(run.version)
            .bind(run.idempotency_key)
            .fetch_one(&mut **tx)
            .await?;
        Ok((existing, false))
    }

    /// Re-checks one record against every enabled rule of its blueprint
    /// with idempotent record-scoped manual runs. Returns the run of each
    /// rule, including runs an earlier request with the same key created.
    pub async fn create_record_rule_runs(
        &self,
        record_id: Uuid,
        idempotency_key: &str,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        check_manual_idempotency_key(idempotency_key)?;
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND id=$2 AND deleted_at IS NULL)",
        )
        .bind(ws)
        .bind(record_id)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            return Err(RepositoryError::NotFound("record"));
        }
        let enabled = self.lock_enabled_rule_lifecycles(&mut tx).await?;
        let rules: Vec<(Uuid, i64, String)> = sqlx::query_as(AssertSqlSafe(format!("SELECT r.id,r.version,r.definition_hash FROM {CURRENT_RULES} JOIN records e ON e.id=$2 AND e.workspace_id=l.workspace_id AND e.blueprint_id=r.blueprint_id WHERE l.workspace_id=$1 AND l.rule_id=ANY($3) ORDER BY r.id")))
            .bind(ws).bind(record_id).bind(&enabled).fetch_all(&mut *tx).await?;
        let mut ids = Vec::with_capacity(rules.len());
        let mut created = false;
        for (rule_id, version, definition_hash) in rules {
            let (id, new) = self
                .ensure_manual_rule_run(
                    &mut tx,
                    ManualRuleRun {
                        rule_id,
                        version,
                        definition_hash: &definition_hash,
                        unsaved_plan: None,
                        dry_run: false,
                        record_id: Some(record_id),
                        idempotency_key,
                    },
                )
                .await?;
            created |= new;
            ids.push(id);
        }
        if created {
            self.commit_mutation(tx).await?;
        } else {
            tx.commit().await?;
        }
        Ok(ids)
    }

    /// Event intake only creates bounded record-scoped work. It never executes on the outbox lease.
    pub async fn fan_out_rule_runs(&self, event: &DomainEvent) -> Result<u64, RepositoryError> {
        if event.aggregate_kind != "record" || event.source_name.starts_with("rule:") {
            return Ok(0);
        }
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        // Every enabled rule in one read: whether it is a rule of the event
        // record's blueprint, and that record's blueprint code.
        let enabled = self.lock_enabled_rule_lifecycles(&mut tx).await?;
        let rows: Vec<EventRuleRow> = sqlx::query_as(AssertSqlSafe(format!("SELECT r.id, r.version, r.definition_hash, r.compiled_plan, r.blueprint_id, (e.id IS NOT NULL) AS direct, (SELECT b.code FROM records x JOIN blueprints b ON b.id=x.blueprint_id AND b.version=x.blueprint_version WHERE x.workspace_id=$1 AND x.id=$3) AS event_blueprint FROM {CURRENT_RULES} LEFT JOIN records e ON e.id=$3 AND e.workspace_id=l.workspace_id AND e.blueprint_id=r.blueprint_id AND e.deleted_at IS NULL WHERE l.workspace_id=$1 AND l.rule_id=ANY($4) AND $2 > COALESCE(l.activation_sequence,0)"))).bind(ws).bind(event.sequence).bind(event.aggregate_id).bind(&enabled).fetch_all(&mut *tx).await?;
        // A change to the record re-evaluates it for every enabled rule of its
        // blueprint; dependents re-run only for rules triggered by the event.
        let record_changed = attricat_rules::is_record_change_event(&event.event_type);
        let mut runs: Vec<NewRuleRun> = Vec::new();
        let mut rules = Vec::with_capacity(rows.len());
        for row in rows {
            let compiled = stored_rule(row.compiled_plan.clone())?;
            let triggered = compiled.triggers.iter().any(|trigger| matches!(trigger, attricat_rules::Trigger::Event { event_type } if event_type == &event.event_type));
            if row.direct && (triggered || record_changed) {
                runs.push((
                    row.id,
                    row.version,
                    row.definition_hash.clone(),
                    event.aggregate_id,
                    event.id.to_string(),
                ));
            }
            if triggered {
                rules.push((row, compiled));
            }
        }
        let mut inserted = self.insert_event_rule_runs(&mut tx, event, &runs).await?;
        runs.clear();
        for (row, compiled) in &rules {
            for dependent in self.rule_dependents(&mut tx, event, row, compiled).await? {
                runs.push((
                    row.id,
                    row.version,
                    row.definition_hash.clone(),
                    dependent,
                    format!("{}:{dependent}", event.id),
                ));
            }
        }
        inserted += self.insert_event_rule_runs(&mut tx, event, &runs).await?;
        tx.commit().await?;
        Ok(inserted)
    }

    /// Creates event-sourced runs and their task envelopes with one
    /// statement; existing runs are skipped.
    async fn insert_event_rule_runs(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        event: &DomainEvent,
        runs: &[NewRuleRun],
    ) -> Result<u64, RepositoryError> {
        if runs.is_empty() {
            return Ok(0);
        }
        let ids: Vec<Uuid> = runs.iter().map(|_| Uuid::new_v4()).collect();
        let task_ids: Vec<Uuid> = runs.iter().map(|_| Uuid::new_v4()).collect();
        let rule_ids: Vec<Uuid> = runs.iter().map(|run| run.0).collect();
        let versions: Vec<i64> = runs.iter().map(|run| run.1).collect();
        let hashes: Vec<&str> = runs.iter().map(|run| run.2.as_str()).collect();
        let scopes: Vec<Uuid> = runs.iter().map(|run| run.3).collect();
        let keys: Vec<&str> = runs.iter().map(|run| run.4.as_str()).collect();
        let kind = TaskKind::RuleRunV1;
        let created: i64 = sqlx::query_scalar("WITH candidates AS (SELECT * FROM UNNEST($2::uuid[], $3::uuid[], $4::uuid[], $5::bigint[], $6::text[], $7::uuid[], $8::text[]) AS c(id, task_id, rule_id, rule_version, definition_hash, scope_record_id, idempotency_key)), created AS (INSERT INTO rule_runs(id,workspace_id,rule_id,rule_version,definition_hash,source,scope_record_id,idempotency_key) SELECT id, $1, rule_id, rule_version, definition_hash, 'event', scope_record_id, idempotency_key FROM candidates ON CONFLICT(workspace_id,rule_id,rule_version,source,idempotency_key) DO NOTHING RETURNING id), service AS (INSERT INTO task_workspace_service (workspace_id) VALUES ($1) ON CONFLICT (workspace_id) DO NOTHING), queued AS (INSERT INTO tasks (id, workspace_id, kind, envelope_version, subject_id, generation, payload, max_failures, correlation_id, causation_id) SELECT c.task_id, $1, $9, 1, c.id, 0, '{}'::jsonb, $10, $11, $12 FROM created JOIN candidates c ON c.id = created.id RETURNING id) SELECT count(*) FROM queued")
            .bind(self.workspace_id.0)
            .bind(&ids)
            .bind(&task_ids)
            .bind(&rule_ids)
            .bind(&versions)
            .bind(&hashes)
            .bind(&scopes)
            .bind(&keys)
            .bind(kind.as_str())
            .bind(kind.policy().max_failures)
            .bind(event.correlation_id)
            .bind(event.id)
            .fetch_one(&mut **tx)
            .await?;
        Ok(created as u64)
    }

    /// A change to a linked or referencing record can invalidate another
    /// record's `linked` or `referenced_by` predicate. Event-triggered rules
    /// re-evaluate those dependents (at most 100 per rule and event), so the
    /// change is reported as a finding rather than rejected.
    async fn rule_dependents(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        event: &DomainEvent,
        rule: &EventRuleRow,
        compiled: &CompiledRule,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        const MAX_DEPENDENTS: i64 = 100;
        let ws = self.workspace_id.0;
        let requirements =
            attricat_validation::predicate::Requirements::for_predicates([&compiled.predicate]);
        let mut dependents: Vec<Uuid> = Vec::new();
        // The rule evaluates records of its blueprint; their relationship may
        // be a revision field or an additional attribute.
        for relationship in &requirements.linked {
            dependents.extend(
                super::super::references::referencing_record_ids(
                    tx,
                    ws,
                    super::super::references::ReferenceQuery {
                        target: event.aggregate_id,
                        attribute_code: relationship,
                        referrers: super::super::references::Referrers::Blueprint(
                            rule.blueprint_id,
                        ),
                        only: None,
                        exclude_target: true,
                        limit: MAX_DEPENDENTS,
                    },
                )
                .await?,
            );
        }
        for (blueprint_code, relationship) in &requirements.referenced_by {
            if rule.event_blueprint.as_deref() != Some(blueprint_code.as_str()) {
                continue;
            }
            dependents.extend(sqlx::query_scalar::<_, Uuid>("SELECT DISTINCT av.relationship_target_record_id FROM attribute_values av JOIN attributes a ON a.id=av.attribute_id AND a.code=$3 JOIN records t ON t.id=av.relationship_target_record_id AND t.workspace_id=$1 AND t.deleted_at IS NULL AND t.blueprint_id=$4 WHERE av.record_id=$2 AND av.active LIMIT $5")
                .bind(ws).bind(event.aggregate_id).bind(relationship).bind(rule.blueprint_id).bind(MAX_DEPENDENTS).fetch_all(&mut **tx).await?);
            // A record the write stopped referencing (a removed or re-pointed
            // relationship) no longer appears above, yet its count changed.
            let released = changed_relationship_targets(event, relationship);
            if !released.is_empty() {
                dependents.extend(sqlx::query_scalar::<_, Uuid>("SELECT id FROM records WHERE workspace_id=$1 AND id=ANY($2) AND deleted_at IS NULL AND blueprint_id=$3")
                    .bind(ws).bind(&released).bind(rule.blueprint_id).fetch_all(&mut **tx).await?);
            }
        }
        dependents.sort();
        dependents.dedup();
        dependents.retain(|dependent| *dependent != event.aggregate_id);
        dependents.truncate(MAX_DEPENDENTS as usize);
        Ok(dependents)
    }

    /// Materialize due cron occurrences as durable runs. The occurrence timestamp is the
    /// idempotency key, while schedule state is the only timer/cursor held by the system.
    pub async fn schedule_rule_runs(&self) -> Result<u64, RepositoryError> {
        let ws = self.workspace_id.0;
        let now = Utc::now();
        let mut tx = self.pool.begin().await?;
        let enabled = self.lock_enabled_rule_lifecycles(&mut tx).await?;
        let rows: Vec<(Uuid, i64, String, serde_json::Value)> = sqlx::query_as(AssertSqlSafe(format!("SELECT r.id,r.version,r.definition_hash,r.compiled_plan FROM {CURRENT_RULES} WHERE l.workspace_id=$1 AND l.rule_id=ANY($2)"))).bind(ws).bind(&enabled).fetch_all(&mut *tx).await?;
        let mut created = 0;
        for (rule_id, version, definition_hash, plan) in rows {
            let compiled = stored_rule(plan)?;
            // Whether the rule has an unfinished run; read on first need and
            // kept current as this pass creates runs.
            let mut active: Option<bool> = None;
            for (index, trigger) in compiled.triggers.iter().enumerate() {
                let attricat_rules::Trigger::Schedule { cron, .. } = trigger else {
                    continue;
                };
                let schedule = attricat_rules::parse_six_field_cron(cron).map_err(|_| {
                    RepositoryError::InvalidRuleDefinition("stored schedule cron is invalid".into())
                })?;
                let state: Option<(chrono::DateTime<Utc>,)> = sqlx::query_as("SELECT next_run_at FROM rule_schedule_states WHERE workspace_id=$1 AND rule_id=$2 AND rule_version=$3 AND trigger_index=$4 FOR UPDATE").bind(ws).bind(rule_id).bind(version).bind(index as i32).fetch_optional(&mut *tx).await?;
                let Some((due,)) = state else {
                    continue;
                };
                if due > now {
                    continue;
                }
                let next = schedule.after(&due).next().ok_or_else(|| {
                    RepositoryError::InvalidRuleDefinition(
                        "schedule has no future occurrence".into(),
                    )
                })?;
                let missed = due < now - super::super::workflow_runs::MISSED_SCHEDULE_GRACE;
                let is_active = match active {
                    Some(active) => active,
                    None => {
                        let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rule_runs WHERE workspace_id=$1 AND rule_id=$2 AND scope_record_id IS NULL AND status IN ('pending','leased'))").bind(ws).bind(rule_id).fetch_one(&mut *tx).await?;
                        *active.insert(current)
                    }
                };
                if !missed && !is_active {
                    let key = format!("{index}:{}", due.to_rfc3339());
                    let run_id: Option<Uuid> = sqlx::query_scalar("INSERT INTO rule_runs(id,workspace_id,rule_id,rule_version,definition_hash,source,idempotency_key) VALUES($1,$2,$3,$4,$5,'schedule',$6) ON CONFLICT(workspace_id,rule_id,rule_version,source,idempotency_key) DO NOTHING RETURNING id")
                        .bind(Uuid::new_v4()).bind(ws).bind(rule_id).bind(version).bind(&definition_hash).bind(key).fetch_optional(&mut *tx).await?;
                    if let Some(run_id) = run_id {
                        self.enqueue_rule_task(&mut tx, run_id).await?;
                        created += 1;
                        active = Some(true);
                    }
                }
                sqlx::query("UPDATE rule_schedule_states SET next_run_at=$5,misfires=misfires+$6,updated_at=clock_timestamp() WHERE workspace_id=$1 AND rule_id=$2 AND rule_version=$3 AND trigger_index=$4").bind(ws).bind(rule_id).bind(version).bind(index as i32).bind(next).bind(if missed || is_active { 1_i64 } else { 0 }).execute(&mut *tx).await?;
            }
        }
        tx.commit().await?;
        Ok(created)
    }

    /// Runs matching `filter`, newest first.
    pub async fn rule_runs_page(
        &self,
        filter: &RuleRunFilter,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<RuleRun>, bool), RepositoryError> {
        let ws = self.workspace_id.0;
        let mut rows = sqlx::query_as::<_, Db<RuleRun>>(AssertSqlSafe(format!("SELECT {RUN_FIELDS} FROM rule_runs WHERE workspace_id=$1 AND ($2::uuid IS NULL OR rule_id=$2) AND ($5::uuid IS NULL OR scope_record_id=$5) AND ($6::boolean IS NULL OR (scope_record_id IS NOT NULL)=$6) ORDER BY created_at DESC,id DESC LIMIT $3 OFFSET $4")))
            .bind(ws).bind(filter.rule_id).bind(limit + 1).bind(offset).bind(filter.record_id).bind(filter.record_scoped).fetch_all(&self.pool).await?;
        let has_more = rows.len() as i64 > limit;
        rows.truncate(limit as usize);
        Ok((rows.into_domain(), has_more))
    }

    /// Refuses a task that is not a rule run of this workspace.
    fn check_rule_task(&self, task: &super::super::ClaimedTask) -> Result<(), RepositoryError> {
        if task.kind != TaskKind::RuleRunV1 || task.workspace_id != self.workspace_id.0 {
            return Err(RepositoryError::InvalidRuleDefinition(
                "rule task workspace or kind mismatch".into(),
            ));
        }
        Ok(())
    }

    /// Claims the domain row only while the shared task token remains current.
    /// `rule_runs.lease_*` is retained for API compatibility; it is no longer a
    /// concurrency authority after the cutover.
    pub async fn begin_rule_run_task(
        &self,
        task: &super::super::ClaimedTask,
    ) -> Result<Option<ClaimedRuleRun>, RepositoryError> {
        let ws = self.workspace_id.0;
        self.check_rule_task(task)?;
        let mut tx = self.pool.begin().await?;
        let fenced = self.for_task(task);
        fenced.ensure_task_fence(&mut tx).await?;
        let row: Option<RuleRunTaskRow> = sqlx::query_as(
            "SELECT rr.status,rr.id,rr.rule_id,rr.rule_version,rr.dry_run,rr.scope_record_id,rr.candidate_cursor,rr.candidates_evaluated,r.blueprint_id,r.context_id,COALESCE(rr.compiled_plan,r.compiled_plan) FROM rule_runs rr JOIN rules r ON r.id=rr.rule_id AND r.version=rr.rule_version AND r.workspace_id=rr.workspace_id WHERE rr.id=$1 AND rr.workspace_id=$2 FOR UPDATE OF rr",
        ).bind(task.subject_id).bind(ws).fetch_optional(&mut *tx).await?;
        let Some((
            status,
            id,
            rule_id,
            rule_version,
            dry_run,
            scope_record_id,
            candidate_cursor,
            candidates_evaluated,
            blueprint_id,
            context_id,
            compiled_plan,
        )) = row
        else {
            return Err(RepositoryError::InvalidRuleDefinition(
                "rule task subject is missing".into(),
            ));
        };
        if stored_code::<RunStatus>(status)?.is_terminal() {
            tx.commit().await?;
            return Ok(None);
        }
        sqlx::query("UPDATE rule_runs SET status='leased',lease_owner=$3,lease_until=$4,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2")
            .bind(id).bind(ws).bind(&task.lease_owner).bind(task.lease_until).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some(ClaimedRuleRun {
            id,
            rule_id,
            rule_version,
            dry_run,
            scope_record_id,
            candidate_cursor,
            candidates_evaluated,
            blueprint_id,
            context_id,
            compiled_plan,
        }))
    }

    pub async fn rule_run_is_dead_letter_for_task(
        &self,
        task: &super::super::ClaimedTask,
    ) -> Result<bool, RepositoryError> {
        let ws = self.workspace_id.0;
        self.check_rule_task(task)?;
        Ok(sqlx::query_scalar(
            "SELECT status='dead_letter' FROM rule_runs WHERE id=$1 AND workspace_id=$2",
        )
        .bind(task.subject_id)
        .bind(ws)
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or(false))
    }

    /// Inserts or resolves the whole candidate page and advances its cursor in
    /// the same token-fenced transaction. A lost task lease therefore rolls
    /// back both findings and the page checkpoint.
    pub async fn checkpoint_rule_page_task(
        &self,
        task: &super::super::ClaimedTask,
        run: &ClaimedRuleRun,
        results: Vec<RuleCandidateResult>,
        next_cursor: Option<Uuid>,
        done: bool,
        truncated: bool,
    ) -> Result<bool, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        let fenced = self.for_task(task);
        fenced.ensure_task_fence(&mut tx).await?;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM rule_runs WHERE id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(run.id)
        .bind(ws)
        .fetch_optional(&mut *tx)
        .await?;
        match status.map(stored_code::<RunStatus>).transpose()? {
            Some(status) if status.is_terminal() => {
                tx.commit().await?;
                return Ok(true);
            }
            Some(RunStatus::Leased) => {}
            _ => {
                return Err(RepositoryError::InvalidRuleDefinition(
                    "rule run is not available for its task".into(),
                ));
            }
        }
        // A record deleted since it was evaluated gets no open finding. Sharing
        // the row keeps a delete from landing between this check and the write.
        let evaluated: Vec<Uuid> = results.iter().map(|result| result.record_id).collect();
        let live: std::collections::HashSet<Uuid> = sqlx::query_scalar(
            "SELECT id FROM records WHERE workspace_id=$1 AND id=ANY($2) AND deleted_at IS NULL FOR SHARE",
        )
        .bind(ws)
        .bind(&evaluated)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
        let results: Vec<_> = results
            .into_iter()
            .filter(|result| live.contains(&result.record_id))
            .collect();
        let mut created = 0_i64;
        let mut resolved = 0_i64;
        let distinct = results
            .iter()
            .map(|result| (result.record_id, result.evaluation_key.as_str()))
            .collect::<std::collections::HashSet<_>>()
            .len()
            == results.len();
        if run.dry_run {
            created = results.iter().map(|result| i64::from(result.failed)).sum();
            self.keep_dry_run_failures(&mut tx, run.id, &results)
                .await?;
        } else if distinct {
            // Each finding is written by one statement per outcome; one row
            // per finding key keeps them equivalent to writing in order.
            let (failed, passed): (Vec<_>, Vec<_>) =
                results.iter().partition(|result| result.failed);
            if !failed.is_empty() {
                created = sqlx::query_scalar("WITH upserted AS (INSERT INTO rule_findings(id,workspace_id,rule_id,rule_version,record_id,context_id,evaluation_key,severity,message,evidence) SELECT f.id,$1,$2,$3,f.record_id,$4,f.evaluation_key,f.severity,f.message,f.evidence FROM unnest($5::uuid[],$6::uuid[],$7::text[],$8::text[],$9::text[],$10::jsonb[]) AS f(id,record_id,evaluation_key,severity,message,evidence) ON CONFLICT(workspace_id,rule_id,record_id,context_id,evaluation_key) DO UPDATE SET rule_version=EXCLUDED.rule_version,severity=EXCLUDED.severity,message=EXCLUDED.message,evidence=EXCLUDED.evidence,state=CASE WHEN rule_findings.state='acknowledged' THEN 'acknowledged' ELSE 'open' END,resolved_at=NULL,resolved_by_run_id=NULL,updated_at=clock_timestamp() RETURNING (xmax=0) AS inserted) SELECT count(*) FILTER (WHERE inserted) FROM upserted")
                    .bind(ws)
                    .bind(run.rule_id)
                    .bind(run.rule_version)
                    .bind(run.context_id)
                    .bind(failed.iter().map(|_| Uuid::new_v4()).collect::<Vec<_>>())
                    .bind(failed.iter().map(|result| result.record_id).collect::<Vec<_>>())
                    .bind(failed.iter().map(|result| result.evaluation_key.as_str()).collect::<Vec<_>>())
                    .bind(failed.iter().map(|result| result.severity.as_str()).collect::<Vec<_>>())
                    .bind(failed.iter().map(|result| result.message.as_str()).collect::<Vec<_>>())
                    .bind(failed.iter().map(|result| &result.evidence).collect::<Vec<_>>())
                    .fetch_one(&mut *tx)
                    .await?;
            }
            if !passed.is_empty() {
                resolved = sqlx::query("UPDATE rule_findings f SET state='resolved',resolved_at=clock_timestamp(),resolved_by_run_id=$3,updated_at=clock_timestamp() FROM unnest($5::uuid[],$6::text[]) AS p(record_id,evaluation_key) WHERE f.workspace_id=$1 AND f.rule_id=$2 AND f.record_id=p.record_id AND f.context_id IS NOT DISTINCT FROM $4 AND f.evaluation_key=p.evaluation_key AND f.state <> 'resolved'")
                    .bind(ws)
                    .bind(run.rule_id)
                    .bind(run.id)
                    .bind(run.context_id)
                    .bind(passed.iter().map(|result| result.record_id).collect::<Vec<_>>())
                    .bind(passed.iter().map(|result| result.evaluation_key.as_str()).collect::<Vec<_>>())
                    .execute(&mut *tx)
                    .await?
                    .rows_affected() as i64;
            }
        } else {
            for result in &results {
                if result.failed {
                    let inserted: bool = sqlx::query_scalar("INSERT INTO rule_findings(id,workspace_id,rule_id,rule_version,record_id,context_id,evaluation_key,severity,message,evidence) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(workspace_id,rule_id,record_id,context_id,evaluation_key) DO UPDATE SET rule_version=EXCLUDED.rule_version,severity=EXCLUDED.severity,message=EXCLUDED.message,evidence=EXCLUDED.evidence,state=CASE WHEN rule_findings.state='acknowledged' THEN 'acknowledged' ELSE 'open' END,resolved_at=NULL,resolved_by_run_id=NULL,updated_at=clock_timestamp() RETURNING (xmax=0)")
                        .bind(Uuid::new_v4()).bind(ws).bind(run.rule_id).bind(run.rule_version).bind(result.record_id).bind(run.context_id).bind(&result.evaluation_key).bind(&result.severity).bind(&result.message).bind(&result.evidence).fetch_one(&mut *tx).await?;
                    created += i64::from(inserted);
                } else {
                    resolved += sqlx::query("UPDATE rule_findings SET state='resolved',resolved_at=clock_timestamp(),resolved_by_run_id=$4,updated_at=clock_timestamp() WHERE workspace_id=$1 AND rule_id=$2 AND record_id=$3 AND context_id IS NOT DISTINCT FROM $5 AND evaluation_key=$6 AND state <> 'resolved'")
                        .bind(ws).bind(run.rule_id).bind(result.record_id).bind(run.id).bind(run.context_id).bind(&result.evaluation_key).execute(&mut *tx).await?.rows_affected() as i64;
                }
            }
        }
        if !run.dry_run {
            let record_ids = results
                .iter()
                .map(|result| result.record_id)
                .collect::<Vec<_>>();
            sync_needs_attention_tags(&mut tx, ws, &record_ids).await?;
        }
        let skipped = results.iter().filter(|result| result.skipped).count() as i64;
        sqlx::query("UPDATE rule_runs SET candidate_cursor=$2,candidates_evaluated=candidates_evaluated+$3,candidates_skipped=candidates_skipped+$9,findings_created=findings_created+$4,findings_resolved=findings_resolved+$5,status=CASE WHEN $6 THEN 'completed' ELSE 'pending' END,completed_at=CASE WHEN $6 THEN clock_timestamp() ELSE completed_at END,truncated=$8,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$7")
            .bind(run.id).bind(next_cursor).bind(results.len() as i64).bind(created).bind(resolved).bind(done).bind(ws).bind(truncated).bind(skipped).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(done)
    }

    /// Keeps the first [`DRY_RUN_FAILURE_SAMPLE`] records a dry run flags, in
    /// the order it checks them, so its result can name them.
    async fn keep_dry_run_failures(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run_id: Uuid,
        results: &[RuleCandidateResult],
    ) -> Result<(), RepositoryError> {
        let failed: Vec<&RuleCandidateResult> =
            results.iter().filter(|result| result.failed).collect();
        if failed.is_empty() {
            return Ok(());
        }
        let kept: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM rule_dry_run_failures WHERE run_id=$1 AND workspace_id=$2",
        )
        .bind(run_id)
        .bind(self.workspace_id.0)
        .fetch_one(&mut **tx)
        .await?;
        let room = usize::try_from(DRY_RUN_FAILURE_SAMPLE - kept).unwrap_or(0);
        let sample: Vec<&RuleCandidateResult> = failed.into_iter().take(room).collect();
        if sample.is_empty() {
            return Ok(());
        }
        sqlx::query("INSERT INTO rule_dry_run_failures(run_id,workspace_id,record_id,evaluation_key,message,evidence,position) SELECT $1,$2,f.record_id,f.evaluation_key,f.message,f.evidence,$3+f.ordinality-1 FROM unnest($4::uuid[],$5::text[],$6::text[],$7::jsonb[]) WITH ORDINALITY AS f(record_id,evaluation_key,message,evidence,ordinality) ON CONFLICT DO NOTHING")
            .bind(run_id)
            .bind(self.workspace_id.0)
            .bind(kept)
            .bind(sample.iter().map(|result| result.record_id).collect::<Vec<_>>())
            .bind(sample.iter().map(|result| result.evaluation_key.as_str()).collect::<Vec<_>>())
            .bind(sample.iter().map(|result| result.message.as_str()).collect::<Vec<_>>())
            .bind(sample.iter().map(|result| &result.evidence).collect::<Vec<_>>())
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// One run with, for a dry run, the records it would flag.
    pub async fn get_rule_run_details(
        &self,
        id: Uuid,
    ) -> Result<Option<RuleRunDetails>, RepositoryError> {
        let ws = self.workspace_id.0;
        let Some(run) = sqlx::query_as::<_, Db<RuleRun>>(AssertSqlSafe(format!(
            "SELECT {RUN_FIELDS} FROM rule_runs WHERE workspace_id=$1 AND id=$2"
        )))
        .bind(ws)
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        else {
            return Ok(None);
        };
        let dry_run_failures = sqlx::query_as::<_, Db<RuleDryRunFailure>>("SELECT record_id,message,evidence FROM rule_dry_run_failures WHERE workspace_id=$1 AND run_id=$2 ORDER BY position")
            .bind(ws)
            .bind(id)
            .fetch_all(&self.pool)
            .await?
            .into_domain();
        Ok(Some(RuleRunDetails {
            run: run.into_domain(),
            dry_run_failures,
        }))
    }

    /// Records retry-visible domain state under the same token as the generic
    /// task retry. The generic task worker still owns the failure counter.
    pub async fn fail_rule_run_task(
        &self,
        task: &super::super::ClaimedTask,
        error: &str,
    ) -> Result<bool, RepositoryError> {
        let ws = self.workspace_id.0;
        let terminal = task.failures + 1 >= task.max_failures;
        let mut tx = self.pool.begin().await?;
        let fenced = self.for_task(task);
        fenced.ensure_task_fence(&mut tx).await?;
        let changed = sqlx::query("UPDATE rule_runs SET status=CASE WHEN $3 THEN 'dead_letter' ELSE 'pending' END,last_error=$4,lease_owner=NULL,lease_until=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status IN ('pending','leased')")
            .bind(task.subject_id).bind(ws).bind(terminal).bind(error).execute(&mut *tx).await?.rows_affected();
        if changed != 1 {
            return Err(RepositoryError::InvalidRuleDefinition(
                "rule run is not available for its task".into(),
            ));
        }
        if terminal {
            self.dead_letter_task_in_transaction(&mut tx, task, "rule_run", error)
                .await?;
        }
        tx.commit().await?;
        Ok(terminal)
    }

    /// Replays a dead-lettered rule run through a fresh task generation while
    /// keeping finding idempotency and the candidate cursor durable. A run of a
    /// disabled rule or an earlier revision stays dead: its findings would have
    /// nothing to resolve them.
    pub async fn replay_rule_run(&self, id: Uuid) -> Result<bool, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        if sqlx::query("UPDATE rule_runs SET status='pending',last_error=NULL,completed_at=NULL,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND status='dead_letter' AND (dry_run OR EXISTS (SELECT 1 FROM rule_lifecycles l WHERE l.workspace_id=rule_runs.workspace_id AND l.rule_id=rule_runs.rule_id AND l.enabled AND l.current_version=rule_runs.rule_version))")
            .bind(id).bind(ws).execute(&mut *tx).await?.rows_affected() == 0 {
            tx.commit().await?;
            return Ok(false);
        }
        let task_id: Uuid = sqlx::query_scalar("SELECT id FROM tasks WHERE workspace_id=$1 AND kind='rule_run.v1' AND subject_id=$2 AND status='dead_letter' ORDER BY generation DESC LIMIT 1 FOR UPDATE")
            .bind(ws).bind(id).fetch_one(&mut *tx).await?;
        self.replay_task(&mut tx, task_id).await?;
        tx.commit().await?;
        Ok(true)
    }
}

fn check_manual_idempotency_key(key: &str) -> Result<(), RepositoryError> {
    if super::super::workflow_runs::valid_manual_idempotency_key(key) {
        Ok(())
    } else {
        Err(RepositoryError::InvalidRuleDefinition(
            "manual idempotency_key must be 1-128 ASCII bytes".into(),
        ))
    }
}

/// An enabled rule as seen by event fan-out.
#[derive(sqlx::FromRow)]
struct EventRuleRow {
    id: Uuid,
    version: i64,
    definition_hash: String,
    compiled_plan: serde_json::Value,
    blueprint_id: Uuid,
    /// The rule is a rule of the event record's blueprint.
    direct: bool,
    /// The event record's blueprint code.
    event_blueprint: Option<String>,
}

impl AttricatRepository {
    /// Evaluates a rule for a candidate page of its blueprint's records with
    /// the shared predicate engine. A rule without a context checks every
    /// resolved context and fails when any of them fails. Records on a
    /// revision the rule does not fit are skipped.
    pub async fn evaluate_rule_candidates(
        &self,
        blueprint_id: Uuid,
        context_id: Option<Uuid>,
        rule: &CompiledRule,
        candidates: &[Uuid],
    ) -> Result<Vec<RuleCandidateResult>, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut conn = self.pool.acquire().await?;
        let revisions =
            super::super::checks::revision_attributes(&mut conn, ws, &[blueprint_id]).await?;
        let scope = super::super::checks::CheckScope::load(&mut conn, ws).await?;
        let contexts = context_id
            .map(|context| vec![context])
            .unwrap_or_else(|| scope.context_ids());
        let mut records =
            super::super::checks::load_current_records(&mut conn, ws, candidates).await?;
        let requirements =
            attricat_validation::predicate::Requirements::for_predicates([&rule.predicate]);
        let prefetch = super::super::checks::prefetch_related(
            &mut conn,
            &scope,
            &records,
            &contexts,
            &requirements,
        )
        .await?;
        let severity = rule.severity.as_str();
        let mut results = Vec::with_capacity(candidates.len());
        for record_id in candidates {
            let Some(subject) = records.remove(record_id) else {
                continue;
            };
            let fits = revisions
                .get(&(subject.blueprint_id, subject.blueprint_version))
                .is_some_and(|attributes| attricat_rules::applicability(rule, attributes).is_ok());
            if !fits {
                results.push(RuleCandidateResult {
                    record_id: *record_id,
                    failed: false,
                    skipped: true,
                    message: String::new(),
                    evidence: serde_json::json!({}),
                    evaluation_key: rule.raw_definition_hash.clone(),
                    severity: severity.to_owned(),
                });
                continue;
            }
            let mut failure: Option<attricat_validation::predicate::Failure> = None;
            let mut failing_contexts = Vec::new();
            for context in &contexts {
                let outcomes = super::super::checks::evaluate_in_context_with(
                    &mut conn,
                    &scope,
                    &subject,
                    *context,
                    &[],
                    &[&rule.predicate],
                    Some(&prefetch),
                )
                .await?;
                if let Some(Err(error)) = outcomes.into_iter().next() {
                    failing_contexts.push(scope.code(*context));
                    failure.get_or_insert(error);
                }
            }
            let (failed, message, mut evidence) = match failure {
                Some(failure) => (true, failure.message, failure.evidence),
                None => (
                    false,
                    attricat_validation::predicate::describe_predicate(&rule.predicate),
                    serde_json::json!({}),
                ),
            };
            if let Some(object) = evidence.as_object_mut() {
                object.insert("contexts".into(), serde_json::json!(failing_contexts));
            }
            results.push(RuleCandidateResult {
                record_id: *record_id,
                failed,
                skipped: false,
                message,
                evidence,
                evaluation_key: rule.raw_definition_hash.clone(),
                severity: severity.to_owned(),
            });
        }
        Ok(results)
    }
}

/// The relationship targets of `attribute_code` that the event's facts
/// record as added or removed.
fn changed_relationship_targets(event: &DomainEvent, attribute_code: &str) -> Vec<Uuid> {
    let has_code = |entry: &&Value| {
        entry.get("attribute_code").and_then(Value::as_str) == Some(attribute_code)
    };
    let as_uuid = |id: &Value| id.as_str().and_then(|id| id.parse().ok());
    let entries = |field: &str| {
        event
            .payload
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(has_code)
    };
    // Record writes list changed targets in their facts; a migration, which
    // carries no facts, lists the targets it released.
    let mut targets: Vec<Uuid> = entries("facts")
        .filter_map(|fact| fact.get("relationship_target_record_id").and_then(as_uuid))
        .chain(
            entries("released_relationships")
                .filter_map(|released| released.get("target_record_ids").and_then(Value::as_array))
                .flatten()
                .filter_map(as_uuid),
        )
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

impl<S: RepositoryScope> AttricatRepository<S> {
    /// Workspaces with a due schedule cursor of an enabled rule's current
    /// revision. The scheduler asks this once per tick instead of asking
    /// every workspace, so an idle tick costs one statement however many
    /// workspaces there are.
    pub async fn workspaces_with_due_rule_schedules(
        &self,
    ) -> Result<std::collections::HashSet<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: background scheduling returns only workspace ids; each is then visited through a workspace-scoped repository
            "SELECT DISTINCT s.workspace_id FROM rule_schedule_states s JOIN rule_lifecycles l ON l.rule_id = s.rule_id AND l.workspace_id = s.workspace_id AND l.current_version = s.rule_version AND l.enabled WHERE s.next_run_at <= $1",
        )
        .bind(Utc::now())
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect())
    }
}

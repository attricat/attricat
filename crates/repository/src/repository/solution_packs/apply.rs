//! Applying a plan step by step, and reading applications.

use super::*;

pub(super) async fn invalidate_solution_pack_application(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    application_id: Uuid,
    plan_id: Uuid,
    diagnostic_code: &str,
    diagnostic_message: &str,
) -> Result<(), RepositoryError> {
    sqlx::query(
        "DELETE FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .execute(&mut **tx)
    .await?;
    expire_sample_file_staging(tx, workspace_id, &[plan_id]).await?;
    sqlx::query("UPDATE solution_pack_applications SET state='invalid',diagnostic_code=$3,diagnostic_message=$4,updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state <> 'completed'")
        .bind(workspace_id)
        .bind(application_id)
        .bind(diagnostic_code)
        .bind(diagnostic_message)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn set_solution_pack_transaction_timeouts(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), RepositoryError> {
    sqlx::query("SET LOCAL lock_timeout = '5min'")
        .execute(&mut **tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '5min'")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) fn seed_payload<T: serde::de::DeserializeOwned>(
    payload: Option<&Value>,
    label: &str,
) -> Result<T, RepositoryError> {
    payload
        .cloned()
        .and_then(|payload| serde_json::from_value(payload).ok())
        .ok_or_else(|| {
            RepositoryError::InvalidSolutionPackPlan(format!("invalid persisted {label} payload"))
        })
}

pub(super) fn bounded_diagnostic(message: &str) -> String {
    message.chars().take(MAX_STEP_DIAGNOSTIC_CHARS).collect()
}

impl AttricatRepository {
    pub async fn abandon_solution_pack_application(
        &self,
        application_id: Uuid,
    ) -> Result<SolutionPackApplication, RepositoryError> {
        self.abandon_solution_pack_application_inner(application_id, false)
            .await?;
        self.get_solution_pack_application(application_id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack application"))
    }

    pub(super) async fn abandon_solution_pack_application_inner(
        &self,
        application_id: Uuid,
        require_expired: bool,
    ) -> Result<bool, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        set_solution_pack_transaction_timeouts(&mut tx).await?;
        let application = sqlx::query_as::<_, (String, Uuid, Option<DateTime<Utc>>)>(
            "SELECT state,plan_id,resumable_until FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("solution-pack application"))?;
        let state: SolutionPackApplicationState = stored_code(application.0.clone())?;
        if state == SolutionPackApplicationState::Abandoned {
            tx.commit().await?;
            return Ok(false);
        }
        if matches!(
            state,
            SolutionPackApplicationState::Completed | SolutionPackApplicationState::Invalid
        ) {
            return Err(RepositoryError::SolutionPackApplicationInvalid);
        }
        let resumable_until = application.2.ok_or_else(|| {
            RepositoryError::InvalidSolutionPackPlan(
                "only sample-selected applications can be abandoned".into(),
            )
        })?;
        if require_expired {
            let deadline_elapsed: bool = sqlx::query_scalar("SELECT $1 <= clock_timestamp()")
                .bind(resumable_until)
                .fetch_one(&mut *tx)
                .await?;
            if !deadline_elapsed {
                tx.commit().await?;
                return Ok(false);
            }
        }

        // Reset ordinary transient failures to an unexecuted state. A sample target
        // without its atomically committed step result is never adopted.
        sqlx::query("UPDATE solution_pack_application_steps SET state='pending',diagnostic_code=NULL,diagnostic_message=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND application_id=$2 AND state='failed'")
            .bind(workspace_id).bind(application_id).execute(&mut *tx).await?;
        let pending_samples = sqlx::query_as::<_, (i64, Uuid)>(
            "SELECT position,target_id FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 AND resource_kind='sample_record' AND state='pending' ORDER BY position FOR UPDATE",
        ).bind(workspace_id).bind(application_id).fetch_all(&mut *tx).await?;
        for (position, target_id) in pending_samples {
            let unexpected_target: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND id=$2)",
            )
            .bind(workspace_id)
            .bind(target_id)
            .fetch_one(&mut *tx)
            .await?;
            if unexpected_target {
                sqlx::query("UPDATE solution_pack_application_steps SET state='failed',diagnostic_code='permanent_conflict',diagnostic_message='preallocated sample record exists without a committed step result',updated_at=clock_timestamp() WHERE workspace_id=$1 AND application_id=$2 AND position=$3")
                    .bind(workspace_id).bind(application_id).bind(position).execute(&mut *tx).await?;
            }
        }
        sqlx::query(
            "DELETE FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2",
        )
        .bind(workspace_id)
        .bind(application.1)
        .execute(&mut *tx)
        .await?;
        expire_sample_file_staging(&mut tx, workspace_id, &[application.1]).await?;
        let (diagnostic_code, diagnostic_message) = if require_expired {
            (
                "resumability_expired",
                "sample application resumability deadline elapsed",
            )
        } else {
            (
                "abandoned_by_administrator",
                "sample application was abandoned by an administrator",
            )
        };
        sqlx::query("UPDATE solution_pack_applications SET state='abandoned',abandoned_at=clock_timestamp(),updated_at=clock_timestamp(),diagnostic_code=$3,diagnostic_message=$4 WHERE workspace_id=$1 AND id=$2")
            .bind(workspace_id).bind(application_id).bind(diagnostic_code).bind(diagnostic_message).execute(&mut *tx).await?;
        let mut audit_repository = self.clone();
        if let Some(audit) = audit_repository.audit_context.as_mut() {
            audit.target = serde_json::json!({"type":"solution_pack_application","id":application_id,"plan_id":application.1});
        }
        audit_repository.write_audit_event(&mut tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Official releases a plan installs, in installation order. Returns none
    /// once the plan's application has finished, so re-applying a completed
    /// plan never re-enables an extension an operator disabled since.
    pub async fn solution_pack_extension_installs(
        &self,
        plan_id: Uuid,
    ) -> Result<Vec<PlannedExtensionInstall>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let (ready, expires_at) = sqlx::query_as::<_, (bool, DateTime<Utc>)>(
            "SELECT ready, expires_at FROM solution_pack_plans WHERE workspace_id=$1 AND id=$2",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("solution-pack plan"))?;
        let application_state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM solution_pack_applications WHERE workspace_id=$1 AND plan_id=$2",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_optional(&self.pool)
        .await?;
        match application_state
            .map(stored_code::<SolutionPackApplicationState>)
            .transpose()?
        {
            // Apply reports these states itself.
            Some(
                SolutionPackApplicationState::Completed
                | SolutionPackApplicationState::Invalid
                | SolutionPackApplicationState::Abandoned,
            ) => return Ok(Vec::new()),
            Some(_) => {}
            None if !ready => return Err(RepositoryError::SolutionPackPlanNotReady),
            None if expires_at <= Utc::now() => {
                return Err(RepositoryError::SolutionPackPlanExpired);
            }
            None => {}
        }
        Ok(sqlx::query_as::<_, PlannedExtensionInstall>(
            "SELECT logical_key,extension_id,version,installed_release_id,repository,release_id,tag_name,asset_id,asset_name,download_url,archive_sha256,manifest_sha256,configuration FROM solution_pack_plan_extension_releases WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn apply_solution_pack_plan(
        &self,
        plan_id: Uuid,
        object_store: &dyn ObjectStore,
    ) -> Result<SolutionPackApplication, RepositoryError> {
        let application_id = self.prepare_solution_pack_application(plan_id).await?;
        loop {
            match self
                .apply_next_solution_pack_step(application_id, object_store)
                .await
            {
                Ok(true) => continue,
                Ok(false) => break,
                Err(failure) => {
                    if matches!(
                        failure.error,
                        RepositoryError::SolutionPackAssetStorageUnavailable
                    ) {
                        return Err(failure.error);
                    }
                    if !matches!(
                        failure.error,
                        RepositoryError::SolutionPackApplicationFailed(_)
                            | RepositoryError::SolutionPackApplicationInvalid
                    ) && self
                        .record_solution_pack_failure(
                            application_id,
                            failure.position,
                            &failure.error,
                        )
                        .await?
                    {
                        // The commit may have succeeded even though the client observed an
                        // error. Reconcile the exact attempted step and keep applying when its
                        // durable evidence is already complete.
                        continue;
                    }
                    return Err(failure.error);
                }
            }
        }
        self.ensure_initial_solution_pack_check_run(application_id)
            .await?;
        self.get_solution_pack_application(application_id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack application"))
    }

    pub(super) async fn prepare_solution_pack_application(
        &self,
        plan_id: Uuid,
    ) -> Result<Uuid, RepositoryError> {
        self.cleanup_solution_pack_sample_staging().await?;
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        let plan = sqlx::query_as::<_, SolutionPackPlan>(
            AssertSqlSafe(format!("SELECT {PLAN_COLUMNS} FROM solution_pack_plans WHERE workspace_id = $1 AND id = $2 FOR UPDATE")),
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("solution-pack plan"))?;
        let existing_application = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id,state FROM solution_pack_applications WHERE workspace_id=$1 AND plan_id=$2 FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((application_id, state)) = &existing_application {
            let state: SolutionPackApplicationState = stored_code(state.clone())?;
            if state == SolutionPackApplicationState::Completed {
                tx.commit().await?;
                return Ok(*application_id);
            }
            if matches!(
                state,
                SolutionPackApplicationState::Invalid | SolutionPackApplicationState::Abandoned
            ) {
                return Err(RepositoryError::SolutionPackApplicationInvalid);
            }
        } else {
            if !plan.ready {
                return Err(RepositoryError::SolutionPackPlanNotReady);
            }
            // Expiry prevents starting new work, but cannot strand durable work that
            // already began while the immutable plan was valid.
            if plan.expires_at <= Utc::now() {
                return Err(RepositoryError::SolutionPackPlanExpired);
            }
        }
        self.validate_persisted_solution_pack_resources(&mut tx, plan_id)
            .await?;
        if let Err(error) = self
            .revalidate_required_extension_requirements(&mut tx, plan_id)
            .await
        {
            if matches!(error, RepositoryError::SolutionPackPlanStale)
                && let Some((application_id, _)) = existing_application
            {
                invalidate_solution_pack_application(
                    &mut tx,
                    workspace_id,
                    application_id,
                    plan_id,
                    "plan_stale",
                    "persisted extension requirements no longer match the workspace",
                )
                .await?;
                tx.commit().await?;
            }
            return Err(error);
        }
        let mappings = sqlx::query_as::<_, SolutionPackPlanMapping>(
            "SELECT m.position, m.resource_kind, m.logical_key, m.target_id, m.target_code, m.target_version, m.mapping_kind, CASE WHEN m.mapping_kind='existing' THEN m.snapshot END AS snapshot FROM solution_pack_plan_mappings m JOIN solution_pack_plan_actions a ON a.plan_id=m.plan_id AND a.logical_key=m.logical_key WHERE m.workspace_id = $1 AND m.plan_id = $2 AND a.action IN ('create','map','append','satisfied') ORDER BY m.position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&mut *tx)
        .await?;
        let mapping_snapshot = serde_json::to_value(&mappings)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        let application_id = Uuid::new_v4();
        let actor_user_id = self
            .audit_context
            .as_ref()
            .and_then(|value| value.actor_user_id);
        let actor_token_id = self
            .audit_context
            .as_ref()
            .and_then(|value| value.actor_token_id);
        let request_id = self
            .audit_context
            .as_ref()
            .map_or_else(Uuid::new_v4, |value| value.request_id);
        let correlation_id = self
            .audit_context
            .as_ref()
            .map_or(request_id, |value| value.correlation_id);
        let inserted = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO solution_pack_applications (id, workspace_id, plan_id, actor_user_id, actor_token_id, request_id, correlation_id, source_kind, source_metadata, archive_sha256, pack_id, pack_version, blueprint_publication, state, mapping_snapshot, readme_markdown, release_notes_markdown, setup_checklist, resumable_until) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,'running',$14,$15,$16,$17,$18) ON CONFLICT (plan_id) DO NOTHING RETURNING id",
        )
        .bind(application_id)
        .bind(workspace_id)
        .bind(plan_id)
        .bind(actor_user_id)
        .bind(actor_token_id)
        .bind(request_id)
        .bind(correlation_id)
        .bind(&plan.source_kind)
        .bind(&plan.source_metadata)
        .bind(&plan.archive_sha256)
        .bind(&plan.pack_id)
        .bind(&plan.pack_version)
        .bind(plan.blueprint_publication.as_str())
        .bind(mapping_snapshot)
        .bind(&plan.readme_markdown)
        .bind(&plan.release_notes_markdown)
        .bind(&plan.setup_checklist)
        .bind(
            plan.sample_data_selected
                .then(|| Utc::now() + Duration::days(SAMPLE_APPLICATION_RESUMABLE_DAYS)),
        )
        .fetch_optional(&mut *tx)
        .await?;
        let application_id = match inserted {
            Some(id) => {
                if plan.sample_data_selected {
                    sqlx::query(AssertSqlSafe(format!("UPDATE solution_pack_applications SET resumable_until=started_at + interval '{SAMPLE_APPLICATION_RESUMABLE_DAYS} days' WHERE workspace_id=$1 AND id=$2")))
                        .bind(workspace_id).bind(id).execute(&mut *tx).await?;
                }
                sqlx::query(
                    "INSERT INTO solution_pack_application_steps (application_id, workspace_id, position, plan_id, resource_kind, logical_key, target_id, target_code, target_version, state) SELECT $1, a.workspace_id, a.position, a.plan_id, a.resource_kind, a.logical_key, m.target_id, m.target_code, m.target_version, 'pending' FROM solution_pack_plan_actions a JOIN solution_pack_plan_mappings m ON m.plan_id = a.plan_id AND m.logical_key = a.logical_key WHERE a.workspace_id = $2 AND a.plan_id = $3 AND a.action IN ('create','map','append','satisfied') ORDER BY a.position",
                )
                .bind(id)
                .bind(workspace_id)
                .bind(plan_id)
                .execute(&mut *tx)
                .await?;
                sqlx::query("INSERT INTO solution_pack_application_check_definitions (application_id,workspace_id,position,check_key,title,predicate) SELECT $1,workspace_id,position,check_key,title,predicate FROM solution_pack_plan_check_definitions WHERE workspace_id=$2 AND plan_id=$3 ORDER BY position")
                    .bind(id)
                    .bind(workspace_id)
                    .bind(plan_id)
                    .execute(&mut *tx)
                    .await?;
                let mut audit_repository = self.clone();
                if let Some(audit) = audit_repository.audit_context.as_mut() {
                    audit.target = serde_json::json!({"type":"solution_pack_application","id":id,"plan_id":plan_id});
                }
                audit_repository.write_audit_event(&mut tx).await?;
                id
            }
            None => sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM solution_pack_applications WHERE workspace_id = $1 AND plan_id = $2 FOR UPDATE",
            )
            .bind(workspace_id)
            .bind(plan_id)
            .fetch_one(&mut *tx)
            .await?,
        };
        let state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM solution_pack_applications WHERE workspace_id = $1 AND id = $2",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(RepositoryError::from)
        .and_then(stored_code::<SolutionPackApplicationState>)?;
        if state == SolutionPackApplicationState::Invalid {
            return Err(RepositoryError::SolutionPackApplicationInvalid);
        }
        if state != SolutionPackApplicationState::Completed {
            if let Err(error) = self
                .revalidate_application_steps(&mut tx, application_id)
                .await
            {
                if matches!(error, RepositoryError::SolutionPackPlanStale) {
                    invalidate_solution_pack_application(
                        &mut tx,
                        workspace_id,
                        application_id,
                        plan_id,
                        "plan_stale",
                        "persisted target preconditions no longer match the workspace",
                    )
                    .await?;
                    tx.commit().await?;
                }
                return Err(error);
            }
            sqlx::query("UPDATE solution_pack_application_steps SET state='pending', diagnostic_code=NULL, diagnostic_message=NULL, updated_at=clock_timestamp() WHERE workspace_id=$1 AND application_id=$2 AND state='failed'")
                .bind(workspace_id)
                .bind(application_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE solution_pack_applications SET state='running', diagnostic_code=NULL, diagnostic_message=NULL, updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2")
                .bind(workspace_id)
                .bind(application_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(application_id)
    }

    pub(super) async fn apply_next_solution_pack_step(
        &self,
        application_id: Uuid,
        object_store: &dyn ObjectStore,
    ) -> Result<bool, StepApplicationError> {
        let mut attempted_position = None;
        self.apply_next_solution_pack_step_inner(
            application_id,
            &mut attempted_position,
            object_store,
        )
        .await
        .map_err(|error| StepApplicationError {
            position: attempted_position,
            error,
        })
    }

    /// Creates a staged sample record from its canonical plan evidence.
    pub(super) async fn apply_sample_record_step(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        step: &PendingApplicationStep,
        object_store: &dyn ObjectStore,
    ) -> Result<(Value, Vec<crate::domain_events::NewDomainEvent>), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok({
            let (blueprint_id, blueprint_version, canonical_digest, canonical_input) = sqlx::query_as::<_, (Uuid, i64, String, Value)>(
            "SELECT blueprint_id,blueprint_version,canonical_declaration_sha256,canonical_input FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND target_id=$4 FOR UPDATE",
        )
        .bind(workspace_id).bind(plan_id).bind(&step.logical_key).bind(step.target_id)
        .fetch_optional(&mut **tx).await?
        .ok_or_else(|| RepositoryError::InvalidSolutionPackPlan("sample staging evidence is missing".into()))?;
            let sample: SampleRecord = serde_json::from_value(
                canonical_input
                    .get("record")
                    .cloned()
                    .unwrap_or(Value::Null),
            )
            .map_err(|_| {
                RepositoryError::InvalidSolutionPackPlan("sample staging input is invalid".into())
            })?;
            let contexts = self
                .sample_context_ids(tx, plan_id, sample_record_contexts(&sample))
                .await?;
            let file_values = sample.files.clone();
            let mut values = sample
                .facts
                .into_iter()
                .map(|fact| NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: fact.attribute.rsplit('/').next().map(str::to_owned),
                    context_id: fact.context.as_ref().map(|context| contexts[context]),
                    value: fact.value,
                })
                .collect::<Vec<_>>();
            for relationship in sample.relationships {
                let target_ids = sqlx::query_as::<_, (String, Uuid)>(
                "SELECT logical_key,target_id FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=ANY($3)",
            )
            .bind(workspace_id).bind(plan_id).bind(&relationship.targets)
            .fetch_all(&mut **tx).await?
            .into_iter().collect::<std::collections::BTreeMap<_, _>>();
                if target_ids.len() != relationship.targets.len() {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "sample relationship target evidence is missing".into(),
                    ));
                }
                for target in relationship.targets {
                    values.push(NewAttributeValue::Relationship {
                        attribute_id: None,
                        attribute_code: relationship
                            .attribute
                            .rsplit('/')
                            .next()
                            .map(str::to_owned),
                        context_id: relationship
                            .context
                            .as_ref()
                            .map(|context| contexts[context]),
                        target_record_id: target_ids[&target],
                    });
                }
            }
            let (record, changes, event) = self
                .create_record_in_transaction(
                    tx,
                    ChosenIdRecordCreate {
                        record_id: step.target_id,
                        blueprint_id,
                        blueprint_version,
                        values,
                        files: super::super::record_commands::CreateFileValues::None,
                        system_tags: vec![SAMPLE_SYSTEM_TAG.to_owned()],
                        system_metadata: serde_json::json!({}),
                        host_sample_marker: true,
                    },
                )
                .await
                .map_err(solution_pack_mutation_error)?;
            // Bundled files are attached in the same transaction before
            // the write is staged, and the record is validated again
            // and its preview refreshed with them, like an ordinary
            // file write.
            let file_count = self
                .attach_sample_files(
                    tx,
                    plan_id,
                    record.id,
                    &file_values,
                    &contexts,
                    object_store,
                )
                .await?;
            if file_count > 0 {
                self.revalidate_record(tx, &record)
                    .await
                    .map_err(solution_pack_mutation_error)?;
            }
            let mut record_repository = self.clone();
            if let Some(audit) = record_repository.audit_context.as_mut() {
                audit.target = serde_json::json!({"type":"record","id":record.id});
            }
            record_repository
                .stage_record_mutation(tx, changes, event)
                .await?;
            (
                {
                    let mut result = serde_json::json!({"id":record.id,"blueprint_id":record.blueprint_id,"blueprint_version":record.blueprint_version,"is_sample":true,"canonical_declaration_sha256":canonical_digest});
                    if file_count > 0 {
                        result["file_count"] = file_count.into();
                    }
                    result
                },
                Vec::new(),
            )
        })
    }

    /// Appends the pack's Explore navigation or extension layout entries to
    /// the workspace settings, or records that they are already satisfied.
    pub(super) async fn apply_workspace_setting_step(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
        step: &PendingApplicationStep,
    ) -> Result<(Value, Vec<crate::domain_events::NewDomainEvent>), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok({
            if step.target_id != workspace_id
                || !matches!(
                    step.action,
                    PlanActionKind::Append | PlanActionKind::Satisfied
                )
            {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "persisted workspace setting step is invalid".into(),
                ));
            }
            if step.target_code == "explore_navigation" {
                let desired = parse_explore_navigation_payload(
                    step.normalized_payload.clone().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "missing workspace setting payload".into(),
                        )
                    })?,
                )?;
                let current = self
                    .lock_explore_navigation_in_transaction(tx, workspace_id)
                    .await?;
                self.validate_explore_navigation_entries_in_transaction(
                    tx,
                    workspace_id,
                    &desired.entries,
                )
                .await
                .map_err(solution_pack_navigation_error)?;
                let all_exact =
                    placements_all_exact(navigation_placements(&current, &desired.entries));
                let outcome = if step.action == PlanActionKind::Satisfied {
                    if !all_exact {
                        return Err(RepositoryError::SolutionPackPlanStale);
                    }
                    "satisfied"
                } else if !placements_appendable(navigation_placements(&current, &desired.entries))
                {
                    return Err(RepositoryError::SolutionPackPlanStale);
                } else if all_exact {
                    "satisfied"
                } else {
                    self.declare_explore_navigation_sections_in_transaction(
                        tx,
                        workspace_id,
                        &current,
                        &desired.sections,
                    )
                    .await?;
                    let mut merged = current;
                    for entry in &desired.entries {
                        if !merged
                            .iter()
                            .any(|current| current.blueprint_code == entry.blueprint_code)
                        {
                            merged.push(entry.clone());
                        }
                    }
                    self.write_explore_navigation_in_transaction(tx, workspace_id, &merged)
                        .await?;
                    "appended"
                };
                (
                    serde_json::json!({
                        "setting": "explore_navigation",
                        "entry_count": desired.entries.len(),
                        "outcome": outcome,
                    }),
                    Vec::new(),
                )
            } else if step.target_code == "lexicon" {
                let entries =
                    parse_lexicon_payload(step.normalized_payload.clone().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "missing workspace setting payload".into(),
                        )
                    })?)?;
                let pack_id: String = sqlx::query_scalar(
                "SELECT pack_id FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2",
            )
            .bind(workspace_id)
            .bind(application_id)
            .fetch_one(&mut **tx)
            .await?;
                let written = Self::apply_solution_pack_lexicon_in_transaction(
                    tx,
                    workspace_id,
                    &pack_id,
                    &entries,
                )
                .await?;
                (
                    serde_json::json!({
                        "setting": "lexicon",
                        "entry_count": entries.len(),
                        "written_count": written,
                        "outcome": if written == 0 { "satisfied" } else { "appended" },
                    }),
                    Vec::new(),
                )
            } else if step.target_code == "extension_layout" {
                let desired = parse_extension_layout_payload(
                    step.normalized_payload.clone().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "missing workspace setting payload".into(),
                        )
                    })?,
                )?;
                self.revalidate_extension_contributions(tx, &extension_layout_snapshots(&desired))
                    .await?;
                let current = self
                    .lock_workspace_extension_layout_in_transaction(tx, workspace_id)
                    .await
                    .map_err(solution_pack_layout_error)?;
                let before_sha256 = json_sha256(&current)?;
                let all_exact =
                    placements_all_exact(extension_layout_placements(&current, &desired));
                let (outcome, merged) = if step.action == PlanActionKind::Satisfied {
                    if !all_exact {
                        return Err(RepositoryError::SolutionPackPlanStale);
                    }
                    ("satisfied", current)
                } else if !placements_appendable(extension_layout_placements(&current, &desired)) {
                    return Err(RepositoryError::SolutionPackPlanStale);
                } else if all_exact {
                    ("satisfied", current)
                } else {
                    let merged = merge_extension_layout(current, &desired)?;
                    self.write_workspace_extension_layout_in_transaction(tx, workspace_id, &merged)
                        .await?;
                    ("appended", merged)
                };
                let after_sha256 = json_sha256(&merged)?;
                (
                    serde_json::json!({
                        "setting": "extension_layout",
                        "entry_count": desired.len(),
                        "outcome": outcome,
                        "before_sha256": before_sha256,
                        "after_sha256": after_sha256,
                    }),
                    Vec::new(),
                )
            } else {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "persisted workspace setting step is invalid".into(),
                ));
            }
        })
    }

    pub(super) async fn apply_next_solution_pack_step_inner(
        &self,
        application_id: Uuid,
        attempted_position: &mut Option<i64>,
        object_store: &dyn ObjectStore,
    ) -> Result<bool, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        // Counts the sample record a step creates, once the step commits.
        let sample_records = self.tracking_record_mutations();
        let mut tx = self.pool.begin().await?;
        set_solution_pack_transaction_timeouts(&mut tx).await?;
        let (state, plan_id, resumable_until) = sqlx::query_as::<_, (String, Uuid, Option<DateTime<Utc>>)>(
            "SELECT state,plan_id,resumable_until FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(RepositoryError::NotFound("solution-pack application"))?;
        let state: SolutionPackApplicationState = stored_code(state)?;
        if state == SolutionPackApplicationState::Completed {
            tx.commit().await?;
            return Ok(false);
        }
        if matches!(
            state,
            SolutionPackApplicationState::Invalid | SolutionPackApplicationState::Abandoned
        ) {
            return Err(RepositoryError::SolutionPackApplicationInvalid);
        }
        if state == SolutionPackApplicationState::Failed {
            return Err(RepositoryError::SolutionPackApplicationFailed(
                "retry must revalidate the application before continuing".to_owned(),
            ));
        }
        if resumable_until.is_some_and(|deadline| deadline <= Utc::now()) {
            return Err(RepositoryError::SolutionPackApplicationFailed(
                "sample application resumability deadline has elapsed".to_owned(),
            ));
        }
        let step = sqlx::query_as::<_, PendingApplicationStep>(
            "SELECT s.position,s.resource_kind,s.logical_key,s.target_id,s.target_code,s.target_version,a.action,a.normalized_payload,a.preconditions FROM solution_pack_application_steps s JOIN solution_pack_plan_actions a ON a.plan_id=s.plan_id AND a.position=s.position WHERE s.workspace_id=$1 AND s.application_id=$2 AND s.state='pending' ORDER BY s.position LIMIT 1",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(step) = step else {
            sqlx::query("DELETE FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2")
                .bind(workspace_id).bind(plan_id).execute(&mut *tx).await?;
            expire_sample_file_staging(&mut tx, workspace_id, &[plan_id]).await?;
            sqlx::query("UPDATE solution_pack_applications SET state='completed', completed_at=clock_timestamp(), updated_at=clock_timestamp(), diagnostic_code=NULL, diagnostic_message=NULL WHERE workspace_id=$1 AND id=$2")
                    .bind(workspace_id).bind(application_id).execute(&mut *tx).await?;
            tx.commit().await?;
            return Ok(false);
        };
        // Requirements are evidence, never mutation steps. Recheck them in the
        // same transaction as every resource mutation and hold a shared lock on
        // the installation rows so extension lifecycle changes cannot race the
        // check for that step.
        self.revalidate_required_extension_requirements(&mut tx, plan_id)
            .await?;
        self.revalidate_all_existing_blueprints(&mut tx, application_id)
            .await?;
        *attempted_position = Some(step.position);
        if step.resource_kind != PlanResourceKind::WorkspaceSetting
            && !matches!(step.action, PlanActionKind::Map | PlanActionKind::Satisfied)
        {
            self.ensure_target_absent(&mut tx, &step).await?;
        }
        let (result_snapshot, events) = if step.action == PlanActionKind::Map {
            if step.resource_kind == PlanResourceKind::PresentationAsset {
                let expected: Vec<ExistingAssetEvidence> =
                    serde::Deserialize::deserialize(&step.preconditions).map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "invalid existing-asset preconditions".into(),
                        )
                    })?;
                let actual = sqlx::query_as::<_, (String, String, i64, String, String)>(
                    "SELECT purpose,media_type,byte_size,sha256,object_key FROM presentation_assets WHERE workspace_id=$1 AND id=$2 FOR SHARE",
                )
                .bind(workspace_id)
                .bind(step.target_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(RepositoryError::SolutionPackPlanStale)?;
                if expected.len() != 1
                    || expected[0].purpose != actual.0
                    || expected[0].media_type != actual.1
                    || expected[0].byte_size != actual.2
                    || expected[0].sha256 != actual.3
                {
                    return Err(RepositoryError::SolutionPackPlanStale);
                }
                verify_stored_object(object_store, &actual.4, actual.2, &actual.3).await?;
                (
                    serde_json::json!({"outcome":"reused","id":step.target_id,"purpose":actual.0,"media_type":actual.1,"byte_size":actual.2,"sha256":actual.3,"source_sha256":expected[0].source_sha256}),
                    Vec::new(),
                )
            } else if step.resource_kind == PlanResourceKind::Prerequisite {
                (
                    self.revalidate_prerequisite(&mut tx, step.target_id, &step.preconditions)
                        .await?,
                    Vec::new(),
                )
            } else if step.resource_kind == PlanResourceKind::Context {
                (
                    self.revalidate_existing_context(&mut tx, step.target_id, &step.target_code)
                        .await?,
                    Vec::new(),
                )
            } else {
                (
                    self.revalidate_existing_blueprint(
                        &mut tx,
                        step.target_id,
                        &step.target_code,
                        step.target_version,
                        step.preconditions.clone(),
                    )
                    .await?,
                    Vec::new(),
                )
            }
        } else {
            match step.resource_kind {
                PlanResourceKind::Blueprint => {
                    let payload: BlueprintPayload = serde_json::from_value(
                        step.normalized_payload.clone().ok_or_else(|| {
                            RepositoryError::InvalidSolutionPackPlan(
                                "missing blueprint payload".into(),
                            )
                        })?,
                    )
                    .map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "invalid persisted blueprint payload".into(),
                        )
                    })?;
                    if payload.version != 1 || step.target_version != Some(1) {
                        return Err(RepositoryError::InvalidSolutionPackPlan(
                            "persisted blueprint version is invalid".into(),
                        ));
                    }
                    let created = self
                        .create_blueprint_in_transaction(
                            &mut tx,
                            step.target_id,
                            CreateBlueprint {
                                definition: payload.definition,
                            },
                        )
                        .await
                        .map_err(solution_pack_mutation_error)?;
                    if created.blueprint.code != step.target_code {
                        return Err(RepositoryError::InvalidSolutionPackPlan(
                            "persisted blueprint mapping does not match its payload".into(),
                        ));
                    }
                    let mut events = vec![blueprint_event(
                        self,
                        BLUEPRINT_CREATED_V1,
                        &created.blueprint,
                    )];
                    let blueprint = match payload.publication {
                        BlueprintPublication::Draft => created.blueprint,
                        BlueprintPublication::Publish => {
                            let published = self
                                .publish_blueprint_in_transaction(&mut tx, step.target_id, 1)
                                .await?;
                            events.push(blueprint_event(self, BLUEPRINT_PUBLISHED_V1, &published));
                            published
                        }
                    };
                    (
                        serde_json::json!({"id":blueprint.id,"code":blueprint.code,"version":blueprint.version,"status":blueprint.status}),
                        events,
                    )
                }
                PlanResourceKind::Context
                | PlanResourceKind::PublicationChannel
                | PlanResourceKind::Rule
                | PlanResourceKind::Workflow
                | PlanResourceKind::SavedSearch => self.apply_seed_step(&mut tx, &step).await?,
                PlanResourceKind::SampleRecord => {
                    sample_records
                        .apply_sample_record_step(&mut tx, plan_id, &step, object_store)
                        .await?
                }
                PlanResourceKind::PresentationAsset => {
                    let payload: PresentationAssetPayload = serde_json::from_value(
                        step.normalized_payload.clone().ok_or_else(|| {
                            RepositoryError::InvalidSolutionPackPlan(
                                "missing presentation asset payload".into(),
                            )
                        })?,
                    )
                    .map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "invalid presentation asset payload".into(),
                        )
                    })?;
                    if payload.source_sha256.len() != SHA256_HEX_LEN
                        || payload.stored_sha256.len() != SHA256_HEX_LEN
                        || payload.byte_size <= 0
                        || payload.byte_size > MAX_PRESENTATION_ASSET_BYTES
                        || payload.source_byte_size <= 0
                        || payload.source_byte_size > MAX_PRESENTATION_ASSET_BYTES
                    {
                        return Err(RepositoryError::InvalidSolutionPackPlan(
                            "invalid presentation asset payload evidence".into(),
                        ));
                    }
                    let staged = sqlx::query_as::<_, (String, String, i64, String, String)>(
                        "SELECT object_key,media_type,byte_size,sha256,state FROM solution_pack_plan_asset_objects WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND target_id=$4 FOR UPDATE",
                    )
                    .bind(workspace_id)
                    .bind(plan_id)
                    .bind(&step.logical_key)
                    .bind(step.target_id)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or_else(|| RepositoryError::InvalidSolutionPackPlan(
                        "presentation asset staging evidence is missing".into(),
                    ))?;
                    if !matches!(staged.4.as_str(), "staged" | "claimed")
                        || staged.1 != payload.media_type
                        || staged.2 != payload.byte_size
                        || staged.3 != payload.stored_sha256
                    {
                        return Err(RepositoryError::InvalidSolutionPackPlan(
                            "presentation asset staging evidence is inconsistent".into(),
                        ));
                    }
                    verify_stored_object(
                        object_store,
                        &staged.0,
                        payload.byte_size,
                        &payload.stored_sha256,
                    )
                    .await?;
                    sqlx::query("INSERT INTO presentation_assets (id,workspace_id,purpose,media_type,byte_size,sha256,width,height,object_key) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
                        .bind(step.target_id)
                        .bind(workspace_id)
                        .bind(&payload.purpose)
                        .bind(&payload.media_type)
                        .bind(payload.byte_size)
                        .bind(&payload.stored_sha256)
                        .bind(payload.width)
                        .bind(payload.height)
                        .bind(&staged.0)
                        .execute(&mut *tx)
                        .await?;
                    sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='claimed',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3")
                        .bind(workspace_id)
                        .bind(plan_id)
                        .bind(&step.logical_key)
                        .execute(&mut *tx)
                        .await?;
                    (
                        serde_json::json!({"id":step.target_id,"purpose":payload.purpose,"media_type":payload.media_type,"byte_size":payload.byte_size,"sha256":payload.stored_sha256,"source_byte_size":payload.source_byte_size,"source_sha256":payload.source_sha256}),
                        Vec::new(),
                    )
                }
                PlanResourceKind::WorkspaceSetting => {
                    self.apply_workspace_setting_step(&mut tx, application_id, &step)
                        .await?
                }
                _ => {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "unsupported persisted resource kind".into(),
                    ));
                }
            }
        };
        sqlx::query("UPDATE solution_pack_application_steps SET state='completed', result_snapshot=$3, completed_at=clock_timestamp(), updated_at=clock_timestamp() WHERE workspace_id=$1 AND application_id=$2 AND position=$4 AND state='pending'")
            .bind(workspace_id).bind(application_id).bind(result_snapshot).bind(step.position).execute(&mut *tx).await?;
        sqlx::query("UPDATE solution_pack_applications SET updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2")
            .bind(workspace_id).bind(application_id).execute(&mut *tx).await?;
        let mut audit_repository = self.clone();
        if let Some(audit) = audit_repository.audit_context.as_mut() {
            audit.target = serde_json::json!({"type":step.resource_kind,"id":step.target_id,"application_id":application_id,"logical_key":step.logical_key});
        }
        audit_repository.write_audit_event(&mut tx).await?;
        for event in events {
            self.enqueue_event(&mut tx, event).await?;
        }
        tx.commit().await?;
        sample_records.count_committed_record_mutations();
        Ok(true)
    }

    pub(super) async fn ensure_target_absent(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        step: &PendingApplicationStep,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        if step.resource_kind == PlanResourceKind::SampleRecord {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND id=$2)",
            )
            .bind(workspace_id)
            .bind(step.target_id)
            .fetch_one(&mut **tx)
            .await?;
            return if exists {
                Err(RepositoryError::SolutionPackPlanStale)
            } else {
                Ok(())
            };
        }
        if step.resource_kind == PlanResourceKind::PresentationAsset {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM presentation_assets WHERE workspace_id=$1 AND id=$2)",
            )
            .bind(workspace_id)
            .bind(step.target_id)
            .fetch_one(&mut **tx)
            .await?;
            return if exists {
                Err(RepositoryError::SolutionPackPlanStale)
            } else {
                Ok(())
            };
        }
        if matches!(
            step.resource_kind,
            PlanResourceKind::PublicationChannel
                | PlanResourceKind::Rule
                | PlanResourceKind::Workflow
                | PlanResourceKind::SavedSearch
        ) {
            match step.resource_kind {
                PlanResourceKind::Rule => {
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                        .bind(format!("rule-code:{workspace_id}:{}", step.target_code))
                        .execute(&mut **tx)
                        .await?;
                }
                PlanResourceKind::Workflow => {
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                        .bind(format!("workflow-code:{workspace_id}:{}", step.target_code))
                        .execute(&mut **tx)
                        .await?;
                }
                PlanResourceKind::PublicationChannel => {
                    sqlx::query("SELECT id FROM attribute_contexts WHERE workspace_id=$1 AND id=$2 FOR UPDATE")
                        .bind(workspace_id)
                        .bind(step.target_id)
                        .execute(&mut **tx)
                        .await?;
                }
                _ => {}
            }
            let (exists, code_taken) = self
                .seed_target_state(tx, step.resource_kind, step.target_id, &step.target_code)
                .await?;
            return if exists || code_taken {
                Err(RepositoryError::SolutionPackPlanStale)
            } else {
                Ok(())
            };
        }
        if !matches!(
            step.resource_kind,
            PlanResourceKind::Blueprint | PlanResourceKind::Context
        ) {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "unsupported persisted resource kind".into(),
            ));
        }
        super::super::lock_workspace_resource_code(tx, workspace_id, &step.target_code).await?;
        // The workspace row comes before the table lock below, the order
        // context creation uses (see the lock order in `mod.rs`); both steps
        // advance a workspace generation later anyway.
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(workspace_id)
            .execute(&mut **tx)
            .await?;
        // Attribute contexts share the physical code namespace. PostgreSQL has
        // no row lock for an absent key, so hold a short table lock while the
        // blueprint insert and its cross-kind absence check commit atomically.
        sqlx::query("LOCK TABLE attribute_contexts IN SHARE MODE")
            .execute(&mut **tx)
            .await?;
        let exists =
            !super::super::workspace_resource_code_matches(tx, workspace_id, &step.target_code)
                .await?
                .is_empty();
        if exists {
            Err(RepositoryError::SolutionPackPlanStale)
        } else {
            Ok(())
        }
    }

    pub(super) async fn record_solution_pack_failure(
        &self,
        application_id: Uuid,
        attempted_position: Option<i64>,
        error: &RepositoryError,
    ) -> Result<bool, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        let (application_state, plan_id) = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT state,plan_id FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_one(&mut *tx)
        .await?;
        if stored_code::<SolutionPackApplicationState>(application_state)?
            == SolutionPackApplicationState::Completed
        {
            tx.commit().await?;
            return Ok(true);
        }
        let step_state = match attempted_position {
            Some(position) => sqlx::query_scalar::<_, String>(
                "SELECT state FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 AND position=$3",
            )
            .bind(workspace_id)
            .bind(application_id)
            .bind(position)
            .fetch_optional(&mut *tx)
            .await?,
            None => None,
        };
        if step_state.map(stored_code).transpose()? == Some(SolutionPackStepState::Completed) {
            tx.commit().await?;
            return Ok(true);
        }
        if attempted_position.is_none() {
            let pending = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 AND state='pending')",
            )
            .bind(workspace_id)
            .bind(application_id)
            .fetch_one(&mut *tx)
            .await?;
            if !pending {
                tx.commit().await?;
                return Ok(true);
            }
        }
        let (state, code) = match error {
            RepositoryError::SolutionPackPlanStale => {
                (SolutionPackApplicationState::Invalid, "plan_stale")
            }
            RepositoryError::SolutionPackApplicationInvalid => {
                (SolutionPackApplicationState::Invalid, "application_invalid")
            }
            RepositoryError::SolutionPackAssetObjectIntegrityFailed => (
                SolutionPackApplicationState::Invalid,
                "asset_object_integrity_failed",
            ),
            _ => (SolutionPackApplicationState::Failed, "step_failed"),
        };
        let message = bounded_diagnostic(&error.to_string());
        if state == SolutionPackApplicationState::Invalid {
            invalidate_solution_pack_application(
                &mut tx,
                workspace_id,
                application_id,
                plan_id,
                code,
                &message,
            )
            .await?;
        } else {
            sqlx::query("UPDATE solution_pack_applications SET state=$3, diagnostic_code=$4, diagnostic_message=$5, updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state <> 'completed'")
                .bind(workspace_id).bind(application_id).bind(state.as_str()).bind(code).bind(&message).execute(&mut *tx).await?;
        }
        if let Some(position) = attempted_position {
            sqlx::query("UPDATE solution_pack_application_steps SET state='failed', diagnostic_code=$4, diagnostic_message=$5, updated_at=clock_timestamp() WHERE workspace_id=$1 AND application_id=$2 AND position=$3 AND state='pending'")
                .bind(workspace_id).bind(application_id).bind(position).bind(code).bind(message).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(false)
    }

    pub async fn get_solution_pack_application(
        &self,
        application_id: Uuid,
    ) -> Result<Option<SolutionPackApplication>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        let Some(mut application) = sqlx::query_as::<_, SolutionPackApplication>(
            "SELECT id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,diagnostic_code,diagnostic_message,mapping_snapshot,readme_markdown,release_notes_markdown,setup_checklist,started_at,updated_at,completed_at,resumable_until,abandoned_at FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2",
        )
        .bind(workspace_id).bind(application_id).fetch_optional(&mut *tx).await? else {
            tx.commit().await?;
            return Ok(None);
        };
        application.steps = sqlx::query_as::<_, SolutionPackApplicationStep>(
            "SELECT position,resource_kind,logical_key,target_id,target_code,target_version,state,diagnostic_code,diagnostic_message,result_snapshot,created_at,updated_at,completed_at FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 ORDER BY position",
        ).bind(workspace_id).bind(application_id).fetch_all(&mut *tx).await?;
        application.checks =
            load_application_check_summaries(&mut tx, workspace_id, application_id).await?;
        application.latest_check_run =
            load_latest_check_run(&mut tx, workspace_id, application_id).await?;
        tx.commit().await?;
        Ok(Some(application))
    }

    pub async fn list_solution_pack_applications(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SolutionPackApplicationSummary>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as::<_, SolutionPackApplicationSummary>(
            "SELECT id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,diagnostic_code,diagnostic_message,started_at,updated_at,completed_at,resumable_until,abandoned_at FROM solution_pack_applications WHERE workspace_id=$1 ORDER BY started_at DESC,id DESC LIMIT $2 OFFSET $3",
        ).bind(workspace_id).bind(limit).bind(offset).fetch_all(&self.pool).await?)
    }

    /// Workspace context ids of the pack contexts a sample record uses, from
    /// the plan's reviewed context mappings.
    pub(super) async fn sample_context_ids(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        keys: std::collections::BTreeSet<&str>,
    ) -> Result<std::collections::BTreeMap<String, Uuid>, RepositoryError> {
        if keys.is_empty() {
            return Ok(Default::default());
        }
        let keys = keys.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let contexts = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT m.logical_key,m.target_id FROM solution_pack_plan_mappings m JOIN attribute_contexts c ON c.workspace_id=m.workspace_id AND c.id=m.target_id AND c.code=m.target_code WHERE m.workspace_id=$1 AND m.plan_id=$2 AND m.resource_kind='context' AND m.logical_key=ANY($3)",
        )
        .bind(self.workspace_id.0)
        .bind(plan_id)
        .bind(&keys)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
        if contexts.len() != keys.len() {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        Ok(contexts)
    }

    /// Attaches bundled sample files to a just-created sample record through
    /// ordinary file storage. Each bundled path becomes one ordinary file the
    /// first time a sample record attaches it; later references link it.
    pub(super) async fn attach_sample_files(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        record_id: Uuid,
        values: &[crate::solution_pack_sample_data::SampleFileValue],
        contexts: &std::collections::BTreeMap<String, Uuid>,
        object_store: &dyn ObjectStore,
    ) -> Result<usize, RepositoryError> {
        if values.is_empty() {
            return Ok(0);
        }
        let workspace_id = self.workspace_id.0;
        let record = self.lock_record(tx, record_id).await?;
        let default_context: Uuid = sqlx::query_scalar(
            "SELECT id FROM attribute_contexts WHERE workspace_id=$1 AND code='default'",
        )
        .bind(workspace_id)
        .fetch_one(&mut **tx)
        .await?;
        let paths = values
            .iter()
            .flat_map(|value| &value.files)
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>();
        let staged = sqlx::query_as::<_, (String, Uuid, String, String, String, i64, String)>(
            "SELECT path,file_id,object_key,filename,media_type,byte_size,sha256 FROM solution_pack_plan_sample_files WHERE workspace_id=$1 AND plan_id=$2 AND path=ANY($3)",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .bind(&paths)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(|(path, file_id, object_key, filename, media_type, byte_size, sha256)| {
            (path, (file_id, object_key, filename, media_type, byte_size, sha256))
        })
        .collect::<std::collections::HashMap<_, _>>();
        let staged_ids = staged
            .values()
            .map(|(file_id, ..)| *file_id)
            .collect::<Vec<_>>();
        // Files an earlier sample record of this application already created.
        let mut created = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM files WHERE workspace_id=$1 AND id=ANY($2)",
        )
        .bind(workspace_id)
        .bind(&staged_ids)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
        let mut attached = 0;
        for value in values {
            let code = value.attribute.rsplit('/').next().unwrap_or_default();
            let (attribute_id, _, context_editable) =
                self.file_upload_attribute(tx, &record, code).await?;
            let context_id = value
                .context
                .as_ref()
                .map_or(default_context, |context| contexts[context]);
            self.validate_context_editable(tx, Some(context_id), context_editable)
                .await?;
            self.ensure_attribute_unlocked(tx, &record, code, context_id)
                .await?;
            let value_id: Uuid = sqlx::query_scalar(
                "INSERT INTO attribute_values (id, workspace_id, record_id, attribute_id, context_id, active) VALUES ($1, $2, $3, $4, $5, true) RETURNING id",
            )
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(record_id)
            .bind(attribute_id)
            .bind(context_id)
            .fetch_one(&mut **tx)
            .await?;
            for (position, file) in value.files.iter().enumerate() {
                let (file_id, object_key, filename, media_type, byte_size, sha256) =
                    staged.get(&file.path).cloned().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "sample file staging evidence is missing".into(),
                        )
                    })?;
                if filename != file.filename || media_type != file.media_type {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "sample file staging evidence is inconsistent".into(),
                    ));
                }
                if created.insert(file_id) {
                    verify_stored_object(object_store, &object_key, byte_size, &sha256).await?;
                    self.insert_file_in_transaction(
                        tx,
                        file_id,
                        crate::repository::NewUploadedFile {
                            original_filename: filename.clone(),
                            display_filename: filename,
                            mime_type: media_type,
                            byte_size: byte_size as u64,
                            sha256,
                            object_key,
                        },
                        super::super::files::UploadClaim::Immediate,
                    )
                    .await?;
                }
                self.insert_attribute_file_reference_in_transaction(
                    tx,
                    value_id,
                    file_id,
                    position as i32,
                )
                .await?;
                attached += 1;
            }
        }
        Ok(attached)
    }

    /// Whether a seed resource target exists by its planned id, and whether
    /// its planned code is taken by any resource.
    pub(super) async fn seed_target_state(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        resource_kind: PlanResourceKind,
        target_id: Uuid,
        target_code: &str,
    ) -> Result<(bool, bool), RepositoryError> {
        let query = match resource_kind {
            PlanResourceKind::Rule => {
                "SELECT EXISTS(SELECT 1 FROM rules WHERE workspace_id=$1 AND id=$2), EXISTS(SELECT 1 FROM rules WHERE workspace_id=$1 AND code=$3)"
            }
            PlanResourceKind::Workflow => {
                "SELECT EXISTS(SELECT 1 FROM workflows WHERE workspace_id=$1 AND id=$2), EXISTS(SELECT 1 FROM workflows WHERE workspace_id=$1 AND code=$3)"
            }
            PlanResourceKind::SavedSearch => {
                "SELECT EXISTS(SELECT 1 FROM saved_views WHERE workspace_id=$1 AND id=$2), false AND $3 <> ''"
            }
            PlanResourceKind::PublicationChannel => {
                "SELECT EXISTS(SELECT 1 FROM publication_channels WHERE workspace_id=$1 AND context_id=$2), false AND $3 <> ''"
            }
            _ => {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "unsupported persisted resource kind".into(),
                ));
            }
        };
        Ok(sqlx::query_as::<_, (bool, bool)>(query)
            .bind(self.workspace_id.0)
            .bind(target_id)
            .bind(target_code)
            .fetch_one(&mut **tx)
            .await?)
    }

    /// Creates one seed resource through its ordinary in-transaction path.
    pub(super) async fn apply_seed_step(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        step: &PendingApplicationStep,
    ) -> Result<(Value, Vec<crate::domain_events::NewDomainEvent>), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let payload = step.normalized_payload.as_ref();
        match (step.resource_kind, step.action) {
            (PlanResourceKind::Context, PlanActionKind::Create) => {
                let payload: ContextPayload = seed_payload(payload, "context")?;
                if payload.code != step.target_code {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted context mapping does not match its payload".into(),
                    ));
                }
                let context = self
                    .create_context_in_transaction(
                        tx,
                        step.target_id,
                        CreateAttributeContext {
                            code: payload.code,
                            data: payload.data,
                            parent_id: payload.parent_id,
                        },
                    )
                    .await
                    .map_err(solution_pack_mutation_error)?;
                Ok((
                    serde_json::json!({"id": context.id, "code": context.code, "parent_id": context.parent_id}),
                    vec![super::super::contexts::context_event(
                        self,
                        crate::domain_events::CONTEXT_CREATED_V1,
                        &context,
                    )],
                ))
            }
            (PlanResourceKind::PublicationChannel, PlanActionKind::Satisfied) => Ok((
                self.revalidate_satisfied_channel(tx, step.target_id, payload)
                    .await?,
                Vec::new(),
            )),
            (PlanResourceKind::PublicationChannel, PlanActionKind::Create) => {
                let payload: PublicationChannelPayload =
                    seed_payload(payload, "publication channel")?;
                if payload.context_id != step.target_id {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted publication channel mapping does not match its payload".into(),
                    ));
                }
                // The plan created this channel's step only when no channel
                // existed; the precondition check rejected one created since.
                self.upsert_publication_channel_in_transaction(
                    tx,
                    payload.context_id,
                    crate::model::UpdatePublicationChannel {
                        enabled: payload.enabled,
                        required_rule_codes: Some(payload.required_rule_codes.clone()),
                        require_valid_record: Some(payload.require_valid_record),
                    },
                )
                .await
                .map_err(solution_pack_mutation_error)?;
                Ok((payload.result(), Vec::new()))
            }
            (PlanResourceKind::Rule, PlanActionKind::Create) => {
                let payload: RulePayload = seed_payload(payload, "rule")?;
                let id = self
                    .create_rule_in_transaction(
                        tx,
                        step.target_id,
                        CreateRule {
                            blueprint_id: payload.blueprint_id,
                            context_id: payload.context_id,
                            definition: payload.definition,
                        },
                    )
                    .await
                    .map_err(solution_pack_mutation_error)?;
                let code: String = sqlx::query_scalar(
                    "SELECT code FROM rules WHERE workspace_id=$1 AND id=$2 AND version=1",
                )
                .bind(workspace_id)
                .bind(id)
                .fetch_one(&mut **tx)
                .await?;
                if code != step.target_code {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted rule mapping does not match its payload".into(),
                    ));
                }
                if payload.enabled {
                    // The ordinary enable gate: planning defers enforcing
                    // rules on blueprints that may already have records.
                    self.enable_rule_in_transaction(tx, id, false)
                        .await
                        .map_err(solution_pack_mutation_error)?;
                }
                Ok((
                    serde_json::json!({"id": id, "code": code, "version": 1, "enabled": payload.enabled}),
                    Vec::new(),
                ))
            }
            (PlanResourceKind::Workflow, PlanActionKind::Create) => {
                let payload: WorkflowPayload = seed_payload(payload, "workflow")?;
                let id = self
                    .create_workflow_in_transaction(
                        tx,
                        step.target_id,
                        CreateWorkflow {
                            definition: payload.definition,
                        },
                    )
                    .await
                    .map_err(solution_pack_mutation_error)?;
                let code: String = sqlx::query_scalar(
                    "SELECT code FROM workflows WHERE workspace_id=$1 AND id=$2 AND version=1",
                )
                .bind(workspace_id)
                .bind(id)
                .fetch_one(&mut **tx)
                .await?;
                if code != step.target_code {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted workflow mapping does not match its payload".into(),
                    ));
                }
                self.publish_workflow_revision_in_transaction(tx, id, 1)
                    .await?;
                if payload.enabled {
                    self.enable_workflow_revision_in_transaction(tx, id, 1)
                        .await?;
                }
                Ok((
                    serde_json::json!({"id": id, "code": code, "version": 1, "status": "published", "enabled": payload.enabled}),
                    Vec::new(),
                ))
            }
            (PlanResourceKind::SavedSearch, PlanActionKind::Create) => {
                let payload: SavedSearchPayload = seed_payload(payload, "saved search")?;
                if payload.visibility != "workspace" || !payload.state.is_object() {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted saved search payload".into(),
                    ));
                }
                // A workspace saved search is owned by the person applying the
                // seed, like any search they share.
                let owner = self
                    .audit_context
                    .as_ref()
                    .and_then(|context| context.actor_user_id)
                    .ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "a saved search can only be seeded by a signed-in user or personal token".into(),
                        )
                    })?;
                // Validated and normalized like every other saved-search write.
                attricat_validation::saved_search::validate_state(
                    attricat_validation::saved_search::EXPLORER_SEARCH_KIND,
                    &payload.state,
                )
                .map_err(|reason| {
                    RepositoryError::InvalidSolutionPackPlan(format!(
                        "invalid persisted saved search state: {reason}"
                    ))
                })?;
                let state = attricat_validation::saved_search::normalize_state(&payload.state);
                self.create_saved_view_in_transaction(
                    tx,
                    step.target_id,
                    &super::super::saved_views::NewSavedView {
                        owner_user_id: owner,
                        name: Some(&payload.name),
                        description: payload.description.as_deref(),
                        visibility: "workspace",
                        state: &state,
                    },
                )
                .await?;
                Ok((
                    serde_json::json!({"id": step.target_id, "name": payload.name, "visibility": "workspace", "owner_user_id": owner}),
                    Vec::new(),
                ))
            }
            _ => Err(RepositoryError::InvalidSolutionPackPlan(
                "unsupported persisted seed step".into(),
            )),
        }
    }
}

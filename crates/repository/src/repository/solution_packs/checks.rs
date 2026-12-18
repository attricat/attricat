//! Post-application check runs and their evaluation.

use super::*;

pub(super) async fn load_application_check_summaries(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    application_id: Uuid,
) -> Result<Vec<SolutionPackCheckSummary>, RepositoryError> {
    let rows = sqlx::query_as::<_, (i64, String, String, Value)>("SELECT position,check_key,title,predicate FROM solution_pack_application_check_definitions WHERE workspace_id=$1 AND application_id=$2 ORDER BY position")
        .bind(workspace_id).bind(application_id).fetch_all(&mut **tx).await?;
    rows.into_iter()
        .map(|(position, key, title, value)| {
            let predicate: SolutionPackCheckPredicate =
                serde_json::from_value(value).map_err(|_| {
                    RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted check predicate".into(),
                    )
                })?;
            Ok(SolutionPackCheckSummary {
                position,
                key,
                title,
                predicate_type: predicate.predicate_type().to_owned(),
            })
        })
        .collect()
}

pub(super) async fn load_latest_check_run(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    application_id: Uuid,
) -> Result<Option<SolutionPackCheckRunSummary>, RepositoryError> {
    Ok(sqlx::query_as::<_, SolutionPackCheckRunSummary>("SELECT id,application_id,request_id,correlation_id,trigger,total_count,passed_count,failed_count,started_at,completed_at FROM solution_pack_check_runs WHERE workspace_id=$1 AND application_id=$2 ORDER BY completed_at DESC,id DESC LIMIT 1")
        .bind(workspace_id).bind(application_id).fetch_optional(&mut **tx).await?)
}

pub(super) async fn evaluate_solution_pack_check(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    application_id: Uuid,
    plan_id: Uuid,
    predicate: &SolutionPackCheckPredicate,
) -> Result<(bool, String, String, Value), RepositoryError> {
    match predicate {
        SolutionPackCheckPredicate::BlueprintPublished { blueprint } => {
            let target_code =
                check_blueprint_target(tx, workspace_id, application_id, blueprint).await?;
            let Some(target_code) = target_code else {
                return Ok(unresolvable());
            };
            let published: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blueprints WHERE workspace_id=$1 AND code=$2 AND status='published' AND deleted_at IS NULL)")
                .bind(workspace_id).bind(&target_code).fetch_one(&mut **tx).await?;
            Ok(check_outcome(
                published,
                "published",
                "not_published",
                serde_json::json!({"blueprint_code":target_code}),
            ))
        }
        SolutionPackCheckPredicate::ExploreNavigationEntryPresent { blueprint } => {
            let target_code =
                check_blueprint_target(tx, workspace_id, application_id, blueprint).await?;
            let Some(target_code) = target_code else {
                return Ok(unresolvable());
            };
            let settings: Value = sqlx::query_scalar(
                "SELECT settings FROM workspaces WHERE id=$1 AND deleted_at IS NULL",
            )
            .bind(workspace_id)
            .fetch_one(&mut **tx)
            .await?;
            let navigation = settings
                .get("explore_navigation")
                .cloned()
                .unwrap_or_else(|| serde_json::json!([]));
            let entries = match super::super::workspace_navigation::parse_stored_explore_navigation(
                navigation,
            ) {
                Ok(entries) => entries,
                Err(()) => {
                    return Ok(check_outcome(
                        false,
                        "present",
                        "invalid_workspace_navigation",
                        serde_json::json!({"blueprint_code":target_code}),
                    ));
                }
            };
            let published: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM blueprints WHERE workspace_id=$1 AND code=$2 AND kind='record' AND status='published' AND deleted_at IS NULL)")
                .bind(workspace_id)
                .bind(&target_code)
                .fetch_one(&mut **tx)
                .await?;
            let present = published
                && entries
                    .iter()
                    .any(|entry| entry.blueprint_code == target_code);
            Ok(check_outcome(
                present,
                "present",
                if published {
                    "missing"
                } else {
                    "not_published"
                },
                serde_json::json!({"blueprint_code":target_code}),
            ))
        }
        SolutionPackCheckPredicate::ExtensionInstalled { extension }
        | SolutionPackCheckPredicate::ExtensionEnabled { extension }
        | SolutionPackCheckPredicate::ExtensionConfigurationMatches { extension } => {
            let requirement = sqlx::query_as::<_, (String, String, Value)>("SELECT extension_id,version_requirement,evaluation_template FROM solution_pack_plan_extension_requirements WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3")
                .bind(workspace_id).bind(plan_id).bind(extension).fetch_optional(&mut **tx).await?;
            let Some((extension_id, version_requirement, template)) = requirement else {
                return Ok(unresolvable());
            };
            let installed = sqlx::query_as::<_, (Uuid, String, String, Value, bool, bool)>(concat!("SELECT i.installed_release_id,r.version,i.state,i.configuration,w.extensions_enabled,", crate::repository::extension_allowlist_admits!(), " FROM extension_installations i JOIN installed_extension_releases r ON r.id=i.installed_release_id AND r.workspace_id=i.workspace_id JOIN workspaces w ON w.id=i.workspace_id WHERE i.workspace_id=$1 AND i.extension_id=$2"))
                .bind(workspace_id).bind(&extension_id).fetch_optional(&mut **tx).await?;
            let Some((release_id, version, state, configuration, workspace_enabled, allowlisted)) =
                installed
            else {
                return Ok(check_outcome(
                    false,
                    "satisfied",
                    "not_installed",
                    serde_json::json!({"extension_id":extension_id}),
                ));
            };
            let version_matches = parse_version_req(&version_requirement)
                .ok()
                .zip(semver::Version::parse(&version).ok())
                .is_some_and(|(requirement, version)| requirement.matches(&version));
            let installed_ok = version_matches && state != ExtensionState::Quarantined.as_str();
            let evidence =
                serde_json::json!({"extension_id":extension_id,"version":version,"state":state});
            match predicate {
                SolutionPackCheckPredicate::ExtensionInstalled { .. } => Ok(check_outcome(
                    installed_ok,
                    "installed",
                    if !version_matches {
                        "incompatible_version"
                    } else if state == ExtensionState::Quarantined.as_str() {
                        "quarantined"
                    } else {
                        "not_installed"
                    },
                    evidence,
                )),
                SolutionPackCheckPredicate::ExtensionEnabled { .. } => {
                    let (enabled, failure_reason) = extension_enabled_evaluation(
                        installed_ok,
                        &state,
                        workspace_enabled,
                        allowlisted && extension_policy::allows(&extension_id, release_id),
                    );
                    Ok(check_outcome(enabled, "enabled", failure_reason, evidence))
                }
                SolutionPackCheckPredicate::ExtensionConfigurationMatches { .. } => {
                    let matches = installed_ok && json_deep_contains(&configuration, &template);
                    Ok(check_outcome(
                        matches,
                        "configuration_matches",
                        if !installed_ok {
                            "not_installed"
                        } else {
                            "configuration_mismatch"
                        },
                        evidence,
                    ))
                }
                _ => unreachable!(),
            }
        }
        SolutionPackCheckPredicate::WorkspaceExtensionLayoutPlacementPresent { contribution } => {
            // A skipped layout has a row with no payload.
            let payload: Option<Option<Value>> = sqlx::query_scalar("SELECT normalized_payload FROM solution_pack_plan_actions WHERE workspace_id=$1 AND plan_id=$2 AND logical_key='workspace/extension-layout'")
                .bind(workspace_id).bind(plan_id).fetch_optional(&mut **tx).await?;
            let Some(payload) = payload.flatten() else {
                return Ok(unresolvable());
            };
            let entries = parse_extension_layout_payload(payload)?;
            let Some(desired) = entries
                .into_iter()
                .find(|entry| entry.contribution == *contribution)
            else {
                return Ok(unresolvable());
            };
            let settings: Value = sqlx::query_scalar(
                "SELECT settings FROM workspaces WHERE id=$1 AND deleted_at IS NULL",
            )
            .bind(workspace_id)
            .fetch_one(&mut **tx)
            .await?;
            let layout = super::super::extensions::without_removed_outlets(
                settings
                    .get("extension_layout")
                    .cloned()
                    .unwrap_or_else(empty_workspace_extension_layout),
            );
            let placement = classify_extension_layout_placement(
                &layout,
                contribution,
                &desired.outlet,
                desired.hidden,
                desired.promoted,
            );
            let passed = placement == ExtensionLayoutPlacement::Exact;
            Ok(check_outcome(
                passed,
                "present",
                "placement_mismatch",
                serde_json::json!({"contribution":contribution,"outlet":desired.outlet,"hidden":desired.hidden,"promoted":desired.promoted}),
            ))
        }
    }
}

pub(super) async fn check_blueprint_target(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    application_id: Uuid,
    logical_key: &str,
) -> Result<Option<String>, RepositoryError> {
    Ok(sqlx::query_scalar("SELECT target_code FROM solution_pack_application_steps WHERE workspace_id=$1 AND application_id=$2 AND logical_key=$3 AND state='completed'")
        .bind(workspace_id).bind(application_id).bind(logical_key).fetch_optional(&mut **tx).await?)
}

pub(super) fn extension_enabled_evaluation(
    installed_ok: bool,
    state: &str,
    workspace_enabled: bool,
    policy_compatible: bool,
) -> (bool, &'static str) {
    if !installed_ok {
        (false, "not_installed")
    } else if state != ExtensionState::Enabled.as_str() {
        (false, "disabled")
    } else if !workspace_enabled {
        (false, "workspace_extensions_disabled")
    } else if !policy_compatible {
        (false, "policy_incompatible")
    } else {
        (true, "enabled")
    }
}

pub(super) fn check_outcome(
    passed: bool,
    pass_reason: &str,
    fail_reason: &str,
    evidence: Value,
) -> (bool, String, String, Value) {
    let reason = if passed { pass_reason } else { fail_reason };
    (
        passed,
        reason.to_owned(),
        if passed {
            "Check passed."
        } else {
            "Check did not pass."
        }
        .to_owned(),
        evidence,
    )
}

pub(super) fn unresolvable() -> (bool, String, String, Value) {
    (
        false,
        "not_resolvable".into(),
        "The pack reference cannot be resolved for this application.".into(),
        serde_json::json!({}),
    )
}

impl AttricatRepository {
    pub(super) async fn ensure_initial_solution_pack_check_run(
        &self,
        application_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM solution_pack_check_runs WHERE workspace_id=$1 AND application_id=$2 AND trigger='post_apply')")
            .bind(workspace_id)
            .bind(application_id)
            .fetch_one(&self.pool)
            .await?;
        if !exists {
            self.create_solution_pack_check_run(application_id, "post_apply")
                .await?;
        }
        Ok(())
    }

    pub async fn rerun_solution_pack_checks(
        &self,
        application_id: Uuid,
    ) -> Result<SolutionPackCheckRun, RepositoryError> {
        self.create_solution_pack_check_run(application_id, "manual")
            .await
    }

    pub async fn list_solution_pack_check_runs(
        &self,
        application_id: Uuid,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SolutionPackCheckRunSummary>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let application_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2)")
            .bind(workspace_id).bind(application_id).fetch_one(&self.pool).await?;
        if !application_exists {
            return Err(RepositoryError::NotFound("solution-pack application"));
        }
        Ok(sqlx::query_as::<_, SolutionPackCheckRunSummary>("SELECT id,application_id,request_id,correlation_id,trigger,total_count,passed_count,failed_count,started_at,completed_at FROM solution_pack_check_runs WHERE workspace_id=$1 AND application_id=$2 ORDER BY completed_at DESC,id DESC LIMIT $3 OFFSET $4")
            .bind(workspace_id).bind(application_id).bind(limit).bind(offset).fetch_all(&self.pool).await?)
    }

    pub async fn get_solution_pack_check_run(
        &self,
        application_id: Uuid,
        run_id: Uuid,
    ) -> Result<Option<SolutionPackCheckRun>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let Some(summary) = sqlx::query_as::<_, SolutionPackCheckRunSummary>("SELECT id,application_id,request_id,correlation_id,trigger,total_count,passed_count,failed_count,started_at,completed_at FROM solution_pack_check_runs WHERE workspace_id=$1 AND application_id=$2 AND id=$3")
            .bind(workspace_id).bind(application_id).bind(run_id).fetch_optional(&self.pool).await? else {
            return Ok(None);
        };
        let results = sqlx::query_as::<_, SolutionPackCheckResult>("SELECT position,check_key AS key,title,predicate_type,passed,reason_code,summary,evidence,evaluated_at FROM solution_pack_check_results WHERE workspace_id=$1 AND run_id=$2 ORDER BY position")
            .bind(workspace_id).bind(run_id).fetch_all(&self.pool).await?;
        Ok(Some(SolutionPackCheckRun { summary, results }))
    }

    pub(super) async fn create_solution_pack_check_run(
        &self,
        application_id: Uuid,
        trigger: &str,
    ) -> Result<SolutionPackCheckRun, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        let application = sqlx::query_as::<_, (Uuid, String)>("SELECT plan_id,state FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2 FOR UPDATE")
            .bind(workspace_id).bind(application_id).fetch_optional(&mut *tx).await?
            .ok_or(RepositoryError::NotFound("solution-pack application"))?;
        if stored_code::<SolutionPackApplicationState>(application.1.clone())?
            != SolutionPackApplicationState::Completed
        {
            return Err(RepositoryError::SolutionPackApplicationInvalid);
        }
        if trigger == "post_apply"
            && let Some(run_id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM solution_pack_check_runs WHERE workspace_id=$1 AND application_id=$2 AND trigger='post_apply'")
                .bind(workspace_id).bind(application_id).fetch_optional(&mut *tx).await?
        {
            tx.commit().await?;
            return self.get_solution_pack_check_run(application_id, run_id).await?
                .ok_or(RepositoryError::NotFound("solution-pack check run"));
        }
        let definitions = sqlx::query_as::<_, (i64, String, String, Value)>("SELECT position,check_key,title,predicate FROM solution_pack_application_check_definitions WHERE workspace_id=$1 AND application_id=$2 ORDER BY position")
            .bind(workspace_id).bind(application_id).fetch_all(&mut *tx).await?;
        let started_at = Utc::now();
        let mut results = Vec::with_capacity(definitions.len());
        for (position, key, title, predicate) in definitions {
            let predicate: SolutionPackCheckPredicate =
                serde_json::from_value(predicate).map_err(|_| {
                    RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted check predicate".into(),
                    )
                })?;
            let (passed, reason_code, summary, evidence) = evaluate_solution_pack_check(
                &mut tx,
                workspace_id,
                application_id,
                application.0,
                &predicate,
            )
            .await?;
            results.push(SolutionPackCheckResult {
                position,
                key,
                title,
                predicate_type: predicate.predicate_type().to_owned(),
                passed,
                reason_code,
                summary,
                evidence,
                evaluated_at: Utc::now(),
            });
        }
        let completed_at = Utc::now();
        let passed_count = results.iter().filter(|result| result.passed).count() as i64;
        let run_id = Uuid::new_v4();
        let request_id = self
            .audit_context
            .as_ref()
            .map_or_else(Uuid::new_v4, |audit| audit.request_id);
        let correlation_id = self
            .audit_context
            .as_ref()
            .map_or(request_id, |audit| audit.correlation_id);
        let actor_user_id = self
            .audit_context
            .as_ref()
            .and_then(|audit| audit.actor_user_id);
        let actor_token_id = self
            .audit_context
            .as_ref()
            .and_then(|audit| audit.actor_token_id);
        let run = SolutionPackCheckRun {
            summary: SolutionPackCheckRunSummary {
                id: run_id,
                application_id,
                request_id,
                correlation_id,
                trigger: trigger.to_owned(),
                total_count: results.len() as i64,
                passed_count,
                failed_count: results.len() as i64 - passed_count,
                started_at,
                completed_at,
            },
            results,
        };
        let response_size = serde_json::to_vec(&run)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?
            .len();
        if response_size > MAX_SOLUTION_PACK_CHECK_RUN_RESPONSE_BYTES {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "solution-pack check response exceeds the size limit".to_owned(),
            ));
        }
        sqlx::query("INSERT INTO solution_pack_check_runs (id,workspace_id,application_id,actor_user_id,actor_token_id,request_id,correlation_id,trigger,total_count,passed_count,failed_count,started_at,completed_at) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)")
            .bind(run_id).bind(workspace_id).bind(application_id).bind(actor_user_id).bind(actor_token_id)
            .bind(request_id).bind(correlation_id).bind(trigger).bind(run.summary.total_count).bind(run.summary.passed_count)
            .bind(run.summary.failed_count).bind(started_at).bind(completed_at).execute(&mut *tx).await?;
        if !run.results.is_empty() {
            let results = &run.results;
            sqlx::query("INSERT INTO solution_pack_check_results (run_id,workspace_id,position,check_key,title,predicate_type,passed,reason_code,summary,evidence,evaluated_at) SELECT $1,$2,r.position,r.check_key,r.title,r.predicate_type,r.passed,r.reason_code,r.summary,r.evidence,r.evaluated_at FROM unnest($3::bigint[],$4::text[],$5::text[],$6::text[],$7::bool[],$8::text[],$9::text[],$10::jsonb[],$11::timestamptz[]) WITH ORDINALITY AS r(position,check_key,title,predicate_type,passed,reason_code,summary,evidence,evaluated_at,ordinal) ORDER BY r.ordinal")
                .bind(run_id)
                .bind(workspace_id)
                .bind(results.iter().map(|result| result.position).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.key.as_str()).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.title.as_str()).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.predicate_type.as_str()).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.passed).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.reason_code.as_str()).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.summary.as_str()).collect::<Vec<_>>())
                .bind(results.iter().map(|result| &result.evidence).collect::<Vec<_>>())
                .bind(results.iter().map(|result| result.evaluated_at).collect::<Vec<_>>())
                .execute(&mut *tx)
                .await?;
        }
        let mut audit_repository = self.clone();
        if let Some(audit) = audit_repository.audit_context.as_mut() {
            audit.target = serde_json::json!({"type":"solution_pack_check_run","id":run_id,"application_id":application_id,"trigger":trigger});
        }
        audit_repository.write_audit_event(&mut tx).await?;
        tx.commit().await?;
        Ok(run)
    }
}

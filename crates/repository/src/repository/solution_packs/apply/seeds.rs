//! Applying a pack's seeded definitions and workspace settings.

use super::*;
use attricat_domain::states::SavedViewVisibility;

pub(in super::super) fn seed_payload<T: serde::de::DeserializeOwned>(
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

impl AttricatRepository {
    /// Appends the pack's Explore navigation or extension layout entries to
    /// the workspace settings, or records that they are already satisfied.
    pub(in super::super) async fn apply_workspace_setting_step(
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
            if step.target_code == EXPLORE_NAVIGATION_TARGET {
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
            } else if step.target_code == EXTENSION_LAYOUT_TARGET {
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

    /// Whether a seed resource target exists by its planned id, and whether
    /// its planned code is taken by any resource.
    pub(in super::super) async fn seed_target_state(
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
    pub(in super::super) async fn apply_seed_step(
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
                    vec![super::super::super::contexts::context_event(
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
                if payload.visibility != SavedViewVisibility::Workspace.as_str()
                    || !payload.state.is_object()
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted saved search payload".into(),
                    ));
                }
                // A workspace saved search is owned by the person applying the
                // seed, like any search they share. When no person applies it
                // (the deployment operator installs the pack), the workspace's
                // owner, or the person invited to become it, owns it; the
                // audit log still attributes the write to the operator.
                let actor = self
                    .audit_context
                    .as_ref()
                    .and_then(|context| context.actor_user_id);
                let owner = match actor {
                    Some(actor) => actor,
                    None => self.seeded_saved_view_owner_on(tx).await?.ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "a saved search needs a workspace owner or owner invitation to belong to".into(),
                        )
                    })?,
                };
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
                    &super::super::super::saved_views::NewSavedView {
                        owner_user_id: owner,
                        name: Some(&payload.name),
                        description: payload.description.as_deref(),
                        visibility: SavedViewVisibility::Workspace,
                        state: &state,
                    },
                )
                .await?;
                Ok((
                    serde_json::json!({"id": step.target_id, "name": payload.name, "visibility": SavedViewVisibility::Workspace, "owner_user_id": owner}),
                    Vec::new(),
                ))
            }
            _ => Err(RepositoryError::InvalidSolutionPackPlan(
                "unsupported persisted seed step".into(),
            )),
        }
    }
}

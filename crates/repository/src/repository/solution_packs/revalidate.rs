//! Rechecking a persisted plan against the workspace before each application step.

use super::*;
use attricat_blueprint::BlueprintKind;

impl AttricatRepository {
    pub(super) async fn validate_persisted_solution_pack_resources(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mappings = sqlx::query_as::<_, SolutionPackPlanMapping>(
            AssertSqlSafe(format!("SELECT {PLAN_MAPPING_COLUMNS},snapshot FROM solution_pack_plan_mappings WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position")),
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&mut **tx)
        .await?;
        let actions = sqlx::query_as::<_, PersistedSolutionPackPlanAction>(
            "SELECT resource_kind,logical_key,action,reason_code,normalized_payload,preconditions FROM solution_pack_plan_actions WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&mut **tx)
        .await?;
        let stored_evidence_sha256: Option<String> = sqlx::query_scalar(
            "SELECT resource_evidence_sha256 FROM solution_pack_plans WHERE workspace_id=$1 AND id=$2",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_one(&mut **tx)
        .await?;
        let stored_evidence_sha256 = stored_evidence_sha256.ok_or_else(|| {
            RepositoryError::InvalidSolutionPackPlan(
                "persisted solution-pack resource evidence is missing".into(),
            )
        })?;
        // The persisted digest is authoritative even if every covered row or its
        // mapping/action discriminator was modified after review.
        if stored_evidence_sha256
            != plan_resource_evidence_sha256(tx, workspace_id, plan_id).await?
        {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "persisted solution-pack resource evidence is inconsistent".into(),
            ));
        }
        validate_sample_staging_integrity(tx, workspace_id, plan_id).await?;
        if mappings.len() != actions.len() {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "persisted resource mappings and actions do not match".into(),
            ));
        }
        let mappings_by_key = mappings
            .iter()
            .map(|mapping| (mapping.logical_key.as_str(), mapping))
            .collect::<std::collections::BTreeMap<_, _>>();
        for mapping in &mappings {
            let valid = match mapping.resource_kind {
                PlanResourceKind::Blueprint => match mapping.mapping_kind {
                    MappingKind::Create => mapping.target_version == Some(1),
                    MappingKind::Existing => {
                        mapping.target_version.is_some_and(|version| version > 0)
                    }
                    _ => false,
                },
                PlanResourceKind::PresentationAsset => {
                    matches!(
                        mapping.mapping_kind,
                        MappingKind::Create | MappingKind::Existing
                    ) && mapping.target_version.is_none()
                        && mapping.target_code == "presentation_asset"
                }
                PlanResourceKind::SampleRecord => {
                    mapping.mapping_kind == MappingKind::Create
                        && mapping.target_version.is_none()
                        && mapping.target_code == "sample_record"
                }
                PlanResourceKind::Prerequisite => {
                    mapping.mapping_kind == MappingKind::Existing
                        && mapping.target_version.is_none()
                }
                PlanResourceKind::Context | PlanResourceKind::PublicationChannel => {
                    matches!(
                        mapping.mapping_kind,
                        MappingKind::Create | MappingKind::Existing
                    ) && mapping.target_version.is_none()
                }
                PlanResourceKind::Rule | PlanResourceKind::Workflow => {
                    mapping.mapping_kind == MappingKind::Create && mapping.target_version == Some(1)
                }
                PlanResourceKind::SavedSearch => {
                    mapping.mapping_kind == MappingKind::Create
                        && mapping.target_version.is_none()
                        && mapping.target_code == "saved_search"
                }
                PlanResourceKind::WorkspaceSetting => {
                    mapping.mapping_kind == MappingKind::Workspace
                        && mapping.target_id == workspace_id
                        && mapping.target_version.is_none()
                        && matches!(
                            (mapping.logical_key.as_str(), mapping.target_code.as_str()),
                            ("workspace/explore-navigation", "explore_navigation")
                                | ("workspace/extension-layout", "extension_layout")
                                | ("workspace/lexicon", "lexicon")
                        )
                }
            };
            if !valid {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "unsupported persisted resource mapping".into(),
                ));
            }
            if mapping.mapping_kind == MappingKind::Existing
                && mapping.resource_kind == PlanResourceKind::PresentationAsset
            {
                let snapshot: ExistingAssetEvidence =
                    serde_json::from_value(mapping.snapshot.clone().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "existing asset mapping is missing snapshot evidence".into(),
                        )
                    })?)
                    .map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "existing asset mapping snapshot is invalid".into(),
                        )
                    })?;
                if snapshot.id != mapping.target_id
                    || snapshot.kind.is_some()
                    || !matches!(snapshot.purpose.as_str(), "logo" | "icon" | "illustration")
                    || !matches!(
                        snapshot.media_type.as_str(),
                        "image/png" | "image/jpeg" | "image/webp" | "image/svg+xml"
                    )
                    || snapshot.byte_size <= 0
                    || snapshot.byte_size > MAX_PRESENTATION_ASSET_BYTES
                    || snapshot.sha256.len() != SHA256_HEX_LEN
                    || snapshot.source_sha256.len() != SHA256_HEX_LEN
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "existing asset mapping snapshot does not match its target".into(),
                    ));
                }
            }
            if mapping.mapping_kind == MappingKind::Existing
                && mapping.resource_kind == PlanResourceKind::Blueprint
            {
                let snapshot = mapping
                    .snapshot
                    .clone()
                    .ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "existing mapping is missing snapshot evidence".into(),
                        )
                    })
                    .and_then(|value| {
                        serde_json::from_value::<ExistingBlueprintMappingSnapshot>(value).map_err(
                            |_| {
                                RepositoryError::InvalidSolutionPackPlan(
                                    "existing mapping snapshot is invalid".into(),
                                )
                            },
                        )
                    })?;
                if snapshot.id != mapping.target_id
                    || snapshot.code != mapping.target_code
                    || Some(snapshot.version) != mapping.target_version
                    || ![BlueprintKind::Record, BlueprintKind::Mixin]
                        .iter()
                        .any(|kind| snapshot.kind == kind.as_str())
                    || !is_lowercase_sha256_hex(&snapshot.definition_hash)
                    || !is_lowercase_sha256_hex(&snapshot.canonical_definition_hash)
                    || snapshot.status != RevisionStatus::Published.as_str()
                    || snapshot.deleted
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "existing mapping snapshot does not match its target".into(),
                    ));
                }
            }
        }
        for action in &actions {
            let Some(mapping) = mappings_by_key.get(action.logical_key.as_str()) else {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "persisted resource action has no mapping".into(),
                ));
            };
            // Mapping positions preserve manifest declaration order while action positions
            // preserve dependency execution order. The logical key is their stable join key.
            let valid = action.resource_kind == mapping.resource_kind
                && match action.resource_kind {
                    PlanResourceKind::Blueprint => {
                        matches!(
                            (action.action, mapping.mapping_kind),
                            (
                                PlanActionKind::Create
                                    | PlanActionKind::Skip
                                    | PlanActionKind::Conflict
                                    | PlanActionKind::Blocked,
                                MappingKind::Create
                            ) | (
                                PlanActionKind::Map
                                    | PlanActionKind::Conflict
                                    | PlanActionKind::Blocked,
                                MappingKind::Existing
                            )
                        )
                    }
                    PlanResourceKind::WorkspaceSetting => matches!(
                        action.action,
                        PlanActionKind::Append
                            | PlanActionKind::Satisfied
                            | PlanActionKind::Skip
                            | PlanActionKind::Conflict
                            | PlanActionKind::Blocked
                    ),
                    PlanResourceKind::PresentationAsset => matches!(
                        (action.action, mapping.mapping_kind),
                        (
                            PlanActionKind::Create
                                | PlanActionKind::Skip
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Create
                        ) | (
                            PlanActionKind::Map
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Existing
                        )
                    ),
                    PlanResourceKind::SampleRecord => {
                        action.action == PlanActionKind::Create
                            && mapping.mapping_kind == MappingKind::Create
                    }
                    PlanResourceKind::Prerequisite => {
                        matches!(action.action, PlanActionKind::Map | PlanActionKind::Blocked)
                    }
                    PlanResourceKind::Context => matches!(
                        (action.action, mapping.mapping_kind),
                        (
                            PlanActionKind::Create
                                | PlanActionKind::Skip
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Create
                        ) | (PlanActionKind::Map, MappingKind::Existing)
                    ),
                    PlanResourceKind::PublicationChannel => matches!(
                        (action.action, mapping.mapping_kind),
                        (
                            PlanActionKind::Create
                                | PlanActionKind::Skip
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Create
                        ) | (
                            PlanActionKind::Satisfied
                                | PlanActionKind::Skip
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Existing
                        )
                    ),
                    PlanResourceKind::Rule
                    | PlanResourceKind::Workflow
                    | PlanResourceKind::SavedSearch => matches!(
                        (action.action, mapping.mapping_kind),
                        (
                            PlanActionKind::Create
                                | PlanActionKind::Skip
                                | PlanActionKind::Conflict
                                | PlanActionKind::Blocked,
                            MappingKind::Create
                        )
                    ),
                };
            if !valid {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "unsupported persisted resource action".into(),
                ));
            }
            if action.resource_kind == PlanResourceKind::PresentationAsset
                && action.action == PlanActionKind::Skip
                && (action.reason_code != "optional_not_selected"
                    || action.normalized_payload.is_some()
                    || action.preconditions != serde_json::json!([]))
            {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "persisted optional presentation asset skip evidence is invalid".into(),
                ));
            }
            if action.resource_kind == PlanResourceKind::PresentationAsset
                && action.action == PlanActionKind::Create
            {
                let payload: PresentationAssetPayload =
                    serde_json::from_value(action.normalized_payload.clone().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "persisted presentation asset payload is missing".into(),
                        )
                    })?)
                    .map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "persisted presentation asset payload is invalid".into(),
                        )
                    })?;
                let staged = sqlx::query_as::<_, (Uuid, String, i64, String, String)>(
                    "SELECT target_id,media_type,byte_size,sha256,state FROM solution_pack_plan_asset_objects WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3",
                )
                .bind(workspace_id)
                .bind(plan_id)
                .bind(&action.logical_key)
                .fetch_optional(&mut **tx)
                .await?
                .ok_or_else(|| RepositoryError::InvalidSolutionPackPlan(
                    "persisted presentation asset staging evidence is missing".into(),
                ))?;
                if staged.0 != mapping.target_id
                    || staged.1 != payload.media_type
                    || staged.2 != payload.byte_size
                    || staged.3 != payload.stored_sha256
                    || !matches!(staged.4.as_str(), "staged" | "claimed")
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted presentation asset staging evidence is inconsistent".into(),
                    ));
                }
            }
            if action.action == PlanActionKind::Map
                && action.resource_kind == PlanResourceKind::PresentationAsset
            {
                if action.reason_code != "exact_asset_match" || action.normalized_payload.is_some()
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted asset map action evidence is invalid".into(),
                    ));
                }
                let preconditions: Vec<ExistingAssetEvidence> =
                    serde::Deserialize::deserialize(&action.preconditions).map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "persisted asset map preconditions are invalid".into(),
                        )
                    })?;
                let snapshot: ExistingAssetEvidence = serde_json::from_value(
                    mapping.snapshot.clone().expect("existing asset snapshot"),
                )
                .expect("existing asset snapshot validated");
                if preconditions.len() != 1
                    || preconditions[0].kind.as_deref() != Some("existing_presentation_asset")
                    || preconditions[0].id != snapshot.id
                    || preconditions[0].purpose != snapshot.purpose
                    || preconditions[0].media_type != snapshot.media_type
                    || preconditions[0].byte_size != snapshot.byte_size
                    || preconditions[0].sha256 != snapshot.sha256
                    || preconditions[0].source_sha256 != snapshot.source_sha256
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted asset map evidence does not match its reviewed snapshot".into(),
                    ));
                }
            }
            if action.action == PlanActionKind::Map
                && action.resource_kind == PlanResourceKind::Blueprint
            {
                if !matches!(
                    action.reason_code.as_str(),
                    "exact_blueprint_match" | "prerequisite_blueprint_match"
                ) || action.normalized_payload.is_some()
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted map action evidence is invalid".into(),
                    ));
                }
                let preconditions: Vec<ExistingBlueprintPrecondition> =
                    serde::Deserialize::deserialize(&action.preconditions).map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "persisted map preconditions are invalid".into(),
                        )
                    })?;
                let snapshot: ExistingBlueprintMappingSnapshot = serde_json::from_value(
                    mapping
                        .snapshot
                        .clone()
                        .expect("existing mapping has snapshot"),
                )
                .expect("existing mapping snapshot was validated");
                if preconditions.len() != 1
                    || preconditions[0].kind != "existing_blueprint"
                    || preconditions[0].id != snapshot.id
                    || preconditions[0].code != snapshot.code
                    || preconditions[0].version != snapshot.version
                    || preconditions[0].definition_hash != snapshot.definition_hash
                    || preconditions[0].canonical_definition_hash
                        != snapshot.canonical_definition_hash
                    || preconditions[0].blueprint_kind != snapshot.kind
                    || preconditions[0].status != snapshot.status
                    || preconditions[0].deleted != snapshot.deleted
                {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted map evidence does not match its reviewed snapshot".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) async fn revalidate_required_extension_requirements(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let requirements = sqlx::query_as::<_, PrivatePlanExtensionRequirement>(
            // An `install` requirement must now be satisfied by its pinned release.
            "SELECT r.logical_key, r.extension_id, r.version_requirement, r.required, r.configuration_template_path, r.configuration_template_sha256, r.status, COALESCE(r.installed_release_id, i.installed_release_id) AS installed_release_id, COALESCE(r.installed_version, i.version) AS installed_version, r.evaluation_template FROM solution_pack_plan_extension_requirements r LEFT JOIN solution_pack_plan_extension_releases i ON i.plan_id=r.plan_id AND i.logical_key=r.logical_key WHERE r.workspace_id=$1 AND r.plan_id=$2 AND r.required ORDER BY r.position",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_all(&mut **tx)
        .await?;
        if requirements.is_empty() {
            return Ok(());
        }
        let extension_ids = requirements
            .iter()
            .map(|requirement| requirement.extension_id.clone())
            .collect::<Vec<_>>();
        let installed_extensions = sqlx::query_as::<_, InstalledExtensionRow>(
            "SELECT i.extension_id, i.installed_release_id, r.version, i.state, i.configuration, r.manifest FROM extension_installations i JOIN installed_extension_releases r ON r.id=i.installed_release_id AND r.workspace_id=i.workspace_id WHERE i.workspace_id=$1 AND i.extension_id = ANY($2) FOR SHARE OF i, r",
        )
        .bind(workspace_id)
        .bind(extension_ids)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(installed_extension_snapshot)
        .collect::<std::collections::BTreeMap<_, _>>();
        for persisted in requirements {
            if !persisted.required
                || !matches!(
                    persisted.status,
                    RequirementStatus::Satisfied | RequirementStatus::Install
                )
            {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "invalid persisted required extension requirement".into(),
                ));
            }
            let configuration_template = match (
                persisted.configuration_template_path,
                persisted.configuration_template_sha256,
            ) {
                (Some(path), Some(sha256)) => Some(
                    crate::solution_packs::SolutionPackConfigurationTemplateRef { path, sha256 },
                ),
                (None, None) => None,
                _ => {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted extension configuration template reference".into(),
                    ));
                }
            };
            let requirement = SolutionPackExtensionRequirement {
                key: persisted.logical_key,
                id: persisted.extension_id,
                version: persisted.version_requirement,
                required: true,
                configuration_template,
            };
            let installed = installed_extensions.get(&requirement.id);
            let evaluated = evaluate_extension_requirement(
                &requirement,
                requirement
                    .configuration_template
                    .as_ref()
                    .map(|_| &persisted.evaluation_template),
                installed,
            );
            if evaluated.status != RequirementStatus::Satisfied
                || installed.map(|value| value.installed_release_id)
                    != persisted.installed_release_id
                || installed.map(|value| value.version.as_str())
                    != persisted.installed_version.as_deref()
            {
                return Err(RepositoryError::SolutionPackPlanStale);
            }
        }
        Ok(())
    }

    pub(super) async fn revalidate_extension_contributions(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        contributions: &[ExtensionContributionSnapshotPayload],
    ) -> Result<(), RepositoryError> {
        if contributions.is_empty() {
            return Ok(());
        }
        let workspace_id = self.workspace_id.0;
        let extension_ids = contributions
            .iter()
            .filter_map(|entry| {
                entry
                    .contribution
                    .split_once(':')
                    .map(|(id, _)| id.to_owned())
            })
            .collect::<Vec<_>>();
        if extension_ids.len() != contributions.len() {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "invalid persisted extension contribution".into(),
            ));
        }
        let installed = sqlx::query_as::<_, InstalledExtensionRow>(
            "SELECT i.extension_id, i.installed_release_id, r.version, i.state, i.configuration, r.manifest FROM extension_installations i JOIN installed_extension_releases r ON r.id=i.installed_release_id AND r.workspace_id=i.workspace_id WHERE i.workspace_id=$1 AND i.extension_id=ANY($2) FOR SHARE OF i, r",
        )
        .bind(workspace_id)
        .bind(&extension_ids)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(installed_extension_snapshot)
        .collect::<std::collections::BTreeMap<_, _>>();
        for entry in contributions {
            let extension_id = entry
                .contribution
                .split_once(':')
                .map(|(id, _)| id)
                .expect("checked contribution key");
            let Some(snapshot) = installed.get(extension_id) else {
                return Err(RepositoryError::SolutionPackPlanStale);
            };
            if snapshot.installed_release_id != entry.installed_release_id
                || snapshot.version != entry.installed_version
                || snapshot.state == ExtensionState::Quarantined
                || !snapshot.policy_compatible
                || snapshot
                    .contributions
                    .get(&entry.contribution)
                    .map(String::as_str)
                    != Some(entry.outlet.as_str())
            {
                return Err(RepositoryError::SolutionPackPlanStale);
            }
        }
        Ok(())
    }

    pub(super) async fn revalidate_application_steps(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        self.revalidate_all_existing_blueprints(tx, application_id)
            .await?;
        let steps = sqlx::query_as::<_, RevalidationStep>(
            "SELECT s.resource_kind,s.target_id,s.target_code,s.state,a.action,a.normalized_payload,a.preconditions FROM solution_pack_application_steps s JOIN solution_pack_plan_actions a ON a.plan_id=s.plan_id AND a.position=s.position WHERE s.workspace_id=$1 AND s.application_id=$2 ORDER BY s.position",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_all(&mut **tx)
        .await?;
        for step in steps {
            if step.action == PlanActionKind::Map
                && step.resource_kind == PlanResourceKind::PresentationAsset
            {
                let expected: Vec<ExistingAssetEvidence> =
                    serde_json::from_value(step.preconditions).map_err(|_| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "invalid existing-asset preconditions".into(),
                        )
                    })?;
                let actual = sqlx::query_as::<_, (String, String, i64, String)>(
                    "SELECT purpose,media_type,byte_size,sha256 FROM presentation_assets WHERE workspace_id=$1 AND id=$2 FOR SHARE",
                )
                .bind(workspace_id)
                .bind(step.target_id)
                .fetch_optional(&mut **tx)
                .await?;
                if expected.len() != 1
                    || expected[0].kind.as_deref() != Some("existing_presentation_asset")
                    || expected[0].id != step.target_id
                    || actual.as_ref().is_none_or(|actual| {
                        actual.0 != expected[0].purpose
                            || actual.1 != expected[0].media_type
                            || actual.2 != expected[0].byte_size
                            || actual.3 != expected[0].sha256
                    })
                {
                    return Err(RepositoryError::SolutionPackPlanStale);
                }
                continue;
            }
            if step.resource_kind == PlanResourceKind::Prerequisite {
                self.revalidate_prerequisite(tx, step.target_id, &step.preconditions)
                    .await?;
                continue;
            }
            if step.resource_kind == PlanResourceKind::Context && step.action == PlanActionKind::Map
            {
                self.revalidate_existing_context(tx, step.target_id, &step.target_code)
                    .await?;
                continue;
            }
            if step.resource_kind == PlanResourceKind::PublicationChannel
                && step.action == PlanActionKind::Satisfied
            {
                self.revalidate_satisfied_channel(
                    tx,
                    step.target_id,
                    step.normalized_payload.as_ref(),
                )
                .await?;
                continue;
            }
            if step.action == PlanActionKind::Map {
                continue;
            }
            if step.resource_kind == PlanResourceKind::WorkspaceSetting {
                if step.target_id != workspace_id {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted workspace setting mapping is invalid".into(),
                    ));
                }
                if step.target_code == "explore_navigation" {
                    let payload = parse_explore_navigation_payload(
                        step.normalized_payload.ok_or_else(|| {
                            RepositoryError::InvalidSolutionPackPlan(
                                "missing workspace setting payload".into(),
                            )
                        })?,
                    )?;
                    let current = self
                        .lock_explore_navigation_in_transaction(tx, workspace_id)
                        .await?;
                    if step.state == SolutionPackStepState::Completed
                        || step.action == PlanActionKind::Satisfied
                    {
                        self.validate_explore_navigation_entries_in_transaction(
                            tx,
                            workspace_id,
                            &payload.entries,
                        )
                        .await
                        .map_err(solution_pack_navigation_error)?;
                    }
                    let all_exact =
                        placements_all_exact(navigation_placements(&current, &payload.entries));
                    let appendable =
                        placements_appendable(navigation_placements(&current, &payload.entries));
                    let valid = if step.state == SolutionPackStepState::Completed
                        || step.action == PlanActionKind::Satisfied
                    {
                        all_exact
                    } else {
                        step.action == PlanActionKind::Append && appendable
                    };
                    if !valid {
                        return Err(RepositoryError::SolutionPackPlanStale);
                    }
                } else if step.target_code == "lexicon" {
                    // Applying lexicon entries never conflicts with workspace
                    // state, so only the persisted payload is checked.
                    parse_lexicon_payload(step.normalized_payload.ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "missing workspace setting payload".into(),
                        )
                    })?)?;
                } else if step.target_code == "extension_layout" {
                    let payload = parse_extension_layout_payload(
                        step.normalized_payload.ok_or_else(|| {
                            RepositoryError::InvalidSolutionPackPlan(
                                "missing workspace setting payload".into(),
                            )
                        })?,
                    )?;
                    self.revalidate_extension_contributions(
                        tx,
                        &extension_layout_snapshots(&payload),
                    )
                    .await?;
                    let current = self
                        .lock_workspace_extension_layout_in_transaction(tx, workspace_id)
                        .await
                        .map_err(solution_pack_layout_error)?;
                    let all_exact =
                        placements_all_exact(extension_layout_placements(&current, &payload));
                    let appendable =
                        placements_appendable(extension_layout_placements(&current, &payload));
                    let valid = if step.state == SolutionPackStepState::Completed
                        || step.action == PlanActionKind::Satisfied
                    {
                        all_exact
                    } else {
                        step.action == PlanActionKind::Append && appendable
                    };
                    if !valid {
                        return Err(RepositoryError::SolutionPackPlanStale);
                    }
                } else {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "persisted workspace setting mapping is invalid".into(),
                    ));
                }
                continue;
            }
            let preconditions: Vec<TargetAbsentPrecondition> =
                serde_json::from_value(step.preconditions).map_err(|_| {
                    RepositoryError::InvalidSolutionPackPlan(
                        "invalid persisted application preconditions".into(),
                    )
                })?;
            if preconditions.len() != 1
                || preconditions[0].kind != "target_absent"
                || preconditions[0].resource_kind != step.resource_kind
                || preconditions[0].code != step.target_code
            {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "persisted application preconditions do not match the step".into(),
                ));
            }
            if step.resource_kind == PlanResourceKind::SampleRecord {
                let exists = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM records WHERE workspace_id=$1 AND id=$2 AND deleted_at IS NULL)",
                )
                .bind(workspace_id)
                .bind(step.target_id)
                .fetch_one(&mut **tx)
                .await?;
                if (step.state == SolutionPackStepState::Completed) != exists {
                    return Err(RepositoryError::SolutionPackPlanStale);
                }
                continue;
            }
            if step.resource_kind == PlanResourceKind::PresentationAsset {
                let exists = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM presentation_assets WHERE workspace_id=$1 AND id=$2)",
                )
                .bind(workspace_id)
                .bind(step.target_id)
                .fetch_one(&mut **tx)
                .await?;
                if (step.state == SolutionPackStepState::Completed) != exists {
                    return Err(RepositoryError::SolutionPackPlanStale);
                }
                continue;
            }
            if matches!(
                step.resource_kind,
                PlanResourceKind::PublicationChannel
                    | PlanResourceKind::Rule
                    | PlanResourceKind::Workflow
                    | PlanResourceKind::SavedSearch
            ) {
                let (exists, code_taken) = self
                    .seed_target_state(tx, step.resource_kind, step.target_id, &step.target_code)
                    .await?;
                let valid = if step.state == SolutionPackStepState::Completed {
                    exists
                } else {
                    !exists && !code_taken
                };
                if !valid {
                    return Err(RepositoryError::SolutionPackPlanStale);
                }
                continue;
            }
            if !matches!(
                step.resource_kind,
                PlanResourceKind::Blueprint | PlanResourceKind::Context
            ) {
                return Err(RepositoryError::InvalidSolutionPackPlan(
                    "unsupported persisted resource kind".into(),
                ));
            }
            let matches =
                super::super::workspace_resource_code_matches(tx, workspace_id, &step.target_code)
                    .await?;
            let valid = if step.state == SolutionPackStepState::Completed {
                matches.as_slice() == [(step.resource_kind.as_str().to_owned(), step.target_id)]
            } else {
                matches.is_empty()
            };
            if !valid {
                return Err(RepositoryError::SolutionPackPlanStale);
            }
        }
        Ok(())
    }

    pub(super) async fn revalidate_existing_blueprint(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        target_id: Uuid,
        target_code: &str,
        target_version: Option<i64>,
        preconditions: Value,
    ) -> Result<Value, RepositoryError> {
        let persisted: Vec<ExistingBlueprintPrecondition> = serde_json::from_value(preconditions)
            .map_err(|_| {
            RepositoryError::InvalidSolutionPackPlan(
                "invalid existing-blueprint preconditions".into(),
            )
        })?;
        if persisted.len() != 1 {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "existing-blueprint step requires one precondition".into(),
            ));
        }
        let expected = &persisted[0];
        if expected.kind != "existing_blueprint"
            || expected.id != target_id
            || expected.code != target_code
            || Some(expected.version) != target_version
            || !matches!(expected.blueprint_kind.as_str(), "record" | "mixin")
            || expected.status != RevisionStatus::Published.as_str()
            || expected.deleted
        {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "existing-blueprint mapping and preconditions do not match".into(),
            ));
        }
        let workspace_id = self.workspace_id.0;
        // Lock every revision for the selected code. Ordinary revision creation
        // locks the latest row, and publication/deletion locks its target row,
        // so none can race this step after the exact evidence is checked.
        let revisions = sqlx::query_as::<
            _,
            (
                Uuid,
                i64,
                String,
                String,
                String,
                Option<DateTime<Utc>>,
                String,
            ),
        >(
            "SELECT id,version,code,kind,status,deleted_at,definition_hash FROM blueprints WHERE workspace_id=$1 AND code=$2 ORDER BY version FOR SHARE",
        )
        .bind(workspace_id)
        .bind(&expected.code)
        .fetch_all(&mut **tx)
        .await?;
        let latest_published_version = revisions
            .iter()
            .filter(|(_, _, _, _, status, deleted_at, _)| {
                status == RevisionStatus::Published.as_str() && deleted_at.is_none()
            })
            .map(|(_, version, _, _, _, _, _)| *version)
            .max();
        let actual = revisions
            .iter()
            .find(|(id, version, _, _, _, _, _)| *id == target_id && *version == expected.version);
        let Some((_, _, code, blueprint_kind, status, deleted_at, definition_hash)) = actual else {
            return Err(RepositoryError::SolutionPackPlanStale);
        };
        if code != &expected.code
            || blueprint_kind != &expected.blueprint_kind
            || status != &expected.status
            || deleted_at.is_some()
            || definition_hash != &expected.definition_hash
            || latest_published_version != Some(expected.version)
        {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        Ok(serde_json::json!({
            "outcome": "reused",
            "id": target_id,
            "code": code,
            "version": expected.version,
            "definition_hash": definition_hash,
            "kind": blueprint_kind,
            "status": status,
        }))
    }

    pub(super) async fn revalidate_all_existing_blueprints(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let rows = sqlx::query_as::<_, (Uuid, String, Option<i64>, Value)>(
            "SELECT s.target_id,s.target_code,s.target_version,a.preconditions FROM solution_pack_application_steps s JOIN solution_pack_plan_actions a ON a.plan_id=s.plan_id AND a.position=s.position WHERE s.workspace_id=$1 AND s.application_id=$2 AND a.action='map' AND s.resource_kind='blueprint' ORDER BY s.target_code,s.target_id",
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_all(&mut **tx)
        .await?;
        for (id, code, version, preconditions) in rows {
            self.revalidate_existing_blueprint(tx, id, &code, version, preconditions)
                .await?;
        }
        Ok(())
    }

    /// A prerequisite application is completed and immutable, but it must
    /// still exist with the reviewed pack identity.
    pub(super) async fn revalidate_prerequisite(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
        preconditions: &Value,
    ) -> Result<Value, RepositoryError> {
        let expected = preconditions
            .as_array()
            .filter(|values| values.len() == 1)
            .and_then(|values| values[0].as_object())
            .filter(|value| {
                value.get("kind").and_then(Value::as_str) == Some("prerequisite_application")
                    && value.get("application_id").and_then(Value::as_str)
                        == Some(application_id.to_string().as_str())
            })
            .ok_or_else(|| {
                RepositoryError::InvalidSolutionPackPlan(
                    "invalid prerequisite preconditions".into(),
                )
            })?;
        let actual = sqlx::query_as::<_, (String, String, String)>(
            "SELECT state,pack_id,pack_version FROM solution_pack_applications WHERE workspace_id=$1 AND id=$2 FOR SHARE",
        )
        .bind(self.workspace_id.0)
        .bind(application_id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((state, pack_id, pack_version)) = actual else {
            return Err(RepositoryError::SolutionPackPlanStale);
        };
        if state != SolutionPackApplicationState::Completed.as_str()
            || expected.get("pack_id").and_then(Value::as_str) != Some(pack_id.as_str())
            || expected.get("pack_version").and_then(Value::as_str) != Some(pack_version.as_str())
        {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        Ok(serde_json::json!({
            "outcome": "reused",
            "application_id": application_id,
            "pack_id": pack_id,
            "pack_version": pack_version,
        }))
    }

    pub(super) async fn revalidate_existing_context(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        context_id: Uuid,
        code: &str,
    ) -> Result<Value, RepositoryError> {
        let current: Option<String> = sqlx::query_scalar(
            "SELECT code FROM attribute_contexts WHERE workspace_id=$1 AND id=$2 FOR SHARE",
        )
        .bind(self.workspace_id.0)
        .bind(context_id)
        .fetch_optional(&mut **tx)
        .await?;
        if current.as_deref() != Some(code) {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        Ok(serde_json::json!({"outcome": "reused", "id": context_id, "code": code}))
    }

    pub(super) async fn revalidate_satisfied_channel(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        context_id: Uuid,
        payload: Option<&Value>,
    ) -> Result<Value, RepositoryError> {
        let payload: PublicationChannelPayload = seed_payload(payload, "publication channel")?;
        if payload.context_id != context_id {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "persisted publication channel mapping does not match its payload".into(),
            ));
        }
        let current = existing_publication_channel(tx, self.workspace_id.0, context_id).await?;
        if !current.is_some_and(|current| current.same_settings(&payload.settings())) {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        let mut result = payload.result();
        result["outcome"] = "satisfied".into();
        Ok(result)
    }
}

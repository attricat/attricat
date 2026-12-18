//! Installing a solution pack into a workspace the operator provisions. It
//! runs the plan and apply steps a workspace administrator would, without
//! choices: the catalog entry gives the prefix, new blueprints are
//! published, and nothing existing is mapped. The writes are audited as the
//! operator's, because the workspace may have no owner yet.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    AppState,
    error::ApiError,
    extractors::{ApiBytes, ApiJson, ApiPath},
    operator::load_workspace,
    solution_pack_catalog::PackNames,
    solution_packs::extension_error,
};
use crate::{
    repository::{
        AttricatRepository, CreateSolutionPackPlanRequest, RepositoryError,
        SolutionPackApplication, SolutionPackPlan,
    },
    solution_pack_extensions::{install_planned_extensions, resolve_official_extensions},
    solution_packs::{BlueprintPublication, RequirementStatus},
};
use attricat_domain::states::{
    SolutionPackApplicationState, SolutionPackStepState, WorkspaceState,
};

#[derive(Serialize)]
pub(super) struct CatalogEntry<'a> {
    id: &'a str,
    version: &'a str,
    names: &'a PackNames,
    sample_data: bool,
    archive_sha256: &'a str,
    /// Packs that must already be applied in the workspace. A workspace takes
    /// one operator install, so a pack that lists any cannot be installed
    /// through this API on its own.
    prerequisites: Vec<CatalogPrerequisite<'a>>,
}

#[derive(Serialize)]
pub(super) struct CatalogPrerequisite<'a> {
    id: &'a str,
    /// The semver range of the prerequisite's applied version.
    version: &'a str,
}

/// The packs this installation can install, by ID.
pub(super) async fn catalog(State(state): State<AppState>) -> Response {
    let packs = state
        .solution_pack_catalog
        .packs()
        .map(|entry| CatalogEntry {
            id: entry.id(),
            version: entry.version(),
            names: &entry.names,
            sample_data: entry.has_sample_data(),
            archive_sha256: entry.pack.archive_sha256(),
            prerequisites: entry
                .pack
                .manifest()
                .prerequisites
                .iter()
                .map(|prerequisite| CatalogPrerequisite {
                    id: &prerequisite.id,
                    version: &prerequisite.version,
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    Json(packs).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InstallRequest {
    pack_id: String,
    /// Required, so that sample data is never chosen by default.
    include_sample_data: bool,
}

/// Plans the pack and starts applying it, or returns the install an earlier
/// identical request started (resuming it when it stopped).
pub(super) async fn create_install(
    State(state): State<AppState>,
    ApiPath(workspace_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<InstallRequest>,
) -> Result<(StatusCode, Json<InstallResponse>), ApiError> {
    match load_workspace(&state, workspace_id).await?.state {
        WorkspaceState::Active => {}
        WorkspaceState::Suspended => return Err(RepositoryError::WorkspaceSuspended.into()),
        WorkspaceState::Deleting => {
            return Err(RepositoryError::WorkspaceDeletionInProgress.into());
        }
    }
    let entry = state
        .solution_pack_catalog
        .get(&input.pack_id)
        .ok_or_else(|| RepositoryError::SolutionPackNotInCatalog {
            pack_id: input.pack_id.clone(),
        })?;
    let repository = state
        .repository
        .for_workspace(workspace_id)
        .as_operator_solution_pack_install(entry.id(), entry.version());
    let lock = repository.lock_operator_solution_pack_installs().await?;

    if let Some(current) = repository.current_solution_pack_application().await? {
        if current.pack_id != entry.id()
            || current.sample_data_selected != input.include_sample_data
        {
            return Err(RepositoryError::SolutionPackInstallConflict {
                install_id: current.id,
                pack_id: current.pack_id,
                include_sample_data: current.sample_data_selected,
            }
            .into());
        }
        lock.release().await?;
        if matches!(
            current.state,
            SolutionPackApplicationState::Running | SolutionPackApplicationState::Failed
        ) {
            spawn_apply(&state, &repository, current.plan_id, current.id);
        }
        return Ok((
            StatusCode::OK,
            Json(load_install(&repository, current.id).await?),
        ));
    }

    let official_extensions = resolve_official_extensions(
        &repository,
        state.official_extension_releases.as_ref(),
        &entry.pack,
    )
    .await
    .map_err(extension_error)?;
    let plan = repository
        .create_solution_pack_plan(
            &entry.pack,
            CreateSolutionPackPlanRequest {
                prefix: &entry.prefix,
                publication: BlueprintPublication::Publish,
                blueprint_mappings: &[],
                asset_mappings: &[],
                context_mappings: &[],
                include_sample_data: input.include_sample_data,
                official_extensions: &official_extensions,
            },
            state.object_store.as_ref(),
        )
        .await?;
    if !plan.ready {
        return Err(blocked(&plan).into());
    }
    // As for a member's apply: extensions first, because the steps may
    // reference their contributions.
    install_planned_extensions(
        &repository,
        state.object_store.clone(),
        state.official_extension_releases.as_ref(),
        plan.id,
    )
    .await
    .map_err(extension_error)?;
    let application_id = repository.start_solution_pack_application(plan.id).await?;
    lock.release().await?;
    spawn_apply(&state, &repository, plan.id, application_id);
    Ok((
        StatusCode::CREATED,
        Json(load_install(&repository, application_id).await?),
    ))
}

pub(super) async fn get_install(
    State(state): State<AppState>,
    ApiPath((workspace_id, install_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Json<InstallResponse>, ApiError> {
    let repository = operator_repository(&state, workspace_id).await?;
    Ok(Json(load_install(&repository, install_id).await?))
}

/// Gives up on an install that cannot finish, so that another can start.
/// What it already wrote stays in the workspace.
pub(super) async fn abandon_install(
    State(state): State<AppState>,
    ApiPath((workspace_id, install_id)): ApiPath<(Uuid, Uuid)>,
    ApiBytes(body): ApiBytes,
) -> Result<Json<InstallResponse>, ApiError> {
    if !body.is_empty() {
        return Err(ApiError::invalid_input(
            "solution-pack install abandonment body must be empty".into(),
        ));
    }
    let repository = operator_repository(&state, workspace_id).await?;
    let application = repository
        .get_solution_pack_application(install_id)
        .await?
        .ok_or_else(|| ApiError::not_found("solution-pack install"))?;
    let repository = repository
        .as_operator_solution_pack_install(&application.pack_id, &application.pack_version);
    let abandoned = repository
        .abandon_solution_pack_application(install_id)
        .await?;
    Ok(Json(InstallResponse::from(abandoned)))
}

/// A repository for a workspace that exists and is not being deleted.
async fn operator_repository(
    state: &AppState,
    workspace_id: Uuid,
) -> Result<AttricatRepository, ApiError> {
    if load_workspace(state, workspace_id).await?.state == WorkspaceState::Deleting {
        return Err(RepositoryError::WorkspaceDeletionInProgress.into());
    }
    Ok(state.repository.for_workspace(workspace_id))
}

/// Applies the remaining steps after the response, unless this process is
/// already applying them. Each step commits on its own, so a stop at any
/// point, a restart included, loses nothing, and a repeated install request
/// continues from there.
fn spawn_apply(
    state: &AppState,
    repository: &AttricatRepository,
    plan_id: Uuid,
    application_id: Uuid,
) {
    let Some(applying) = state.solution_pack_catalog.begin_applying(application_id) else {
        return;
    };
    let repository = repository.clone();
    let object_store = state.object_store.clone();
    tokio::spawn(async move {
        let _applying = applying;
        if let Err(error) = repository
            .apply_solution_pack_plan(plan_id, object_store.as_ref())
            .await
        {
            tracing::warn!(
                workspace_id = %repository.workspace_id(),
                %application_id,
                %error,
                "operator solution-pack install stopped"
            );
        }
    });
}

async fn load_install(
    repository: &AttricatRepository,
    install_id: Uuid,
) -> Result<InstallResponse, ApiError> {
    repository
        .get_solution_pack_application(install_id)
        .await?
        .map(InstallResponse::from)
        .ok_or_else(|| ApiError::not_found("solution-pack install"))
}

/// The plan's conflicts and blocked extension requirements.
fn blocked(plan: &SolutionPackPlan) -> RepositoryError {
    let extension_requirements = plan
        .extension_requirements
        .iter()
        .filter(|requirement| requirement.status == RequirementStatus::Blocked)
        .map(|requirement| {
            json!({
                "logical_key": requirement.logical_key,
                "extension_id": requirement.extension_id,
                "reason_code": requirement.reason_code,
            })
        })
        .collect::<Vec<_>>();
    RepositoryError::SolutionPackInstallBlocked {
        plan_id: plan.id,
        findings: Box::new(json!({
            "conflicts": plan.conflicts,
            "extension_requirements": extension_requirements,
        })),
    }
}

/// An install's progress, for a control plane that polls it.
#[derive(Serialize)]
pub(super) struct InstallResponse {
    /// The ID of the workspace's solution-pack application.
    id: Uuid,
    plan_id: Uuid,
    pack_id: String,
    pack_version: String,
    include_sample_data: bool,
    state: SolutionPackApplicationState,
    steps: StepCounts,
    /// The steps that failed, with their diagnostics.
    errors: Vec<StepError>,
    diagnostic_code: Option<String>,
    diagnostic_message: Option<String>,
    started_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    completed_at: Option<DateTime<Utc>>,
}

#[derive(Default, Serialize)]
struct StepCounts {
    total: usize,
    completed: usize,
    failed: usize,
    pending: usize,
}

#[derive(Serialize)]
struct StepError {
    logical_key: String,
    resource_kind: String,
    diagnostic_code: Option<String>,
    diagnostic_message: Option<String>,
}

impl From<SolutionPackApplication> for InstallResponse {
    fn from(application: SolutionPackApplication) -> Self {
        let mut steps = StepCounts {
            total: application.steps.len(),
            ..StepCounts::default()
        };
        let mut errors = Vec::new();
        for step in application.steps {
            match step.state {
                SolutionPackStepState::Completed => steps.completed += 1,
                SolutionPackStepState::Pending => steps.pending += 1,
                SolutionPackStepState::Failed => {
                    steps.failed += 1;
                    errors.push(StepError {
                        logical_key: step.logical_key,
                        resource_kind: step.resource_kind.as_str().to_owned(),
                        diagnostic_code: step.diagnostic_code,
                        diagnostic_message: step.diagnostic_message,
                    });
                }
            }
        }
        Self {
            id: application.id,
            plan_id: application.plan_id,
            pack_id: application.pack_id,
            pack_version: application.pack_version,
            // Only a sample-selected application gets a resumability deadline.
            include_sample_data: application.resumable_until.is_some(),
            state: application.state,
            steps,
            errors,
            diagnostic_code: application.diagnostic_code,
            diagnostic_message: application.diagnostic_message,
            started_at: application.started_at,
            updated_at: application.updated_at,
            completed_at: application.completed_at,
        }
    }
}

//! The solution-pack catalogue, and installing from it.

use crate::http::lists::{List, Page, full_offset_page};
use crate::http::openapi::FileResponse;
use crate::http::openapi::{Accepted, Created};
use std::collections::BTreeMap;

use axum::{Json, extract::State};
use serde::Deserialize;
use uuid::Uuid;

use super::{
    AppState,
    auth::ScopedRepository,
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::{
    repository::{SolutionPackInstall, SolutionPackUndoPreview},
    solution_pack_installs::{
        ReviewSolutionPackInstall, SolutionPackCatalogEntry, SolutionPackSources,
        review_solution_pack_install, solution_pack_catalog, solution_pack_icon,
    },
};

fn sources(state: &AppState) -> SolutionPackSources {
    SolutionPackSources {
        packs: state.solution_pack_releases.clone(),
        extensions: state.official_extension_releases.clone(),
        object_store: state.object_store.clone(),
    }
}

pub(super) async fn catalog(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<SolutionPackCatalogEntry>, ApiError> {
    Ok(List(
        solution_pack_catalog(&repository, &sources(&state)).await?,
    ))
}

/// The icon a listed pack names, from the pack's repository.
pub(super) async fn catalog_icon(
    State(state): State<AppState>,
    ApiPath(pack_id): ApiPath<String>,
) -> Result<FileResponse, ApiError> {
    let icon = solution_pack_icon(&sources(&state), &pack_id)
        .await?
        .ok_or_else(|| ApiError::not_found("solution-pack icon"))?;
    Ok(FileResponse(super::extension_registries::icon_response(
        icon,
    )))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateInstallRequest {
    pack_id: String,
    /// Prefixes by pack ID, for the pack or a prerequisite.
    #[serde(default)]
    prefixes: BTreeMap<String, String>,
    #[serde(default)]
    include_sample_data: bool,
}

/// Plans an install for review. Nothing in the catalog changes until it is
/// started.
pub(super) async fn create(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(input): ApiJson<CreateInstallRequest>,
) -> Result<Created<SolutionPackInstall>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    let install = review_solution_pack_install(
        &repository,
        &sources(&state),
        &ReviewSolutionPackInstall {
            pack_id: input.pack_id,
            prefixes: input.prefixes,
            include_sample_data: input.include_sample_data,
        },
    )
    .await?;
    Ok(Created(install))
}

/// Starts a reviewed install, or a failed one again, in the background.
pub(super) async fn start(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(install_id): ApiPath<Uuid>,
) -> Result<Accepted<SolutionPackInstall>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    Ok(Accepted(
        repository.start_solution_pack_install(install_id).await?,
    ))
}

pub(super) async fn get(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(install_id): ApiPath<Uuid>,
) -> Result<Json<SolutionPackInstall>, ApiError> {
    repository
        .get_solution_pack_install(install_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("solution-pack install"))
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<super::solution_packs::ListApplicationsQuery>,
) -> Result<Json<Page<SolutionPackInstall>>, ApiError> {
    let bounds = query.bounds()?;
    Ok(Json(full_offset_page(
        repository
            .list_solution_pack_installs(bounds.0, bounds.1)
            .await?,
        bounds,
    )))
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct UndoPreviewQuery {
    /// Also cover the packs installed along with this one.
    #[serde(default)]
    include_prerequisites: bool,
}

/// What undoing an applied pack would remove, and what stands in the way.
pub(super) async fn preview_undo(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<UndoPreviewQuery>,
) -> Result<Json<SolutionPackUndoPreview>, ApiError> {
    Ok(Json(
        repository
            .preview_solution_pack_undo(application_id, query.include_prerequisites)
            .await?,
    ))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UndoRequest {
    #[serde(default)]
    include_prerequisites: bool,
    /// The preview being confirmed.
    fingerprint: String,
}

pub(super) async fn undo(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(application_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UndoRequest>,
) -> Result<Json<SolutionPackUndoPreview>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    Ok(Json(
        repository
            .undo_solution_pack(
                application_id,
                input.include_prerequisites,
                &input.fingerprint,
            )
            .await?,
    ))
}

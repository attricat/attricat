//! Returns the active workspace's catalog to that of a new workspace so a
//! solution pack can be applied again. Owner only (`workspace.manage`), and
//! only while the server runs in setup mode; a dry run is always allowed.

use axum::{Json, extract::State};
use serde::Deserialize;

use super::{
    AppState,
    auth::{AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::ApiJson,
};
use crate::repository::CatalogResetSummary;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CatalogResetRequest {
    /// Report what a reset would delete without changing anything.
    #[serde(default)]
    dry_run: bool,
    /// The workspace's login identifier; required unless `dry_run`.
    confirm: Option<String>,
}

pub(super) async fn reset(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ApiJson(request): ApiJson<CatalogResetRequest>,
) -> Result<Json<CatalogResetSummary>, ApiError> {
    if !request.dry_run && !state.setup_mode {
        return Err(ApiError::setup_mode_required());
    }
    Ok(Json(
        repository
            .reset_catalog(actor, request.confirm.as_deref(), request.dry_run)
            .await?,
    ))
}

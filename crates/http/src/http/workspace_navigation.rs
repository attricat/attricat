use crate::http::lists::List;
use axum::Json;
use axum::response::NoContent;

use super::{
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::ApiJson,
};
use crate::repository::{ConfiguredExploreNavigation, ExploreNavigationItem};

pub(super) async fn configured(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<ConfiguredExploreNavigation>, ApiError> {
    Ok(Json(
        repository
            .configured_explore_navigation(actor, workspace)
            .await?,
    ))
}

pub(super) async fn sidebar(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<List<ExploreNavigationItem>, ApiError> {
    Ok(List(
        repository.list_explore_navigation(actor, workspace).await?,
    ))
}

pub(super) async fn update(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiJson(input): ApiJson<ConfiguredExploreNavigation>,
) -> Result<NoContent, ApiError> {
    repository
        .update_explore_navigation(actor, workspace, &input)
        .await?;
    Ok(NoContent)
}

use crate::http::lists::List;
use crate::http::openapi::Created;
use axum::Json;
use axum::response::NoContent;
use serde::Deserialize;
use uuid::Uuid;

use super::{
    auth::ScopedRepository,
    error::ApiError,
    extractors::{ApiJson, ApiPath},
};
use crate::repository::{DirectoryUserProfile, Team, WorkspaceDirectory};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateTeamRequest {
    code: String,
    name: String,
    #[serde(default)]
    member_user_ids: Vec<Uuid>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateTeamRequest {
    name: Option<String>,
    member_user_ids: Option<Vec<Uuid>>,
}

pub(super) async fn directory(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<WorkspaceDirectory>, ApiError> {
    Ok(Json(repository.workspace_directory().await?))
}

pub(super) async fn directory_user(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(user_id): ApiPath<Uuid>,
) -> Result<Json<DirectoryUserProfile>, ApiError> {
    Ok(Json(repository.directory_user_profile(user_id).await?))
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<Team>, ApiError> {
    Ok(List(repository.list_teams().await?))
}

pub(super) async fn create(
    ScopedRepository(repository): ScopedRepository,
    ApiJson(input): ApiJson<CreateTeamRequest>,
) -> Result<Created<Team>, ApiError> {
    let team = repository
        .create_team(&input.code, &input.name, &input.member_user_ids)
        .await?;
    Ok(Created(team))
}

pub(super) async fn update(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateTeamRequest>,
) -> Result<Json<Team>, ApiError> {
    Ok(Json(
        repository
            .update_team(id, input.name.as_deref(), input.member_user_ids.as_deref())
            .await?,
    ))
}

pub(super) async fn delete(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    repository.delete_team(id).await?;
    Ok(NoContent)
}

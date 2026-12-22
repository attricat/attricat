use crate::http::openapi::Created;
use axum::Json;
use axum::response::NoContent;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    auth::{ActiveWorkspace, AuthenticatedPrincipal},
    error::ApiError,
    extractors::{ApiJson, ApiPath},
};
use crate::repository::{PermissionInfo, WorkspaceGrantTarget, WorkspaceRole};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RoleInput {
    code: String,
    permissions: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DuplicateRoleInput {
    code: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RetireRoleInput {
    replacement_role_id: Option<Uuid>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct CreatedRole {
    id: Uuid,
}

pub(super) async fn list(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<Vec<WorkspaceRole>>, ApiError> {
    Ok(Json(
        repository.list_workspace_roles(actor, workspace).await?,
    ))
}

pub(super) async fn list_assignable_roles(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<Vec<WorkspaceRole>>, ApiError> {
    Ok(Json(
        repository
            .list_workspace_assignable_roles(actor, workspace)
            .await?,
    ))
}

pub(super) async fn list_permissions(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<Vec<PermissionInfo>>, ApiError> {
    Ok(Json(
        repository
            .list_workspace_permissions(actor, workspace)
            .await?,
    ))
}

pub(super) async fn list_token_permissions(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
) -> Result<Json<Vec<PermissionInfo>>, ApiError> {
    Ok(Json(
        repository
            .list_workspace_token_permissions(actor, workspace)
            .await?,
    ))
}

pub(super) async fn list_grant_targets(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath(scope_type): ApiPath<String>,
) -> Result<Json<Vec<WorkspaceGrantTarget>>, ApiError> {
    Ok(Json(
        repository
            .list_workspace_grant_targets(actor, workspace, &scope_type)
            .await?,
    ))
}

pub(super) async fn create(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiJson(input): ApiJson<RoleInput>,
) -> Result<Created<CreatedRole>, ApiError> {
    let id = repository
        .create_workspace_role(actor, workspace, &input.code, &input.permissions)
        .await?;
    Ok(Created(CreatedRole { id }))
}

pub(super) async fn update(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath(role_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<RoleInput>,
) -> Result<NoContent, ApiError> {
    repository
        .update_workspace_role(actor, workspace, role_id, &input.code, &input.permissions)
        .await?;
    Ok(NoContent)
}

pub(super) async fn duplicate(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath(role_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<DuplicateRoleInput>,
) -> Result<Created<CreatedRole>, ApiError> {
    let id = repository
        .duplicate_workspace_role(actor, workspace, role_id, &input.code)
        .await?;
    Ok(Created(CreatedRole { id }))
}

pub(super) async fn retire(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath(role_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<RetireRoleInput>,
) -> Result<NoContent, ApiError> {
    repository
        .retire_workspace_role(actor, workspace, role_id, input.replacement_role_id)
        .await?;
    Ok(NoContent)
}

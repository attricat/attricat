//! Full workspace exports: owners start and download them for their own
//! workspace (`workspace.manage`); the operator does the same for any
//! workspace, including a suspended one, through `/operator/workspaces`.

use crate::http::lists::List;
use crate::http::openapi::ACCEPTED;
use crate::http::openapi::FileResponse;
use crate::http::openapi::JsonResponse;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use super::{
    AppState,
    auth::{AuthenticatedPrincipal, ScopedRepository},
    conditional,
    error::ApiError,
    extractors::ApiPath,
    files::{StoredObject, stream_object},
};
use crate::repository::{
    AttricatRepository, RepositoryError, WORKSPACE_EXPORT_MEDIA_TYPE, WorkspaceExport,
};

pub(super) async fn start(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
) -> Result<JsonResponse<WorkspaceExport, ACCEPTED>, ApiError> {
    Ok(JsonResponse::new(started(
        repository.start_workspace_export(Some(actor)).await?,
    )))
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<WorkspaceExport>, ApiError> {
    Ok(List(repository.list_workspace_exports().await?))
}

pub(super) async fn get(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(export_id): ApiPath<Uuid>,
) -> Result<Json<WorkspaceExport>, ApiError> {
    found(&repository, export_id).await
}

pub(super) async fn download(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(export_id): ApiPath<Uuid>,
    headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    serve(&state, &repository, export_id, false, &headers)
        .await
        .map(FileResponse)
}

/// `202 Accepted` for a new export; `200 OK` with the one already running.
pub(super) fn started((export, created): (WorkspaceExport, bool)) -> Response {
    let status = if created {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    (status, Json(export)).into_response()
}

pub(super) async fn found(
    repository: &AttricatRepository,
    export_id: Uuid,
) -> Result<Json<WorkspaceExport>, ApiError> {
    Ok(Json(
        repository
            .workspace_export(export_id)
            .await?
            .ok_or(RepositoryError::NotFound("workspace export"))?,
    ))
}

/// Streams a finished archive; `Range` requests resume a broken download.
pub(super) async fn serve(
    state: &AppState,
    repository: &AttricatRepository,
    export_id: Uuid,
    operator: bool,
    headers: &HeaderMap,
) -> Result<Response, ApiError> {
    let archive = repository
        .download_workspace_export(export_id, operator)
        .await?;
    stream_object(
        state,
        StoredObject {
            object_key: &archive.object_key,
            byte_size: archive.byte_size,
            media_type: WORKSPACE_EXPORT_MEDIA_TYPE,
            file_name: &archive.file_name,
            etag: None,
            cache_control: conditional::NO_STORE,
        },
        headers,
    )
    .await
}

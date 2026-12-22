use crate::http::openapi::FileResponse;
use crate::http::openapi::JsonResponse;
use axum::response::IntoResponse as _;
use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    AppState,
    auth::ScopedRepository,
    conditional,
    error::ApiError,
    extractors::{ApiPath, ApiQuery},
    pagination::page_bounds,
};
use crate::{
    repository::{MAX_PRESENTATION_ASSET_PAGE_SIZE, PresentationAsset},
    storage::{ObjectStoreError, get_object_for_integrity},
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ListQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

const DEFAULT_PAGE_SIZE: i64 = 25;

fn private_cache_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(super::conditional::NO_STORE),
    );
    headers
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<JsonResponse<Vec<PresentationAsset>>, ApiError> {
    let (limit, offset) = page_bounds(
        query.limit,
        query.offset,
        DEFAULT_PAGE_SIZE,
        MAX_PRESENTATION_ASSET_PAGE_SIZE,
    )?;
    Ok(JsonResponse::new(
        (
            private_cache_headers(),
            Json(repository.list_presentation_assets(limit, offset).await?),
        )
            .into_response(),
    ))
}

pub(super) async fn get(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<JsonResponse<PresentationAsset>, ApiError> {
    Ok(JsonResponse::new(
        (
            private_cache_headers(),
            Json(repository.get_presentation_asset(id).await?),
        )
            .into_response(),
    ))
}

pub(super) async fn content(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    request_headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    let asset = repository.get_presentation_asset(id).await?;
    // Assets are insert-only, so the digest identifies this URL's content.
    let etag = conditional::entity_tag(&asset.sha256)
        .ok_or_else(|| ApiError::internal("stored presentation asset digest is invalid"))?;
    if conditional::not_modified(&request_headers, &etag) {
        return Ok(FileResponse(conditional::not_modified_response(
            etag,
            conditional::IMMUTABLE,
        )));
    }
    let expected_size = usize::try_from(asset.byte_size)
        .map_err(|_| ApiError::internal("presentation asset size is invalid"))?;
    let object = get_object_for_integrity(
        state.object_store.as_ref(),
        &asset.object_key,
        expected_size,
    )
    .await
    .map_err(|error| match error {
        ObjectStoreError::Unavailable
        | ObjectStoreError::TimedOut(_)
        | ObjectStoreError::Operation(_) => ApiError::storage_unavailable(),
        ObjectStoreError::NotFound => {
            ApiError::internal("presentation asset object integrity failed")
        }
    })?;
    if object.bytes.len() as i64 != asset.byte_size || hex_sha256(&object.bytes) != asset.sha256 {
        return Err(ApiError::internal(
            "presentation asset object integrity failed",
        ));
    }
    let mut response = Response::new(Body::from(object.bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&asset.media_type)
            .map_err(|_| ApiError::internal("stored presentation asset media type is invalid"))?,
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(asset.byte_size));
    headers.insert(header::ETAG, etag);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(conditional::IMMUTABLE),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'"),
    );
    Ok(FileResponse(response))
}

fn hex_sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

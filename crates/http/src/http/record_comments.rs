use super::{
    auth::{AuthenticatedPrincipal, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::http::lists::{Page, PageQuery};
use crate::http::openapi::Created;
use crate::repository::{COMMENT_PAGE_SIZE, RecordComment};
use axum::Json;
use axum::response::NoContent;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct CommentCount {
    count: i64,
}

/// The comment a request created.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct CreatedComment {
    id: Uuid,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateComment {
    body: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateComment {
    body: String,
    revision: i64,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct DeleteCommentQuery {
    revision: i64,
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<RecordComment>>, ApiError> {
    let items = repository
        .list_record_comments(record, query.before()?)
        .await?;
    Ok(Json(Page::from_rows(
        items,
        COMMENT_PAGE_SIZE as usize,
        |comment| (comment.created_at, comment.id),
    )))
}

pub(super) async fn count(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record): ApiPath<Uuid>,
) -> Result<Json<CommentCount>, ApiError> {
    let count = repository.count_record_comments(record).await?;
    Ok(Json(CommentCount { count }))
}

pub(super) async fn create(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ApiPath(record): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateComment>,
) -> Result<Created<CreatedComment>, ApiError> {
    let id = repository
        .create_record_comment(record, actor, &input.body)
        .await?;
    Ok(Created(CreatedComment { id }))
}

pub(super) async fn update(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ApiPath((record, comment)): ApiPath<(Uuid, Uuid)>,
    ApiJson(input): ApiJson<UpdateComment>,
) -> Result<NoContent, ApiError> {
    repository
        .update_record_comment(record, comment, actor, input.revision, &input.body)
        .await?;
    Ok(NoContent)
}

pub(super) async fn delete(
    ScopedRepository(repository): ScopedRepository,
    AuthenticatedPrincipal(actor, _): AuthenticatedPrincipal,
    ApiPath((record, comment)): ApiPath<(Uuid, Uuid)>,
    ApiQuery(query): ApiQuery<DeleteCommentQuery>,
) -> Result<NoContent, ApiError> {
    repository
        .delete_record_comment(record, comment, actor, query.revision)
        .await?;
    Ok(NoContent)
}

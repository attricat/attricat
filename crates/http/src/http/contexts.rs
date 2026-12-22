use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal},
    data_health::invalidate_data_health,
    error::ApiError,
    extractors::{ApiJson, ApiPath},
};
use crate::http::lists::List;
use crate::http::openapi::Created;
use crate::{
    attricat_service::AttricatMutationService,
    model::{
        AttributeContext, CreateAttributeContext, PublicationChannel, UpdateAttributeContext,
        UpdatePublicationChannel,
    },
};
use axum::response::NoContent;
use axum::{Json, extract::State};
use uuid::Uuid;
pub(super) async fn create_context(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateAttributeContext>,
) -> Result<Created<AttributeContext>, ApiError> {
    let context = AttricatMutationService::new(&repository)
        .create_context(input)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Created(context))
}
pub(super) async fn list_contexts(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<List<AttributeContext>, ApiError> {
    Ok(List(
        repository
            .list_authorized_contexts(user_id, workspace_id)
            .await?,
    ))
}
pub(super) async fn list_publication_channels(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
) -> Result<List<PublicationChannel>, ApiError> {
    Ok(List(repository.list_publication_channels().await?))
}
pub(super) async fn set_publication_channel(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(context_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdatePublicationChannel>,
) -> Result<Json<PublicationChannel>, ApiError> {
    Ok(Json(
        repository
            .update_publication_channel(context_id, input)
            .await?,
    ))
}
pub(super) async fn get_context(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(code): ApiPath<String>,
) -> Result<Json<AttributeContext>, ApiError> {
    repository
        .get_context_by_code(&code)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("context"))
}
pub(super) async fn update_context(
    State(state): State<AppState>,
    principal: super::auth::AuthenticatedPrincipal,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateAttributeContext>,
) -> Result<Json<AttributeContext>, ApiError> {
    let repository = repository.with_authorization_actor(principal.actor());
    let context = AttricatMutationService::new(&repository)
        .update_context(id, input)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(context))
}
pub(super) async fn delete_context(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    AttricatMutationService::new(&repository)
        .delete_context(id)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(NoContent)
}

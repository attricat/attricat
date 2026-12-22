use super::{
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::http::lists::{Items, List};
use crate::http::openapi::Created;
use crate::{
    attricat_service::AttricatMutationService,
    model::{
        AttachReusableAttribute, CreateReusableAttribute, CreateReusableAttributeGroup,
        RecordReusableAttribute, ReusableAttribute, ReusableAttributeGroup,
        UpdateReusableAttributeGroup,
    },
};
use axum::Json;
use axum::response::NoContent;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReusableAttributeQuery {
    #[serde(default)]
    include_drafts: bool,
}

pub(super) async fn list(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiQuery(query): ApiQuery<ReusableAttributeQuery>,
) -> Result<List<ReusableAttribute>, ApiError> {
    Ok(List(
        repository
            .list_reusable_attributes(query.include_drafts)
            .await?,
    ))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct BlueprintFilterFieldsQuery {
    blueprint: String,
}

/// Lists the reusable attributes the Explorer offers as filters on a
/// blueprint's current-version records.
pub(super) async fn list_blueprint_filter_fields(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiQuery(query): ApiQuery<BlueprintFilterFieldsQuery>,
) -> Result<List<ReusableAttribute>, ApiError> {
    let blueprint = repository
        .get_blueprint_by_code(&query.blueprint)
        .await?
        .ok_or_else(|| ApiError::not_found("blueprint"))?;
    Ok(List(
        repository
            .facetable_reusable_attributes_for_blueprint(
                blueprint.blueprint.id,
                blueprint.blueprint.version,
            )
            .await?,
    ))
}

pub(super) async fn create(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateReusableAttribute>,
) -> Result<Created<ReusableAttribute>, ApiError> {
    Ok(Created(
        AttricatMutationService::new(&repository)
            .create_reusable_attribute(input)
            .await?,
    ))
}

/// Checks a first reusable attribute definition without storing it.
pub(super) async fn validate(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateReusableAttribute>,
) -> Result<Json<ReusableAttribute>, ApiError> {
    Ok(Json(
        repository.validate_reusable_attribute(None, input).await?,
    ))
}

/// Checks the next revision of a reusable attribute without storing it.
pub(super) async fn validate_revision(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(definition_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateReusableAttribute>,
) -> Result<Json<ReusableAttribute>, ApiError> {
    Ok(Json(
        repository
            .validate_reusable_attribute(Some(definition_id), input)
            .await?,
    ))
}

pub(super) async fn create_revision(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(definition_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateReusableAttribute>,
) -> Result<Created<ReusableAttribute>, ApiError> {
    Ok(Created(
        AttricatMutationService::new(&repository)
            .create_reusable_attribute_revision(definition_id, input)
            .await?,
    ))
}

pub(super) async fn publish_revision(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(revision_id): ApiPath<Uuid>,
) -> Result<Json<ReusableAttribute>, ApiError> {
    Ok(Json(
        AttricatMutationService::new(&repository)
            .publish_reusable_attribute_revision(revision_id)
            .await?,
    ))
}

pub(super) async fn list_groups(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
) -> Result<List<ReusableAttributeGroup>, ApiError> {
    Ok(List(repository.list_reusable_attribute_groups().await?))
}

pub(super) async fn create_group(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateReusableAttributeGroup>,
) -> Result<Created<ReusableAttributeGroup>, ApiError> {
    Ok(Created(
        AttricatMutationService::new(&repository)
            .create_reusable_attribute_group(input)
            .await?,
    ))
}

pub(super) async fn update_group(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(group_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateReusableAttributeGroup>,
) -> Result<Json<ReusableAttributeGroup>, ApiError> {
    Ok(Json(
        AttricatMutationService::new(&repository)
            .update_reusable_attribute_group(group_id, input)
            .await?,
    ))
}

pub(super) async fn delete_group(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(group_id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    AttricatMutationService::new(&repository)
        .delete_reusable_attribute_group(group_id)
        .await?;
    Ok(NoContent)
}

pub(super) async fn attach(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<AttachReusableAttribute>,
) -> Result<Created<RecordReusableAttribute>, ApiError> {
    Ok(Created(
        AttricatMutationService::new(&repository)
            .attach_reusable_attribute(record_id, input)
            .await?,
    ))
}

pub(super) async fn attach_group(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((record_id, group_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Created<Items<RecordReusableAttribute>>, ApiError> {
    Ok(Created(Items {
        items: AttricatMutationService::new(&repository)
            .attach_reusable_attribute_group(record_id, group_id)
            .await?,
    }))
}

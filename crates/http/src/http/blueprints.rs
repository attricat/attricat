use super::{
    AppState,
    data_health::invalidate_data_health,
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::{
    attricat_service::AttricatMutationService,
    model::{
        AdvanceGeneratedSequence, Blueprint, BlueprintListing, BlueprintMigrationBatch,
        BlueprintMigrationBatchStatus, BlueprintMigrationImpact, BlueprintRecordPublicationSummary,
        BlueprintWithAttributes, CreateBlueprint, GeneratedSequence, GeneratedSequenceAdvance,
        PublicationContextRequest, PublishedBlueprint, StartBlueprintMigrationBatchRequest,
    },
};
use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BlueprintQuery {
    #[serde(default)]
    include_drafts: bool,
    /// Archived blueprints take no new records, so they are left out unless
    /// asked for.
    #[serde(default)]
    include_archived: bool,
}
pub(super) async fn create_blueprint(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateBlueprint>,
) -> Result<(StatusCode, Json<BlueprintWithAttributes>), ApiError> {
    let blueprint = AttricatMutationService::new(&repository)
        .create_blueprint(input)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok((StatusCode::CREATED, Json(blueprint)))
}
/// Checks a first blueprint definition without storing it.
pub(super) async fn validate_blueprint(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiJson(input): ApiJson<CreateBlueprint>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    Ok(Json(repository.validate_blueprint(None, input).await?))
}
/// Checks the next revision of a blueprint without storing it.
pub(super) async fn validate_blueprint_revision(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateBlueprint>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    Ok(Json(
        repository
            .validate_blueprint(Some(blueprint_id), input)
            .await?,
    ))
}
pub(super) async fn list_record_blueprints(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiQuery(query): ApiQuery<BlueprintQuery>,
) -> Result<Json<Vec<BlueprintListing>>, ApiError> {
    Ok(Json(
        repository
            .list_record_blueprint_listings(query.include_drafts, query.include_archived)
            .await?,
    ))
}
pub(super) async fn list_blueprints(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
) -> Result<Json<Vec<BlueprintListing>>, ApiError> {
    Ok(Json(repository.list_blueprint_listings().await?))
}
pub(super) async fn archive_blueprint(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<BlueprintListing>, ApiError> {
    let blueprint = AttricatMutationService::new(&repository)
        .archive_blueprint(blueprint_id)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(blueprint))
}
pub(super) async fn restore_blueprint(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<BlueprintListing>, ApiError> {
    let blueprint = AttricatMutationService::new(&repository)
        .restore_blueprint(blueprint_id)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(blueprint))
}
pub(super) async fn create_blueprint_revision(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<CreateBlueprint>,
) -> Result<(StatusCode, Json<BlueprintWithAttributes>), ApiError> {
    let blueprint = AttricatMutationService::new(&repository)
        .create_blueprint_revision(blueprint_id, input)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok((StatusCode::CREATED, Json(blueprint)))
}
pub(super) async fn list_blueprint_revisions(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<Vec<Blueprint>>, ApiError> {
    Ok(Json(
        repository.list_blueprint_revisions(blueprint_id).await?,
    ))
}
pub(super) async fn get_blueprint(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    repository
        .get_current_blueprint(blueprint_id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("blueprint"))
}
pub(super) async fn get_blueprint_revision(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    repository
        .get_blueprint_revision(blueprint_id, version)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("blueprint version"))
}
pub(super) async fn list_blueprint_migration_batches(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<Vec<BlueprintMigrationBatchStatus>>, ApiError> {
    Ok(Json(
        repository
            .list_blueprint_migration_batches(blueprint_id)
            .await?,
    ))
}

pub(super) async fn safe_blueprint_migration_impact(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<BlueprintMigrationImpact>, ApiError> {
    Ok(Json(
        repository
            .safe_blueprint_migration_impact(blueprint_id, version)
            .await?,
    ))
}

pub(super) async fn start_safe_blueprint_migration_batch(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
    input: Option<ApiJson<StartBlueprintMigrationBatchRequest>>,
) -> Result<(StatusCode, Json<BlueprintMigrationBatch>), ApiError> {
    let batch = repository
        .start_safe_blueprint_migration_batch_with_removal_disposition(
            blueprint_id,
            version,
            input
                .as_ref()
                .and_then(|ApiJson(input)| input.removal_disposition.as_deref()),
        )
        .await?;
    invalidate_data_health(&state, &repository);
    Ok((StatusCode::ACCEPTED, Json(batch)))
}

pub(super) async fn publish_blueprint_revision(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<PublishedBlueprint>, ApiError> {
    let blueprint = AttricatMutationService::new(&repository)
        .publish_blueprint_revision(blueprint_id, version)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(blueprint))
}
pub(super) async fn publish_blueprint_records(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
    ApiJson(input): ApiJson<PublicationContextRequest>,
) -> Result<Json<BlueprintRecordPublicationSummary>, ApiError> {
    let summary = AttricatMutationService::new(&repository)
        .publish_blueprint_records(blueprint_id, version, Some(input.context_id))
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(summary))
}

pub(super) async fn publish_blueprint_records_all_channels(
    State(state): State<AppState>,
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, version)): ApiPath<(Uuid, i64)>,
) -> Result<Json<BlueprintRecordPublicationSummary>, ApiError> {
    let summary = AttricatMutationService::new(&repository)
        .publish_blueprint_records(blueprint_id, version, None)
        .await?;
    invalidate_data_health(&state, &repository);
    Ok(Json(summary))
}

pub(super) async fn get_blueprint_by_code(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(code): ApiPath<String>,
    ApiQuery(query): ApiQuery<BlueprintQuery>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    let blueprint = if query.include_drafts {
        repository
            .get_blueprint_by_code_including_drafts(&code)
            .await?
    } else {
        repository.get_blueprint_by_code(&code).await?
    };
    blueprint
        .map(Json)
        .ok_or_else(|| ApiError::not_found("blueprint"))
}
/// The published blueprints whose relationships target the blueprint `code`,
/// which searches of it can reach back through (reverse hops).
pub(super) async fn list_incoming_relationship_blueprints(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(code): ApiPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    repository
        .get_blueprint_by_code(&code)
        .await?
        .ok_or_else(|| ApiError::not_found("blueprint"))?;
    let items = repository.incoming_relationship_blueprints(&code).await?;
    Ok(Json(serde_json::json!({ "items": items })))
}
pub(super) async fn get_blueprint_by_code_and_version(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((code, version)): ApiPath<(String, i64)>,
) -> Result<Json<BlueprintWithAttributes>, ApiError> {
    repository
        .get_blueprint_by_code_and_version(&code, version)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("blueprint version"))
}

pub(super) async fn list_generated_sequences(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<Vec<GeneratedSequence>>, ApiError> {
    Ok(Json(
        repository.list_generated_sequences(blueprint_id).await?,
    ))
}

/// Raises a generated attribute's counter; it can never be lowered.
pub(super) async fn advance_generated_sequence(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    ApiPath((blueprint_id, attribute_code)): ApiPath<(Uuid, String)>,
    ApiJson(input): ApiJson<AdvanceGeneratedSequence>,
) -> Result<Json<GeneratedSequenceAdvance>, ApiError> {
    Ok(Json(
        repository
            .advance_generated_sequence(blueprint_id, &attribute_code, input)
            .await?,
    ))
}

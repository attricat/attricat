//! Operation runs, schedules, connector jobs and their output.

use super::*;
use crate::http::lists::List;
use crate::http::openapi::AcceptedResponse;
use crate::http::openapi::FileResponse;
use crate::http::openapi::{Accepted, Created};
use crate::http::responses::{StartedRun, StartedRuns};
use axum::response::IntoResponse as _;
use axum::response::NoContent;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct StartOperationRequest {
    operation_id: String,
    input: Value,
    #[serde(default = "empty_object")]
    source_reference: Value,
    #[serde(default = "empty_object")]
    destination_reference: Value,
    idempotency_key: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct CreateScheduleRequest {
    operation_id: String,
    input: Value,
    #[serde(default = "empty_object")]
    source_reference: Value,
    #[serde(default = "empty_object")]
    destination_reference: Value,
    interval_seconds: i32,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct UpdateScheduleRequest {
    enabled: bool,
    interval_seconds: i32,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in super::super) struct OperationRunResponse {
    id: Uuid,
    schedule_id: Option<Uuid>,
    connector_job_id: Option<Uuid>,
    connector_channel_id: Option<Uuid>,
    extension_id: String,
    installed_release_id: Uuid,
    abi_version: String,
    operation_id: String,
    status: String,
    outputs_expired: bool,
    progress: Value,
    attempts: i32,
    last_error_code: Option<String>,
    /// The redacted diagnostic stored with the last failure.
    last_error_message: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
    completed_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl From<ExtensionOperationRun> for OperationRunResponse {
    fn from(value: ExtensionOperationRun) -> Self {
        Self {
            id: value.id,
            schedule_id: value.schedule_id,
            connector_job_id: value.connector_job_id,
            connector_channel_id: value.connector_channel_id,
            extension_id: value.extension_id,
            installed_release_id: value.installed_release_id,
            abi_version: value.abi_version,
            operation_id: value.operation_id,
            status: value.status,
            outputs_expired: value.outputs_expired,
            progress: value.progress,
            attempts: value.attempts,
            last_error_code: value.last_error_code,
            last_error_message: value.last_error_message,
            created_at: value.created_at,
            completed_at: value.completed_at,
        }
    }
}

/// Starts a release-pinned operation. Only bounded object input crosses this
/// endpoint; operator projections intentionally never return that input.
pub(in super::super) async fn start_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<StartOperationRequest>,
) -> Result<Accepted<StartedRun>, ApiError> {
    if input.operation_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
        return Err(ApiError::invalid_input(
            "invalid extension operation request".into(),
        ));
    }
    let installation = repository
        .runtime_extension_installation(
            &extension_id,
            repository
                .installed_extension(&extension_id)
                .await?
                .installed_release_id,
        )
        .await?
        .ok_or_else(ApiError::forbidden)?;
    let operation = installation
        .manifest
        .server
        .as_ref()
        .and_then(|server| {
            server
                .operations
                .iter()
                .find(|operation| operation.id == input.operation_id)
        })
        .ok_or_else(|| ApiError::not_found("extension operation"))?;
    validate_schema(&operation.request_schema, &input.input)
        .map_err(|error| ApiError::invalid_input(error.to_string()))?;
    let id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id,
            expected_release_id: installation.installed_release_id,
            operation_id: input.operation_id,
            input: input.input,
            source_reference: input.source_reference,
            destination_reference: input.destination_reference,
            idempotency_key: input.idempotency_key,
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await?;
    Ok(Accepted(StartedRun { id }))
}

pub(in super::super) async fn create_operation_schedule(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<CreateScheduleRequest>,
) -> Result<Created<ExtensionOperationSchedule>, ApiError> {
    let release = repository
        .installed_extension(&extension_id)
        .await?
        .installed_release_id;
    let schedule = repository
        .create_extension_operation_schedule(CreateExtensionOperationSchedule {
            extension_id,
            release_id: release,
            operation_id: input.operation_id,
            input: input.input,
            source_reference: input.source_reference,
            destination_reference: input.destination_reference,
            interval_seconds: input.interval_seconds,
        })
        .await?;
    Ok(Created(schedule))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct RunConnectorJobRequest {
    idempotency_key: String,
}

pub(in super::super) async fn list_blueprint_connector_jobs(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<List<BlueprintConnectorJob>, ApiError> {
    Ok(List(
        repository
            .list_blueprint_connector_jobs(blueprint_id)
            .await?,
    ))
}

pub(in super::super) async fn run_blueprint_connector_job(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<RunConnectorJobRequest>,
) -> Result<Accepted<StartedRuns>, ApiError> {
    let runs = repository
        .run_blueprint_connector_job(id, &input.idempotency_key)
        .await?;
    Ok(Accepted(StartedRuns { run_ids: runs }))
}

pub(in super::super) async fn list_operation_schedules(
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<ExtensionOperationSchedule>, ApiError> {
    Ok(List(repository.list_extension_operation_schedules().await?))
}

pub(in super::super) async fn update_operation_schedule(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<UpdateScheduleRequest>,
) -> Result<Json<ExtensionOperationSchedule>, ApiError> {
    repository
        .update_extension_operation_schedule(id, input.enabled, input.interval_seconds)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("extension operation schedule"))
}

pub(in super::super) async fn list_operation_runs(
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<OperationRunResponse>, ApiError> {
    Ok(List(
        repository
            .list_extension_operation_runs()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

pub(in super::super) async fn get_operation_run(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OperationRunResponse>, ApiError> {
    repository
        .extension_operation_run(id)
        .await?
        .map(|run| Json(run.into()))
        .ok_or_else(|| ApiError::not_found("extension operation run"))
}

pub(in super::super) async fn cancel_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    if repository.cancel_extension_operation(id).await? {
        Ok(NoContent)
    } else {
        Err(ApiError::not_found("extension operation run"))
    }
}

pub(in super::super) async fn replay_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<AcceptedResponse, ApiError> {
    let replayed =
        repository
            .replay_extension_operation(id)
            .await
            .map_err(|error| match error {
                RepositoryError::InvalidContext => ApiError::conflict(
                    "the run's selection context was deleted; start a new run instead",
                ),
                error => error.into(),
            })?;
    if replayed {
        Ok(AcceptedResponse(StatusCode::ACCEPTED.into_response()))
    } else {
        Err(ApiError::not_found("dead-lettered extension operation run"))
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub(in super::super) struct OperationArtifactResponse {
    id: Uuid,
    media_type: String,
    content_length: i64,
    checksum_sha256: Option<String>,
    completed_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl From<ExtensionOperationArtifact> for OperationArtifactResponse {
    fn from(artifact: ExtensionOperationArtifact) -> Self {
        Self {
            id: artifact.id,
            media_type: artifact.media_type,
            content_length: artifact.content_length,
            checksum_sha256: artifact.checksum_sha256,
            completed_at: artifact.completed_at,
        }
    }
}

pub(in super::super) async fn list_operation_deliveries(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
) -> Result<List<ExtensionHttpDelivery>, ApiError> {
    Ok(List(
        repository.list_extension_http_deliveries(run_id).await?,
    ))
}

pub(in super::super) async fn list_operation_artifacts(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
) -> Result<List<OperationArtifactResponse>, ApiError> {
    Ok(List(
        repository
            .list_completed_extension_operation_artifacts(run_id)
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

/// Downloads a completed operation artifact through workspace authorization.
/// The object key is resolved only after the repository scopes the run and
/// artifact to the signed-in workspace; it is never returned to callers.
pub(in super::super) async fn download_operation_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath((run_id, artifact_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<FileResponse, ApiError> {
    let artifact = repository
        .completed_extension_operation_artifact(run_id, artifact_id)
        .await?;
    let key = artifact
        .object_key
        .ok_or_else(|| ApiError::not_found("completed operation artifact"))?;
    let body = stored_object_body(
        &state,
        &key,
        "operation artifact storage is unavailable",
        "operation artifact could not be loaded",
    )
    .await?;
    let mut response = sandboxed_download(
        body,
        &artifact.media_type,
        artifact.content_length,
        "attachment",
        "private, immutable",
    )?;
    if let Some(checksum) = artifact.checksum_sha256 {
        response.headers_mut().insert(
            header::ETAG,
            conditional::entity_tag(&checksum).ok_or_else(|| {
                ApiError::internal("stored operation artifact checksum is invalid")
            })?,
        );
    }
    Ok(FileResponse(response))
}

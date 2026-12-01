use std::{collections::BTreeMap, str::FromStr};

use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, ScopedRepository},
    conditional,
    error::ApiError,
    extension_field_notes::valid_locale,
    extractors::{ApiJson, ApiPath, ApiQuery},
    page_cursor::{Page, PageQuery},
};
use crate::extension_runtime::ExtensionRuntimeError;
use crate::{
    constants::DEFAULT_LIST_PAGE_SIZE,
    extension_installer::{ExtensionInstallError, ExtensionInstaller, dev_artifact_key},
    extension_registry::{DiscoveredRelease, GitHubRepository, RegistryError},
    extensions::{
        ActionCondition, ActionConfirmation, ActionInvocation, CellDeclaration,
        ContributionTranslation, EditorDeclaration, ExtensionPackage,
        MAX_EXTENSION_IDENTIFIER_BYTES, MAX_NATIVE_ARTIFACT_BYTES, Manifest, RenderingMode,
        UiContribution, UiContributionKind, UiOutlet, validate_schema,
    },
    repository::{
        BlueprintConnectorJob, CreateExtensionOperationSchedule, ExtensionGrant,
        ExtensionHttpDelivery, ExtensionLifecycleRecord, ExtensionOperationArtifact,
        ExtensionOperationRun, ExtensionOperationSchedule, ExtensionStorageEntry,
        ExtensionStorageError, InstalledExtension, RepositoryError, StartExtensionOperation,
    },
    storage::{ObjectStoreError, StoredObject},
};
use attricat_domain::permissions::Permission;
use attricat_domain::states::ExtensionState;
use sha2::{Digest, Sha256};

/// Extension-chosen media must never run as active content on the API origin.
pub(super) const SANDBOXED_CONTENT_POLICY: &str = "sandbox; default-src 'none'";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CommandRequest {
    release_id: Uuid,
    command_id: String,
    payload: Value,
    /// The invoking person's language, forwarded to 1.3 commands.
    #[serde(default)]
    locale: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RuntimeQuery {
    blueprint_id: Option<Uuid>,
    blueprint_version: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct RuntimeContribution {
    contribution_key: String,
    display_order: u32,
    navigation_group: Option<String>,
    extension_id: String,
    extension_name: String,
    release_id: Uuid,
    configuration: Value,
    capabilities: Vec<String>,
    id: String,
    version: u32,
    kind: UiContributionKind,
    outlet: Option<UiOutlet>,
    /// The blueprint view whose `extensions` list placed the contribution.
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<crate::extensions::ContributionView>,
    route: Option<String>,
    title: Option<String>,
    /// What a host-rendered action invokes, e.g. `{"command": "check"}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    invoke: Option<ActionInvocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    when: Option<ActionCondition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm: Option<ActionConfirmation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    accepts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    translations: BTreeMap<String, ContributionTranslation>,
    /// How the host draws a table cell, e.g. `{"display": {"type": "number"}}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    cell: Option<CellDeclaration>,
    /// The value types and props of an attribute editor.
    #[serde(skip_serializing_if = "Option::is_none")]
    editor: Option<EditorDeclaration>,
    /// `frame` or `native` when the contribution runs extension code.
    #[serde(skip_serializing_if = "Option::is_none")]
    rendering: Option<RenderingMode>,
    /// The UI kit version native UI is drawn with, e.g. `1.0.0`.
    #[serde(skip_serializing_if = "Option::is_none")]
    ui_kit: Option<String>,
    /// Changes whenever a development build replaces the native artifact.
    #[serde(skip_serializing_if = "Option::is_none")]
    artifact_revision: Option<String>,
}

#[derive(Serialize)]
pub(super) struct InstallationResponse {
    id: Uuid,
    extension_id: String,
    installed_release_id: Uuid,
    state: ExtensionState,
    configuration: Value,
    configuration_version: Option<i32>,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
    version: String,
    manifest: Value,
    /// This version can't read the stored manifest, so the extension does not
    /// run whatever its state says, until it is upgraded or removed.
    manifest_unreadable: bool,
    manifest_sha256: String,
    source: String,
}
impl From<InstalledExtension> for InstallationResponse {
    fn from(value: InstalledExtension) -> Self {
        let manifest_unreadable =
            crate::extensions::Manifest::deserialize(&value.manifest).is_err();
        Self {
            id: value.id,
            extension_id: value.extension_id,
            installed_release_id: value.installed_release_id,
            state: value.state,
            configuration: value.configuration,
            configuration_version: value.configuration_version,
            created_at: value.created_at,
            updated_at: value.updated_at,
            version: value.version,
            manifest: value.manifest,
            manifest_unreadable,
            manifest_sha256: value.manifest_sha256,
            source: value.source,
        }
    }
}
#[derive(Serialize)]
pub(super) struct LifecycleResponse {
    id: Uuid,
    operation: String,
    prior_state: Option<String>,
    new_state: Option<String>,
    outcome: String,
    actor_user_id: Option<Uuid>,
    actor_display_name: Option<String>,
    actor_email: Option<String>,
    actor_token_id: Option<Uuid>,
    source: Option<String>,
    diagnostics: Value,
    created_at: chrono::DateTime<chrono::Utc>,
}
impl From<ExtensionLifecycleRecord> for LifecycleResponse {
    fn from(value: ExtensionLifecycleRecord) -> Self {
        Self {
            id: value.id,
            operation: value.operation,
            prior_state: value.prior_state,
            new_state: value.new_state,
            outcome: value.outcome,
            actor_user_id: value.actor_user_id,
            actor_display_name: value.actor_display_name,
            actor_email: value.actor_email,
            actor_token_id: value.actor_token_id,
            source: value.source,
            diagnostics: value.diagnostics,
            created_at: value.created_at,
        }
    }
}
#[derive(Serialize)]
pub(super) struct ExtensionDetailResponse {
    installation: InstallationResponse,
    grants: Vec<ExtensionGrant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReleaseRequest {
    owner: String,
    repository: String,
    release_id: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConfigurationRequest {
    configuration: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GrantRequest {
    grant_kind: String,
    grant_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QuarantineRequest {
    diagnostic_code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WorkspaceExtensionsModeRequest {
    enabled: bool,
}

#[derive(Serialize)]
pub(super) struct WorkspaceExtensionsModeResponse {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StartOperationRequest {
    operation_id: String,
    input: Value,
    #[serde(default = "empty_object")]
    source_reference: Value,
    #[serde(default = "empty_object")]
    destination_reference: Value,
    idempotency_key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateScheduleRequest {
    operation_id: String,
    input: Value,
    #[serde(default = "empty_object")]
    source_reference: Value,
    #[serde(default = "empty_object")]
    destination_reference: Value,
    interval_seconds: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateScheduleRequest {
    enabled: bool,
    interval_seconds: i32,
}

fn empty_object() -> Value {
    json!({})
}

#[derive(Serialize)]
pub(super) struct OperationRunResponse {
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

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum StorageRequest {
    Get {
        key: String,
    },
    Set {
        key: String,
        value: Value,
        expected_revision: Option<i64>,
    },
    Delete {
        key: String,
        expected_revision: Option<i64>,
    },
    List {
        prefix: Option<String>,
        cursor: Option<String>,
        limit: Option<u32>,
    },
}

#[derive(Serialize)]
pub(super) struct StoragePageResponse {
    entries: Vec<ExtensionStorageEntry>,
    cursor: Option<String>,
}
/// One response shape per storage operation; `Deleted` serializes as `null`.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum StorageResponse {
    Entry(Option<ExtensionStorageEntry>),
    Revision { revision: i64 },
    Deleted(()),
    Page(StoragePageResponse),
}

/// Decompresses and validates a release archive off the async executor.
async fn unpack_extension(archive: impl Into<Bytes>) -> Result<ExtensionPackage, ApiError> {
    let archive = archive.into();
    super::run_blocking(move || ExtensionPackage::from_tar_zst(&archive))
        .await
        .map_err(|error| ApiError::invalid_input(error.to_string()))
}

/// Only package validation failures are the client's fault; storage and
/// repository failures keep their own status and never expose internals.
pub(super) fn install_error(error: ExtensionInstallError) -> ApiError {
    match error {
        ExtensionInstallError::Package(_) => ApiError::invalid_input(error.to_string()),
        ExtensionInstallError::Storage(
            ObjectStoreError::Unavailable | ObjectStoreError::TimedOut(_),
        ) => ApiError::service_unavailable("extension artifact storage is unavailable"),
        ExtensionInstallError::Storage(error) => {
            tracing::error!(%error, "extension artifact staging failed");
            ApiError::internal("extension artifact staging failed")
        }
        ExtensionInstallError::Repository(error) => error.into(),
    }
}

fn storage_error(error: ExtensionStorageError) -> ApiError {
    match error {
        ExtensionStorageError::Denied => ApiError::forbidden(),
        ExtensionStorageError::Conflict => ApiError::storage_conflict(),
        ExtensionStorageError::QuotaExceeded => ApiError::storage_quota_exceeded(),
        ExtensionStorageError::InvalidKey
        | ExtensionStorageError::InvalidValue
        | ExtensionStorageError::InvalidLimit => ApiError::invalid_input(error.to_string()),
        ExtensionStorageError::Database(_) | ExtensionStorageError::Audit(_) => {
            ApiError::internal("extension storage operation failed")
        }
    }
}

/// Changes the workspace emergency gate without changing installation state or
/// grants. The audit middleware records the operator and request context.
pub(super) async fn set_workspace_mode(
    ScopedRepository(repository): ScopedRepository,
    ApiJson(input): ApiJson<WorkspaceExtensionsModeRequest>,
) -> Result<Json<WorkspaceExtensionsModeResponse>, ApiError> {
    repository
        .set_workspace_extensions_enabled(input.enabled)
        .await?;
    Ok(Json(WorkspaceExtensionsModeResponse {
        enabled: input.enabled,
    }))
}

pub(super) async fn list(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<Vec<InstallationResponse>>, ApiError> {
    Ok(Json(
        repository
            .installed_extensions()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}
pub(super) async fn detail(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<ExtensionDetailResponse>, ApiError> {
    let installation = repository.installed_extension(&extension_id).await?;
    let grants = repository.extension_grants(&extension_id).await?;
    Ok(Json(ExtensionDetailResponse {
        installation: installation.into(),
        grants,
    }))
}

/// A page of the extension's lifecycle records, newest first.
pub(super) async fn lifecycle(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<LifecycleResponse>>, ApiError> {
    let rows = repository
        .extension_lifecycle_page(
            &extension_id,
            query.before()?,
            LIFECYCLE_PAGE_SIZE as i64 + 1,
        )
        .await?;
    Ok(Json(
        Page::from_rows(rows, LIFECYCLE_PAGE_SIZE).map(LifecycleResponse::from),
    ))
}

async fn selected_release(
    state: &AppState,
    repository: &crate::repository::AttricatRepository,
    input: &ReleaseRequest,
) -> Result<DiscoveredRelease, ApiError> {
    let target = GitHubRepository::from_str(&format!("{}/{}", input.owner, input.repository))
        .map_err(|error| ApiError::invalid_input(error.to_string()))?
        .identity();
    let extension =
        super::extension_registries::find_trusted_extension(state, repository, &target).await?;
    state
        .registry
        .extension_releases(&extension)
        .await
        .map_err(super::extension_registries::catalogue_error)?
        .into_iter()
        .find(|release| release.release_id == input.release_id)
        .ok_or_else(|| ApiError::not_found("trusted extension release"))
}

/// A release whose archive isn't the one its registry reviewed is refused, not
/// reported as an outage.
fn download_error(error: RegistryError) -> ApiError {
    match error {
        RegistryError::DigestMismatch => ApiError::invalid_input(error.to_string()),
        _ => ApiError::service_unavailable("extension archive could not be downloaded"),
    }
}

/// A registry reviewed the version a release's tag names, so its archive must
/// declare that version to install under it.
fn require_reviewed_version(
    release: &DiscoveredRelease,
    package: &crate::extensions::ExtensionPackage,
) -> Result<(), ApiError> {
    if release.declares_version(&package.manifest().version) {
        return Ok(());
    }
    Err(ApiError::invalid_input(
        "selected release declares a different version than its tag".to_owned(),
    ))
}

/// Demo visitors share an administrator account, so they cannot run their own
/// code on the host.
fn reject_in_demo(state: &AppState) -> Result<(), ApiError> {
    if state.demo_mode {
        return Err(ApiError::disabled_in_demo());
    }
    Ok(())
}

/// The installation as `list` and `detail` report it, for a mutation's response.
async fn installation_response(
    repository: &crate::repository::AttricatRepository,
    extension_id: &str,
) -> Result<Json<InstallationResponse>, ApiError> {
    Ok(Json(
        repository.installed_extension(extension_id).await?.into(),
    ))
}

/// Installs a locally supplied archive. The archive goes through the exact
/// same manifest validation, bounded unpacking, artifact staging, and
/// lifecycle recording as a registry release.
pub(super) async fn sideload(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    headers: HeaderMap,
    archive: Bytes,
) -> Result<(StatusCode, Json<InstallationResponse>), ApiError> {
    reject_in_demo(&state)?;
    require_zstd_archive(&headers)?;
    let package = unpack_extension(archive).await?;
    let installation = ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .install_package("sideload", package)
        .await
        .map_err(install_error)?;
    let response = installation_response(&repository, &installation.extension_id).await?;
    Ok((StatusCode::CREATED, response))
}

fn require_zstd_archive(headers: &HeaderMap) -> Result<(), ApiError> {
    let media_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if media_type != Some("application/zstd") {
        return Err(ApiError::invalid_input(
            "extension archives must use application/zstd".into(),
        ));
    }
    Ok(())
}

pub(super) async fn install(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(input): ApiJson<ReleaseRequest>,
) -> Result<(StatusCode, Json<InstallationResponse>), ApiError> {
    reject_in_demo(&state)?;
    let release = selected_release(&state, &repository, &input).await?;
    let archive = state
        .registry
        .download_release_asset(&release)
        .await
        .map_err(download_error)?;
    let source = format!("{}@{}", release.source, release.tag_name);
    let package = unpack_extension(archive).await?;
    require_reviewed_version(&release, &package)?;
    let installation = ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .install_package(&source, package)
        .await
        .map_err(install_error)?;
    let response = installation_response(&repository, &installation.extension_id).await?;
    Ok((StatusCode::CREATED, response))
}
pub(super) async fn upgrade(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<ReleaseRequest>,
) -> Result<Json<InstallationResponse>, ApiError> {
    reject_in_demo(&state)?;
    let release = selected_release(&state, &repository, &input).await?;
    let archive = state
        .registry
        .download_release_asset(&release)
        .await
        .map_err(download_error)?;
    // Verify the package identity before passing it to the installer. Checking
    // only its returned installation would allow a selected archive to mutate
    // a different installed extension before this handler rejects the request.
    let package = unpack_extension(archive).await?;
    if package.manifest().attricat.id != extension_id {
        return Err(ApiError::invalid_input(
            "selected release has a different extension ID".to_owned(),
        ));
    }
    require_reviewed_version(&release, &package)?;
    let source = format!("{}@{}", release.source, release.tag_name);
    ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .upgrade_package(&source, package)
        .await
        .map_err(install_error)?;
    installation_response(&repository, &extension_id).await
}
/// Upgrades an installation from a locally supplied archive, with the same
/// checks and consequences as upgrading to a registry release.
pub(super) async fn upgrade_archive(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    headers: HeaderMap,
    archive: Bytes,
) -> Result<Json<InstallationResponse>, ApiError> {
    reject_in_demo(&state)?;
    require_zstd_archive(&headers)?;
    let package = unpack_extension(archive).await?;
    if package.manifest().attricat.id != extension_id {
        return Err(ApiError::invalid_input(
            "the archive has a different extension ID".to_owned(),
        ));
    }
    ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .upgrade_package("sideload", package)
        .await
        .map_err(install_error)?;
    installation_response(&repository, &extension_id).await
}
pub(super) async fn configure(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<ConfigurationRequest>,
) -> Result<Json<InstallationResponse>, ApiError> {
    repository
        .configure_extension(&extension_id, input.configuration)
        .await?;
    installation_response(&repository, &extension_id).await
}
pub(super) async fn grant(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<GrantRequest>,
) -> Result<StatusCode, ApiError> {
    repository
        .grant_extension(&extension_id, &input.grant_kind, &input.grant_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
pub(super) async fn revoke(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, grant_kind, grant_id)): ApiPath<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    repository
        .revoke_extension_grant(&extension_id, &grant_kind, &grant_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
pub(super) async fn enable(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<InstallationResponse>, ApiError> {
    repository.enable_extension(&extension_id).await?;
    installation_response(&repository, &extension_id).await
}
pub(super) async fn disable(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<InstallationResponse>, ApiError> {
    repository.disable_extension(&extension_id).await?;
    installation_response(&repository, &extension_id).await
}
pub(super) async fn quarantine(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<QuarantineRequest>,
) -> Result<Json<InstallationResponse>, ApiError> {
    repository
        .quarantine_extension(&extension_id, &input.diagnostic_code)
        .await?;
    installation_response(&repository, &extension_id).await
}
pub(super) async fn remove(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<StatusCode, ApiError> {
    repository.remove_extension(&extension_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Starts a release-pinned operation. Only bounded object input crosses this
/// endpoint; operator projections intentionally never return that input.
pub(super) async fn start_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<StartOperationRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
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
    Ok((StatusCode::ACCEPTED, Json(json!({"id": id}))))
}

pub(super) async fn create_operation_schedule(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<CreateScheduleRequest>,
) -> Result<(StatusCode, Json<ExtensionOperationSchedule>), ApiError> {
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
    Ok((StatusCode::CREATED, Json(schedule)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RunConnectorJobRequest {
    idempotency_key: String,
}

pub(super) async fn list_blueprint_connector_jobs(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(blueprint_id): ApiPath<Uuid>,
) -> Result<Json<Vec<BlueprintConnectorJob>>, ApiError> {
    Ok(Json(
        repository
            .list_blueprint_connector_jobs(blueprint_id)
            .await?,
    ))
}

pub(super) async fn run_blueprint_connector_job(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<RunConnectorJobRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let runs = repository
        .run_blueprint_connector_job(id, &input.idempotency_key)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(json!({"run_ids":runs}))))
}

pub(super) async fn list_operation_schedules(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<Vec<ExtensionOperationSchedule>>, ApiError> {
    Ok(Json(repository.list_extension_operation_schedules().await?))
}

pub(super) async fn update_operation_schedule(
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

pub(super) async fn list_operation_runs(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<Vec<OperationRunResponse>>, ApiError> {
    Ok(Json(
        repository
            .list_extension_operation_runs()
            .await?
            .into_iter()
            .map(Into::into)
            .collect(),
    ))
}

pub(super) async fn get_operation_run(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OperationRunResponse>, ApiError> {
    repository
        .extension_operation_run(id)
        .await?
        .map(|run| Json(run.into()))
        .ok_or_else(|| ApiError::not_found("extension operation run"))
}

pub(super) async fn cancel_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    if repository.cancel_extension_operation(id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("extension operation run"))
    }
}

pub(super) async fn replay_operation(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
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
        Ok(StatusCode::ACCEPTED)
    } else {
        Err(ApiError::not_found("dead-lettered extension operation run"))
    }
}

/// Returns only contributions from currently enabled installations.
pub(super) async fn workspace_extension_layout(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(repository.workspace_extension_layout().await?))
}

pub(super) async fn update_workspace_extension_layout(
    ScopedRepository(repository): ScopedRepository,
    ApiJson(layout): ApiJson<Value>,
) -> Result<StatusCode, ApiError> {
    repository.update_workspace_extension_layout(layout).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn runtime(
    ApiQuery(query): ApiQuery<RuntimeQuery>,
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<Vec<RuntimeContribution>>, ApiError> {
    let blueprint = match (query.blueprint_id, query.blueprint_version) {
        (Some(id), Some(version)) if version > 0 => Some((id, version)),
        (None, None) => None,
        _ => {
            return Err(ApiError::invalid_input(
                "invalid extension runtime scope".into(),
            ));
        }
    };
    let contributions = repository
        .client_extension_contributions_for_blueprint(blueprint)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        contributions
            .into_iter()
            // A record form asks for its assists itself; see
            // `extension_form_assist`.
            .filter(|item| item.kind != UiContributionKind::FormAssist)
            .map(|item| RuntimeContribution {
                contribution_key: item.contribution_key,
                display_order: item.display_order,
                navigation_group: item.navigation_group,
                extension_id: item.extension_id,
                extension_name: item.extension_name,
                release_id: item.installed_release_id,
                configuration: item.configuration,
                capabilities: item.capabilities,
                id: item.id,
                version: item.version,
                kind: item.kind,
                outlet: item.outlet,
                view: item.view,
                route: item.route,
                title: item.title,
                invoke: item.invoke,
                when: item.when,
                confirm: item.confirm,
                accepts: item.accepts,
                icon: item.icon,
                translations: item.translations,
                cell: item.cell,
                editor: item.editor,
                rendering: item.rendering,
                ui_kit: item.ui_kit,
                artifact_revision: item.dev_revision,
            })
            .collect(),
    ))
}

/// The frame broker is the only client storage path. Resolving the contribution
/// on every request ties storage to an enabled current release, not IDs supplied
/// by the opaque-origin frame.
/// Resolves a manifest-declared command through the same enabled-release gate
/// as artifacts and storage. The command request is intentionally mediated;
/// components never receive browser credentials or a direct endpoint.
pub(super) async fn command(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<CommandRequest>,
) -> Result<Json<Value>, ApiError> {
    if input.command_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
        return Err(ApiError::invalid_input(
            "invalid extension command request".into(),
        ));
    }
    // The authorized runtime snapshot also carries the enabled release's
    // contributions and capability grants, so one read decides both gates.
    let Some(installation) = repository
        .runtime_extension_installation(&extension_id, input.release_id)
        .await?
    else {
        // Report what resolving the contribution alone reports: not found for
        // a missing contribution, otherwise forbidden.
        repository
            .client_extension_contribution(&extension_id, &contribution_id)
            .await?;
        return Err(ApiError::forbidden());
    };
    let contribution = installation
        .manifest
        .ui
        .iter()
        .find(|contribution| contribution.id == contribution_id)
        .ok_or(RepositoryError::NotFound("enabled extension contribution"))?;
    // Panels are read-only, except the export mapping editor: it exists to
    // edit destination mappings, and only operators reach it.
    let mapping_editor = contribution.outlet == Some(UiOutlet::ExportMapping);
    // A host-rendered action runs no code, so it calls only the command its
    // manifest names; the host sends that request on the user's behalf.
    let other_command = contribution.kind == UiContributionKind::Action
        && contribution.invoke != Some(ActionInvocation::Command(input.command_id.clone()));
    if (contribution.kind == UiContributionKind::Panel && !mapping_editor)
        || other_command
        || !installation.capability_grants.contains("client.commands")
    {
        return Err(ApiError::forbidden());
    }
    // Only a write-gated action's payload must name records; other commands
    // keep `record_ids` to their own request schema.
    let requires_write = contribution
        .when
        .as_ref()
        .is_some_and(|when| when.requires_write);
    if requires_write {
        ensure_action_may_write(
            &repository,
            principal.actor(),
            workspace.0,
            contribution.when.as_ref(),
            &command_record_ids(&input.payload)?,
        )
        .await?;
    }
    // A host-rendered action's payload is its action context, which names the
    // blueprint revision and records it was offered for.
    if contribution.kind == UiContributionKind::Action {
        ensure_contribution_placed(
            &repository,
            &installation.manifest,
            contribution,
            command_blueprint(&input.payload)?,
            &command_record_ids(&input.payload)?,
        )
        .await?;
    }
    if mapping_editor
        && !state
            .repository
            .principal_may(
                principal.actor(),
                workspace.0,
                Permission::ExtensionsManage,
                None,
                None,
            )
            .await?
    {
        return Err(ApiError::forbidden());
    }
    let command = installation
        .manifest
        .server
        .as_ref()
        .and_then(|server| {
            server
                .commands
                .iter()
                .find(|command| command.id == input.command_id)
        })
        .ok_or_else(|| ApiError::not_found("extension command"))?;
    validate_schema(&command.request_schema, &input.payload)
        .map_err(|error| ApiError::invalid_input(error.to_string()))?;
    let request = serde_json::to_string(&input.payload)
        .map_err(|_| ApiError::invalid_input("invalid extension command payload".into()))?;
    if request.len() > command.max_request_bytes as usize {
        return Err(ApiError::invalid_input(
            "extension command request exceeds its declared byte limit".into(),
        ));
    }
    let locale = input.locale.unwrap_or_default();
    if !valid_locale(&locale) {
        return Err(ApiError::invalid_input("locale is invalid".into()));
    }
    let response = match state
        .extension_runtime
        .invoke_command(
            &installation,
            repository.for_extension(&extension_id),
            crate::extension_runtime::ExtensionHook::Command,
            &command.handler,
            &request,
            &locale,
            command.max_response_bytes,
        )
        .await
    {
        Ok(response) => response,
        Err(ExtensionRuntimeError::CommandRejected(mut rejection)) => {
            // The reason reaches whoever ran the command, so it must not
            // carry a secret the component read.
            rejection.message = repository
                .without_extension_secrets(&extension_id, &rejection.message)
                .await;
            // The code is returned too; one that carried a secret is replaced.
            if repository
                .without_extension_secrets(&extension_id, &rejection.code)
                .await
                != rejection.code
            {
                rejection.code = crate::extension_runtime::DEFAULT_REJECTION_CODE.into();
            }
            return Err(ApiError::extension_command_rejected(
                &extension_id,
                &rejection,
            ));
        }
        Err(error) => {
            tracing::warn!(extension = %extension_id, command = %command.id, %error, "extension command failed");
            return Err(ApiError::service_unavailable("extension command failed"));
        }
    };
    let response: Value = serde_json::from_str(&response)
        .map_err(|_| ApiError::service_unavailable("extension command returned invalid JSON"))?;
    validate_schema(&command.response_schema, &response)
        .map_err(|_| ApiError::service_unavailable("extension command returned invalid data"))?;
    Ok(Json(response))
}

/// The records a host-rendered action's command names. An entry that is not a
/// record id is refused rather than skipped, so the write check covers every
/// record the extension receives.
fn command_record_ids(payload: &Value) -> Result<Vec<Uuid>, ApiError> {
    let invalid = || ApiError::invalid_input("record_ids must be a list of record ids".into());
    match payload.get("record_ids") {
        None => Ok(Vec::new()),
        Some(ids) => ids
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|id| {
                id.as_str()
                    .and_then(|id| id.parse().ok())
                    .ok_or_else(invalid)
            })
            .collect(),
    }
}

/// The blueprint revision an action context names, if it names one.
fn command_blueprint(payload: &Value) -> Result<Option<(Uuid, i64)>, ApiError> {
    let invalid = || {
        ApiError::invalid_input("blueprint_id and blueprint_version must name a revision".into())
    };
    match (
        payload.get("blueprint_id"),
        payload.get("blueprint_version"),
    ) {
        (None, None) => Ok(None),
        (Some(id), Some(version)) => Ok(Some((
            id.as_str()
                .and_then(|id| id.parse().ok())
                .ok_or_else(invalid)?,
            version.as_i64().ok_or_else(invalid)?,
        ))),
        _ => Err(invalid()),
    }
}

/// A record or Explorer contribution runs only for blueprint revisions whose
/// view lists it, as the runtime offers it; a dialog runs where one of the
/// actions that open it may. The revision the browser names and every
/// record's own revision must list it, so neither can be widened.
pub(super) async fn ensure_contribution_placed(
    repository: &crate::repository::AttricatRepository,
    manifest: &Manifest,
    contribution: &UiContribution,
    blueprint: Option<(Uuid, i64)>,
    record_ids: &[Uuid],
) -> Result<(), ApiError> {
    let placed = if contribution.outlet == Some(UiOutlet::ActionDialog) {
        manifest
            .ui
            .iter()
            .filter(|action| {
                action.invoke == Some(ActionInvocation::Dialog(contribution.id.clone()))
            })
            .collect::<Vec<_>>()
    } else {
        vec![contribution]
    };
    let mut views = Vec::with_capacity(placed.len());
    for item in placed {
        match item.outlet.as_ref().and_then(UiOutlet::blueprint_view) {
            // Shared outlets, such as a field note's badge, are not placed by
            // a blueprint view.
            None => return Ok(()),
            Some(view) => views.push((item, view)),
        }
    }
    let mut revisions = repository
        .record_blueprint_revisions(record_ids)
        .await?
        .ok_or_else(ApiError::forbidden)?;
    revisions.extend(blueprint);
    if revisions.is_empty() {
        return Err(ApiError::forbidden());
    }
    for (item, view) in views {
        if repository
            .views_list_contribution(&revisions, &manifest.attricat.id, &item.id, item.view, view)
            .await?
        {
            return Ok(());
        }
    }
    Err(ApiError::forbidden())
}

/// An action whose `when.requires_write` is set runs only for records the
/// user may change; the condition the browser checks is also enforced here.
pub(super) async fn ensure_action_may_write(
    repository: &crate::repository::AttricatRepository,
    actor: crate::repository::AuthorizationActor,
    workspace: Uuid,
    when: Option<&ActionCondition>,
    record_ids: &[Uuid],
) -> Result<(), ApiError> {
    if !when.is_some_and(|when| when.requires_write) {
        return Ok(());
    }
    let writable = repository
        .principal_record_ids(actor, workspace, Permission::RecordsWrite, record_ids)
        .await?;
    if record_ids.is_empty() || record_ids.iter().any(|id| !writable.contains(id)) {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

pub(super) async fn storage(
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    ActiveWorkspace(workspace): ActiveWorkspace,
    ApiPath((extension_id, contribution_id, release_id)): ApiPath<(String, String, Uuid)>,
    ApiJson(input): ApiJson<StorageRequest>,
) -> Result<Json<StorageResponse>, ApiError> {
    // Server components read this store when they write records, so changing
    // it takes the same authority as changing records directly.
    if matches!(
        input,
        StorageRequest::Set { .. } | StorageRequest::Delete { .. }
    ) {
        principal
            .require_workspace_permission(&repository, workspace, Permission::RecordsWrite)
            .await?;
    }
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await?;
    if contribution.installed_release_id != release_id
        || !contribution
            .capabilities
            .iter()
            .any(|capability| capability == "storage.extension")
    {
        return Err(ApiError::forbidden());
    }
    let response = match input {
        StorageRequest::Get { key } => StorageResponse::Entry(
            repository
                .extension_storage_get(&extension_id, release_id, &key)
                .await
                .map_err(storage_error)?,
        ),
        StorageRequest::Set {
            key,
            value,
            expected_revision,
        } => {
            let revision = repository
                .extension_storage_set(&extension_id, release_id, &key, value, expected_revision)
                .await
                .map_err(storage_error)?;
            StorageResponse::Revision { revision }
        }
        StorageRequest::Delete {
            key,
            expected_revision,
        } => {
            repository
                .extension_storage_delete(&extension_id, release_id, &key, expected_revision)
                .await
                .map_err(storage_error)?;
            StorageResponse::Deleted(())
        }
        StorageRequest::List {
            prefix,
            cursor,
            limit,
        } => {
            let page = repository
                .extension_storage_list(
                    &extension_id,
                    release_id,
                    prefix.as_deref(),
                    cursor.as_deref(),
                    limit.unwrap_or(DEFAULT_LIST_PAGE_SIZE),
                )
                .await
                .map_err(storage_error)?;
            StorageResponse::Page(StoragePageResponse {
                entries: page.entries,
                cursor: page.cursor,
            })
        }
    };
    Ok(Json(response))
}

#[derive(Serialize)]
pub(super) struct OperationArtifactResponse {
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

pub(super) async fn list_operation_deliveries(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
) -> Result<Json<Vec<ExtensionHttpDelivery>>, ApiError> {
    Ok(Json(
        repository.list_extension_http_deliveries(run_id).await?,
    ))
}

pub(super) async fn list_operation_artifacts(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(run_id): ApiPath<Uuid>,
) -> Result<Json<Vec<OperationArtifactResponse>>, ApiError> {
    Ok(Json(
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
pub(super) async fn download_operation_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath((run_id, artifact_id)): ApiPath<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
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
    Ok(response)
}

/// Opens a stored object as a response body; the messages name the resource
/// when storage is unavailable or the object cannot be read.
pub(super) async fn stored_object_body(
    state: &AppState,
    key: &str,
    unavailable: &'static str,
    unreadable: &'static str,
) -> Result<Body, ApiError> {
    let object = state
        .object_store
        .get_stream(key)
        .await
        .map_err(|error| match error {
            ObjectStoreError::Unavailable | ObjectStoreError::TimedOut(_) => {
                ApiError::service_unavailable(unavailable)
            }
            ObjectStoreError::NotFound | ObjectStoreError::Operation(_) => {
                ApiError::internal(unreadable)
            }
        })?;
    Ok(Body::from_stream(object.stream))
}

/// An extension-produced file as an inert download. Its media type is
/// extension-controlled, so a browser must never render it (e.g. `text/html`
/// or SVG) as active content on the API origin.
pub(super) fn sandboxed_download(
    body: Body,
    media_type: &str,
    content_length: i64,
    disposition: &str,
    cache_control: &'static str,
) -> Result<Response, ApiError> {
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(media_type)
            .map_err(|_| ApiError::internal("stored artifact media type is invalid"))?,
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(content_length));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(disposition)
            .map_err(|_| ApiError::internal("artifact filename is invalid"))?,
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SANDBOXED_CONTENT_POLICY),
    );
    Ok(response)
}

/// Replaces an installed release's native Worker bundle with a development
/// build, so `acli extension dev` can hot-swap it without a new upload or new
/// grants. Only a server running with `ATTRICAT_DEVTOOLS` accepts it.
pub(super) async fn dev_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    bundle: Bytes,
) -> Result<StatusCode, ApiError> {
    if !state.devtools_enabled {
        return Err(ApiError::not_found("extension development build"));
    }
    if bundle.is_empty() || bundle.len() > MAX_NATIVE_ARTIFACT_BYTES {
        return Err(ApiError::invalid_input(format!(
            "a development build must have 1-{MAX_NATIVE_ARTIFACT_BYTES} bytes"
        )));
    }
    let (release_id, _) = repository.extension_native_artifact(&extension_id).await?;
    let revision = hex::encode(Sha256::digest(&bundle));
    state
        .object_store
        .put(
            &dev_artifact_key(release_id, &revision),
            StoredObject {
                bytes: bundle,
                content_type: None,
            },
        )
        .await
        .map_err(|_| ApiError::service_unavailable("extension artifact storage is unavailable"))?;
    repository
        .record_extension_dev_artifact(release_id, &revision)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// How many lifecycle records one page lists.
const LIFECYCLE_PAGE_SIZE: usize = 50;
/// How a WebAssembly component begins: the magic number, then the version and
/// layer that distinguish it from a core module.
const WASM_COMPONENT_PREAMBLE: [u8; 8] = *b"\0asm\x0d\0\x01\0";

/// Replaces an installed release's server component with a development build,
/// so `acli extension dev` can hot-swap it without a new upload or new grants.
/// Only a server running with `ATTRICAT_DEVTOOLS` accepts it.
pub(super) async fn dev_server_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    component: Bytes,
) -> Result<StatusCode, ApiError> {
    if !state.devtools_enabled {
        return Err(ApiError::not_found("extension development build"));
    }
    if !component.starts_with(&WASM_COMPONENT_PREAMBLE) {
        return Err(ApiError::invalid_input(
            "a development server build must be a WebAssembly component".into(),
        ));
    }
    let release_id = repository.extension_server_release(&extension_id).await?;
    let revision = hex::encode(Sha256::digest(&component));
    state
        .object_store
        .put(
            &dev_artifact_key(release_id, &revision),
            StoredObject {
                bytes: component,
                content_type: None,
            },
        )
        .await
        .map_err(|_| ApiError::service_unavailable("extension artifact storage is unavailable"))?;
    repository
        .record_extension_dev_server_artifact(release_id, &revision)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Frame failures browsers report, by `extension`, `contribution` and `kind`.
pub const FRAME_FAILURES_METRIC: &str = "attricat_extension_frame_failures_total";

/// How an extension frame failed in the browser, the `kind` label of
/// [`FRAME_FAILURES_METRIC`].
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum FrameFailureKind {
    /// The frame reported an error before it was ready.
    StartFailed,
    /// The frame reported an error that left it empty after it was ready.
    StoppedWorking,
}

impl FrameFailureKind {
    const fn label(self) -> &'static str {
        match self {
            Self::StartFailed => "start_failed",
            Self::StoppedWorking => "stopped_working",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrameFailureReport {
    kind: FrameFailureKind,
}

/// `POST /extensions/{extension_id}/{contribution_id}/frame-failures`: counts
/// a frame of an enabled contribution that failed in the viewer's browser.
/// Only enabled contributions are counted, which keeps the labels bounded;
/// any other is not found.
pub(super) async fn frame_failure(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<FrameFailureReport>,
) -> Result<StatusCode, ApiError> {
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await?;
    metrics::counter!(
        FRAME_FAILURES_METRIC,
        "extension" => contribution.extension_id,
        "contribution" => contribution.id,
        "kind" => input.kind.label()
    )
    .increment(1);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    request_headers: HeaderMap,
) -> Result<Response, ApiError> {
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await
        .map_err(ApiError::from)?;
    let artifact_key = contribution
        .artifact_key
        .ok_or_else(|| ApiError::not_found("extension artifact"))?;
    // An installed release is immutable, but this URL follows upgrades, so
    // clients revalidate against the release-scoped tag on every use.
    // A development build of the native Worker has its own revision.
    let tag = match &contribution.dev_revision {
        Some(revision) => format!(
            "{}/{}/{revision}",
            contribution.installed_release_id, contribution.id
        ),
        None => format!("{}/{}", contribution.installed_release_id, contribution.id),
    };
    let etag = conditional::entity_tag(&tag)
        .ok_or_else(|| ApiError::internal("extension artifact tag is invalid"))?;
    if conditional::not_modified(&request_headers, &etag) {
        return Ok(conditional::not_modified_response(
            etag,
            conditional::REVALIDATE,
        ));
    }
    let body = stored_object_body(
        &state,
        &artifact_key,
        "extension artifact storage is unavailable",
        "extension artifact could not be loaded",
    )
    .await?;
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/javascript; charset=utf-8"),
    );
    headers.insert(header::ETAG, etag);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(conditional::REVALIDATE),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

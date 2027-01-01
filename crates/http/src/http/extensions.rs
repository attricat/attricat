use crate::http::lists::List;
use crate::http::openapi::Created;
use axum::response::NoContent;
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
    extractors::{ApiBytes, ApiJson, ApiPath, ApiQuery, ZSTD_MEDIA_TYPE, media_type},
    lists::{Page, PageQuery},
    sessions::{validate_format_locale, validate_time_zone},
};
use crate::extension_runtime::ExtensionRuntimeError;
use crate::{
    constants::DEFAULT_LIST_PAGE_SIZE,
    extension_installer::{ExtensionInstallError, ExtensionInstaller, dev_artifact_key},
    extension_registry::{DiscoveredRelease, GitHubRepository, RegistryError},
    extensions::{
        ActionCondition, ActionConfirmation, ActionInvocation, CellDeclaration,
        ContributionPlacement, ContributionTranslation, EditorDeclaration, ExtensionPackage,
        MAX_EXTENSION_IDENTIFIER_BYTES, MAX_NATIVE_ARTIFACT_BYTES, Manifest, RenderingMode,
        UiContribution, UiContributionKind, UiOutlet, validate_schema,
    },
    repository::{
        BlueprintConnectorJob, ClientExtensionContribution, CreateExtensionOperationSchedule,
        ExtensionGrant, ExtensionHttpDelivery, ExtensionLifecycleRecord,
        ExtensionOperationArtifact, ExtensionOperationRun, ExtensionOperationSchedule,
        ExtensionStorageEntry, ExtensionStorageError, GRANT_KIND_HOST_PERMISSION,
        InstalledExtension, RepositoryError, StartExtensionOperation,
    },
    storage::{ObjectStoreError, StoredObject},
};
use attricat_domain::permissions::Permission;
use attricat_domain::states::ExtensionState;
use sha2::{Digest, Sha256};

mod artifacts;
mod commands;
mod operations;

pub(super) use artifacts::{
    SANDBOXED_CONTENT_POLICY, artifact, client_module_response, configuration_editor,
    configuration_editor_artifact, dev_artifact, dev_server_artifact, sandboxed_download,
    stored_object_body,
};
pub(super) use commands::{
    command, ensure_action_may_write, ensure_contribution_placed, frame_failure, storage,
};

pub(super) use operations::{
    cancel_operation, create_operation_schedule, download_operation_artifact, get_operation_run,
    list_blueprint_connector_jobs, list_operation_artifacts, list_operation_deliveries,
    list_operation_runs, list_operation_schedules, replay_operation, run_blueprint_connector_job,
    start_operation, update_operation_schedule,
};

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct RuntimeQuery {
    blueprint_id: Option<Uuid>,
    blueprint_version: Option<i64>,
}

#[derive(Serialize, schemars::JsonSchema)]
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
    /// What the operation an action starts runs on: the selected records, a
    /// blueprint, or a search.
    #[serde(skip_serializing_if = "Option::is_none")]
    operation_scope: Option<crate::extensions::InteractiveScope>,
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

#[derive(Serialize, schemars::JsonSchema)]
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
#[derive(Serialize, schemars::JsonSchema)]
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
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ExtensionDetailResponse {
    installation: InstallationResponse,
    grants: Vec<ExtensionGrant>,
    /// Every host permission that needs an approved destination, with the
    /// destination it reaches under the current configuration.
    destinations: Vec<HostPermissionDestination>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct HostPermissionDestination {
    host_permission_id: String,
    /// The `host:port` to approve; `None` while the configuration names no
    /// usable origin.
    destination: Option<String>,
    private: bool,
    host_from: Option<String>,
    /// Whether the grant's approval names `destination`.
    approved: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReleaseRequest {
    owner: String,
    repository: String,
    release_id: u64,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ConfigurationRequest {
    configuration: Value,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GrantRequest {
    grant_kind: String,
    grant_id: String,
    /// The `host:port` approved with a private or configured host permission.
    #[serde(default)]
    destination: Option<String>,
}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct QuarantineRequest {
    diagnostic_code: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct WorkspaceExtensionsModeRequest {
    enabled: bool,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct WorkspaceExtensionsModeResponse {
    enabled: bool,
}

fn empty_object() -> Value {
    json!({})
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
            ObjectStoreError::Unavailable
            | ObjectStoreError::UntrustedCertificate
            | ObjectStoreError::TimedOut(_),
        ) => ApiError::service_unavailable("extension artifact storage is unavailable"),
        ExtensionInstallError::Storage(error) => {
            tracing::error!(%error, "extension artifact staging failed");
            ApiError::internal("extension artifact staging failed")
        }
        ExtensionInstallError::Repository(error) => error.into(),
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
) -> Result<List<InstallationResponse>, ApiError> {
    Ok(List(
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
    let destinations = Manifest::deserialize(&installation.manifest)
        .map(|manifest| {
            manifest
                .host_permissions
                .iter()
                .chain(&manifest.optional_host_permissions)
                .filter(|rule| rule.needs_approval())
                .map(|rule| {
                    let destination = rule.destination(&installation.configuration).ok().flatten();
                    let approved = grants.iter().any(|grant| {
                        grant.grant_kind == GRANT_KIND_HOST_PERMISSION
                            && grant.grant_id == rule.id
                            && destination.is_some()
                            && grant.destination == destination
                    });
                    HostPermissionDestination {
                        host_permission_id: rule.id.clone(),
                        destination,
                        private: rule.private_destinations,
                        host_from: rule.host_from.clone(),
                        approved,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(ExtensionDetailResponse {
        installation: installation.into(),
        grants,
        destinations,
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
        Page::from_rows(rows, LIFECYCLE_PAGE_SIZE, |row| (row.created_at, row.id))
            .map(LifecycleResponse::from),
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
    ApiBytes(archive): ApiBytes,
) -> Result<Created<InstallationResponse>, ApiError> {
    // Demo visitors share an administrator account, so they cannot run their own
    // code on the host.
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    require_zstd_archive(&headers)?;
    let package = unpack_extension(archive).await?;
    let installation = ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .install_package(SIDELOAD_SOURCE, package)
        .await
        .map_err(install_error)?;
    let response = installation_response(&repository, &installation.extension_id).await?;
    Ok(Created(response.0))
}

fn require_zstd_archive(headers: &HeaderMap) -> Result<(), ApiError> {
    if media_type(headers) != Some(ZSTD_MEDIA_TYPE) {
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
) -> Result<Created<InstallationResponse>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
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
    Ok(Created(response.0))
}
pub(super) async fn upgrade(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<ReleaseRequest>,
) -> Result<Json<InstallationResponse>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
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
    ApiBytes(archive): ApiBytes,
) -> Result<Json<InstallationResponse>, ApiError> {
    super::demo::refuse_in_demo_workspace(&state, repository.workspace_id()).await?;
    require_zstd_archive(&headers)?;
    let package = unpack_extension(archive).await?;
    if package.manifest().attricat.id != extension_id {
        return Err(ApiError::invalid_input(
            "the archive has a different extension ID".to_owned(),
        ));
    }
    ExtensionInstaller::new(repository.clone(), state.object_store.clone())
        .upgrade_package(SIDELOAD_SOURCE, package)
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
) -> Result<NoContent, ApiError> {
    repository
        .grant_extension_destination(
            &extension_id,
            &input.grant_kind,
            &input.grant_id,
            input.destination.as_deref(),
        )
        .await?;
    Ok(NoContent)
}
pub(super) async fn revoke(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, grant_kind, grant_id)): ApiPath<(String, String, String)>,
) -> Result<NoContent, ApiError> {
    repository
        .revoke_extension_grant(&extension_id, &grant_kind, &grant_id)
        .await?;
    Ok(NoContent)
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
) -> Result<NoContent, ApiError> {
    repository.remove_extension(&extension_id).await?;
    Ok(NoContent)
}

/// The operator's extension allowlist for the workspace, read-only, so
/// administrators can tell why an extension is refused or stopped.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct WorkspaceExtensionAllowlistResponse {
    /// `null` when the workspace has no allowlist.
    extension_ids: Option<Vec<String>>,
}

pub(super) async fn workspace_extension_allowlist(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<WorkspaceExtensionAllowlistResponse>, ApiError> {
    Ok(Json(WorkspaceExtensionAllowlistResponse {
        extension_ids: repository.workspace_controls().await?.extension_allowlist,
    }))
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
) -> Result<NoContent, ApiError> {
    repository.update_workspace_extension_layout(layout).await?;
    Ok(NoContent)
}

pub(super) async fn runtime(
    ApiQuery(query): ApiQuery<RuntimeQuery>,
    ScopedRepository(repository): ScopedRepository,
) -> Result<List<RuntimeContribution>, ApiError> {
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
    Ok(List(
        contributions
            .into_iter()
            // A record form asks for its assists itself; see
            // `extension_form_assist`.
            .filter(|item| item.kind != UiContributionKind::FormAssist)
            .map(runtime_contribution)
            .collect(),
    ))
}

/// A client contribution as the browser receives it.
pub(super) fn runtime_contribution(item: ClientExtensionContribution) -> RuntimeContribution {
    RuntimeContribution {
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
        operation_scope: item.operation_scope,
        icon: item.icon,
        translations: item.translations,
        cell: item.cell,
        editor: item.editor,
        rendering: item.rendering,
        ui_kit: item.ui_kit,
        artifact_revision: item.dev_revision,
    }
}

/// The recorded source of an installation from a locally supplied archive.
const SIDELOAD_SOURCE: &str = "sideload";
/// How many lifecycle records one page lists.
const LIFECYCLE_PAGE_SIZE: usize = 50;

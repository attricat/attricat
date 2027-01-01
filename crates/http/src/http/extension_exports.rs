//! Export platform routes (#424): per-record export status and retry,
//! credential connections and their OAuth flows, request budgets, connector
//! resyncs, payload previews and public file links.

use crate::http::lists::{List, cursor, position};
use crate::http::openapi::FileResponse;
use crate::http::openapi::RedirectResponse;
use crate::http::openapi::{Accepted, Created};
use crate::http::responses::StartedRuns;
use crate::repository::ErrorCode;
use attricat_domain::states::ExportStatus;
use axum::response::NoContent;
use axum::{Json, extract::State, http::HeaderMap};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    AppState,
    auth::{self, ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::ApiError,
    extractors::{ApiJson, ApiPath, ApiQuery},
};
use crate::{
    extension_runtime::connections::{self, TokenError},
    extensions::{
        GrantType, MAX_RATE_LIMIT_REQUESTS, MAX_RATE_LIMIT_SECONDS, Manifest, RateLimit,
        validate_schema,
    },
    repository::{
        AttricatRepository, AuthorizationActor, ExportConnectionLabel, ExportDestinationDescriptor,
        ExportMapping, ExportRetryRequest, ExportStatusCount, ExtensionConnection,
        ExtensionConnectionPatch, ExtensionRuntimeInstallation, HandlerFailure,
        MAX_CONNECTOR_RECORD_FILTER, MAX_EXPORT_MAPPING_PAGE, NewExtensionConnection,
        RepositoryError, record_ids_selection, sorted_record_ids, valid_connection_key,
    },
};
use attricat_domain::permissions::Permission;

/// The most failed handler deliveries an export status page lists.
const HANDLER_FAILURE_LIMIT: i64 = 20;
const MAX_CONNECTION_TEXT_BYTES: usize = 2048;
/// Column limits of `extension_connections`.
const MAX_CONNECTION_NAME_CHARS: usize = 200;
const MAX_CLIENT_ID_CHARS: usize = 512;
const MAX_CONNECTION_URL_CHARS: usize = 2048;
const MAX_SECRET_INPUT_BYTES: usize = 8 * 1024;
const MAX_CONNECTION_PARAMETERS_BYTES: usize = 16 * 1024;
/// Mapping rows a page returns when the request does not say.
const DEFAULT_EXPORT_MAPPING_PAGE: u32 = 50;
/// The longest retry idempotency key, in ASCII bytes.
const MAX_IDEMPOTENCY_KEY_BYTES: usize = 40;
/// The longest OAuth callback state and public file link token.
const MAX_OPAQUE_TOKEN_BYTES: usize = 128;
/// The longest provider error code an OAuth callback keeps.
const MAX_PROVIDER_ERROR_BYTES: usize = 64;

const EXTENSION_UNAVAILABLE: &str = "the extension must be enabled and fully granted";

/// The manifest an installation stores, unless this version can't read it.
pub(super) fn installed_manifest(value: &Value) -> Result<Manifest, ApiError> {
    serde::Deserialize::deserialize(value)
        .map_err(|_| ApiError::invalid_input("installed extension manifest is invalid".into()))
}

/// The enabled, authorized runtime snapshot of an extension.
async fn runtime_installation(
    repository: &AttricatRepository,
    extension_id: &str,
) -> Result<ExtensionRuntimeInstallation, ApiError> {
    let installed = repository.installed_extension(extension_id).await?;
    repository
        .runtime_extension_installation(extension_id, installed.installed_release_id)
        .await?
        .ok_or_else(|| ApiError::conflict(EXTENSION_UNAVAILABLE))
}

fn token_error(error: TokenError) -> ApiError {
    match error {
        TokenError::Pending { .. } => ApiError::conflict("authorization is still pending"),
        TokenError::Rejected(message) | TokenError::Invalid(message) => {
            ApiError::invalid_input(message)
        }
        TokenError::Temporary(_) => ApiError::bad_gateway("the token endpoint is unavailable"),
        TokenError::Busy => ApiError::conflict("the connection is being refreshed; try again"),
    }
}

// ---- export status --------------------------------------------------------

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct RecordExportStatus {
    statuses: Vec<ExportMapping>,
    destinations: Vec<ExportDestinationDescriptor>,
    /// The kind and display name of each connection a status names, so a
    /// status can be matched with its destination.
    connections: Vec<ExportConnectionLabel>,
}

/// Every extension's export status of one record, with the destinations of
/// the enabled export extensions.
pub(super) async fn record_export_status(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(record_id): ApiPath<Uuid>,
) -> Result<Json<RecordExportStatus>, ApiError> {
    let statuses = repository.export_mappings_for_record(record_id).await?;
    Ok(Json(RecordExportStatus {
        statuses,
        destinations: repository.enabled_export_destinations().await?,
        connections: repository
            .export_connection_labels_for_record(record_id)
            .await?,
    }))
}

#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "ExportStatusSummary")]
pub(super) struct WorkspaceExportStatus {
    counts: Vec<ExportStatusCount>,
    destinations: Vec<ExportDestinationDescriptor>,
}

/// Status counts across every export extension, for the data-health card.
pub(super) async fn workspace_export_status(
    ScopedRepository(repository): ScopedRepository,
) -> Result<Json<WorkspaceExportStatus>, ApiError> {
    Ok(Json(WorkspaceExportStatus {
        counts: repository.export_status_counts(None).await?,
        destinations: repository.enabled_export_destinations().await?,
    }))
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct ExportStatusQuery {
    #[serde(default)]
    connection: Option<String>,
    #[serde(default)]
    status: Option<String>,
    /// The `next_cursor` of the previous page of mappings.
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct ExtensionExportStatus {
    counts: Vec<ExportStatusCount>,
    /// One page of the extension's export mappings.
    items: Vec<ExportMapping>,
    /// Pass it back as `cursor` for the next page of mappings; `null` on
    /// the last page.
    next_cursor: Option<String>,
    handler_failures: Vec<HandlerFailure>,
}

/// An extension's mappings and handler failures across the workspace. They
/// name records and carry destination IDs and errors, so the caller needs a
/// workspace-wide `records.read` grant as well as `extensions.read`.
pub(super) async fn extension_export_status(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(extension_id): ApiPath<String>,
    ApiQuery(query): ApiQuery<ExportStatusQuery>,
) -> Result<Json<ExtensionExportStatus>, ApiError> {
    principal
        .require_workspace_permission(&state.repository, workspace.0, Permission::RecordsRead)
        .await?;
    let after = position::<Uuid>(query.cursor.as_deref())?;
    let (mappings, next) = repository
        .export_mapping_list(
            &extension_id,
            query.connection.as_deref(),
            query.status.as_deref(),
            after,
            query
                .limit
                .unwrap_or(DEFAULT_EXPORT_MAPPING_PAGE)
                .clamp(1, MAX_EXPORT_MAPPING_PAGE),
            true,
        )
        .await?;
    // Counts and failures describe the whole extension, so only the first
    // page computes them; later pages carry only mappings.
    let first = after.is_none();
    Ok(Json(ExtensionExportStatus {
        counts: if first {
            repository.export_status_counts(Some(&extension_id)).await?
        } else {
            Vec::new()
        },
        items: mappings,
        next_cursor: next.as_ref().map(cursor),
        handler_failures: if first {
            repository
                .extension_handler_failures(&extension_id, HANDLER_FAILURE_LIMIT)
                .await?
        } else {
            Vec::new()
        },
    }))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RetryRequest {
    #[serde(default)]
    connection: Option<String>,
    #[serde(default)]
    record_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    status: Option<String>,
    /// Also start a resync of just these records on every export job of the
    /// extension that targets the connection.
    #[serde(default)]
    run: bool,
    /// Makes the request idempotent: sent again as it was, it retries
    /// nothing twice and finds the runs it started.
    #[serde(default)]
    idempotency_key: Option<String>,
}

/// Marks records for another push and notifies the extension; optionally
/// resyncs just those records at once, without rerunning whole jobs.
/// Like the status view, it names records selected by status, so it needs a
/// workspace-wide `records.read` grant too.
pub(super) async fn retry_export(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<RetryRequest>,
) -> Result<Accepted<crate::repository::ExportRetryOutcome>, ApiError> {
    principal
        .require_workspace_permission(&state.repository, workspace.0, Permission::RecordsRead)
        .await?;
    if input.idempotency_key.as_ref().is_some_and(|key| {
        key.is_empty() || key.len() > MAX_IDEMPOTENCY_KEY_BYTES || !key.is_ascii()
    }) {
        return Err(ApiError::invalid_input(format!(
            "idempotency_key must be 1-{MAX_IDEMPOTENCY_KEY_BYTES} ASCII bytes"
        )));
    }
    let outcome = repository
        .retry_exports(
            &extension_id,
            ExportRetryRequest {
                connection: input.connection,
                record_ids: input.record_ids,
                status: input.status,
                run: input.run,
                idempotency_key: input.idempotency_key,
            },
        )
        .await?;
    Ok(Accepted(outcome))
}

// ---- connections ----------------------------------------------------------

pub(super) async fn list_connections(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<List<ExtensionConnection>, ApiError> {
    let mut connections = repository.list_extension_connections(&extension_id).await?;
    // A pending device code lets whoever enters it bind the connection to
    // their own account, so only operators who may authorize see it.
    if !state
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
        for connection in &mut connections {
            connection.device_user_code = None;
            connection.device_verification_uri = None;
        }
    }
    Ok(List(
        connections.into_iter().map(with_redirect_uri).collect(),
    ))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateConnectionRequest {
    connection: String,
    kind: String,
    display_name: String,
    grant_type: String,
    token_url: String,
    #[serde(default)]
    device_authorization_url: Option<String>,
    /// An authorization-code connection's provider authorization endpoint,
    /// for browser authorization.
    #[serde(default)]
    authorization_url: Option<String>,
    client_id: String,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    parameters: Option<Value>,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
}

fn bounded_text(value: &str, label: &str) -> Result<(), ApiError> {
    bounded_chars(value, label, MAX_CONNECTION_TEXT_BYTES)
}

/// Checks a connection field against its column's length limit, in
/// characters as the database counts them.
fn bounded_chars(value: &str, label: &str, max: usize) -> Result<(), ApiError> {
    if value.trim().is_empty() || value.chars().count() > max {
        return Err(ApiError::text_length(label, 1, max));
    }
    Ok(())
}

fn bounded_secret(value: Option<&String>, label: &str) -> Result<(), ApiError> {
    if value.is_some_and(|value| value.is_empty() || value.len() > MAX_SECRET_INPUT_BYTES) {
        return Err(ApiError::invalid_input(format!(
            "{label} must be 1-{MAX_SECRET_INPUT_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Checks a provider authorization endpoint. Only the operator's browser
/// visits it, so it needs no host permission, but it must be a plain HTTPS
/// URL: Attricat appends the request's query itself.
fn check_authorization_url(grant_type: &str, url: &str) -> Result<(), ApiError> {
    if grant_type != GrantType::AuthorizationCode.as_str() {
        return Err(ApiError::invalid_input(
            "authorization_url applies only to the authorization code grant".into(),
        ));
    }
    bounded_chars(url, "authorization_url", MAX_CONNECTION_URL_CHARS)?;
    url::Url::parse(url)
        .ok()
        .filter(|url| {
            url.scheme() == "https"
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
        .map(drop)
        .ok_or_else(|| {
            ApiError::unprocessable(
                ErrorCode::HttpsRequired,
                "authorization_url must be an HTTPS URL without query or fragment",
            )
            .with_details(serde_json::json!({ "field": "authorization_url" }))
        })
}

/// Adds the redirect URI an operator registers with the provider to an
/// authorization-code connection, when browser authorization is configured.
fn with_redirect_uri(mut connection: ExtensionConnection) -> ExtensionConnection {
    if connection.grant_type == GrantType::AuthorizationCode.as_str() {
        connection.redirect_uri =
            connections::oauth_callback().map(|callback| callback.redirect_uri.to_string());
    }
    connection
}

/// Checks a token or device endpoint against the kind's host permission,
/// whose configured host the installation's `configuration` names.
fn check_endpoint(
    manifest: &Manifest,
    configuration: &Value,
    rule_id: &str,
    url: &str,
) -> Result<(), ApiError> {
    bounded_chars(url, "endpoint URL", MAX_CONNECTION_URL_CHARS)?;
    let parsed = url::Url::parse(url).map_err(|_| {
        ApiError::unprocessable(ErrorCode::HttpsRequired, "endpoint URLs must be HTTPS URLs")
            .with_details(serde_json::json!({ "field": "endpoint_url" }))
    })?;
    if !manifest
        .host_permission(rule_id)
        .is_some_and(|rule| rule.allows_request_with_query(&parsed, "POST", configuration))
    {
        return Err(ApiError::invalid_input(
            "the endpoint is not covered by the connection kind's host permission".into(),
        ));
    }
    Ok(())
}

pub(super) async fn create_connection(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiJson(input): ApiJson<CreateConnectionRequest>,
) -> Result<Created<ExtensionConnection>, ApiError> {
    let installed = repository.installed_extension(&extension_id).await?;
    let manifest = installed_manifest(&installed.manifest)?;
    let kind = manifest
        .server
        .as_ref()
        .and_then(|server| server.connections.iter().find(|kind| kind.id == input.kind))
        .ok_or_else(|| ApiError::invalid_input("unknown connection kind".into()))?;
    if !valid_connection_key(&input.connection) {
        return Err(ApiError::invalid_input(
            "connection names are 1-128 letters, digits, '.', '_' or '-'".into(),
        ));
    }
    if !kind
        .grant_types
        .iter()
        .any(|grant| grant.as_str() == input.grant_type)
    {
        return Err(ApiError::invalid_input(
            "the connection kind does not support that grant type".into(),
        ));
    }
    bounded_chars(
        input.display_name.trim(),
        "display_name",
        MAX_CONNECTION_NAME_CHARS,
    )?;
    bounded_chars(&input.client_id, "client_id", MAX_CLIENT_ID_CHARS)?;
    if let Some(scope) = &input.scope {
        bounded_text(scope, "scope")?;
    }
    bounded_secret(input.client_secret.as_ref(), "client_secret")?;
    bounded_secret(input.refresh_token.as_ref(), "refresh_token")?;
    check_endpoint(
        &manifest,
        &installed.configuration,
        &kind.host_permission,
        &input.token_url,
    )?;
    let device_code = input.grant_type == GrantType::DeviceCode.as_str();
    match (&input.device_authorization_url, device_code) {
        (Some(url), true) => check_endpoint(
            &manifest,
            &installed.configuration,
            &kind.host_permission,
            url,
        )?,
        (None, true) => {
            return Err(ApiError::invalid_input(
                "the device code grant needs device_authorization_url".into(),
            ));
        }
        (Some(_), false) => {
            return Err(ApiError::invalid_input(
                "device_authorization_url applies only to the device code grant".into(),
            ));
        }
        (None, false) => {}
    }
    if let Some(url) = &input.authorization_url {
        check_authorization_url(&input.grant_type, url)?;
    }
    if input.grant_type == GrantType::ClientCredentials.as_str() && input.client_secret.is_none() {
        return Err(ApiError::invalid_input(
            "the client credentials grant needs client_secret".into(),
        ));
    }
    let parameters = input.parameters.unwrap_or_else(|| json!({}));
    bounded_parameters(&parameters)?;
    if let Some(schema) = &kind.parameters_schema {
        validate_schema(schema, &parameters)
            .map_err(|error| ApiError::invalid_input(error.to_string()))?;
    }
    let created = repository
        .create_extension_connection(NewExtensionConnection {
            extension_id,
            connection: input.connection,
            kind: input.kind,
            display_name: input.display_name.trim().to_owned(),
            grant_type: input.grant_type,
            host_permission_id: kind.host_permission.clone(),
            token_url: input.token_url,
            device_authorization_url: input.device_authorization_url,
            authorization_url: input.authorization_url,
            client_id: input.client_id,
            scope: input.scope,
            parameters,
            client_secret: input.client_secret,
            refresh_token: input.refresh_token,
        })
        .await?;
    Ok(Created(with_redirect_uri(created)))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateConnectionRequest {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    token_url: Option<String>,
    /// A device-code connection's authorization endpoint.
    #[serde(default)]
    device_authorization_url: Option<String>,
    /// An authorization-code connection's browser authorization endpoint;
    /// an empty string clears it.
    #[serde(default)]
    authorization_url: Option<String>,
    /// The requested scope; an empty string clears it.
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    parameters: Option<Value>,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
}

/// Connection parameters are an object of at most 16 KiB, so they always fit
/// the host calls that return them.
fn bounded_parameters(parameters: &Value) -> Result<(), ApiError> {
    if !parameters.is_object()
        || serde_json::to_vec(parameters)
            .map_or(true, |bytes| bytes.len() > MAX_CONNECTION_PARAMETERS_BYTES)
    {
        return Err(ApiError::invalid_input(
            "parameters must be an object of at most 16 KiB".into(),
        ));
    }
    Ok(())
}

pub(super) async fn update_connection(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<UpdateConnectionRequest>,
) -> Result<Json<ExtensionConnection>, ApiError> {
    let current = repository
        .extension_connection(&extension_id, &connection)
        .await?;
    let installed = repository.installed_extension(&extension_id).await?;
    let manifest = installed_manifest(&installed.manifest)?;
    if let Some(name) = &input.display_name {
        bounded_chars(name.trim(), "display_name", MAX_CONNECTION_NAME_CHARS)?;
    }
    if let Some(scope) = input.scope.as_ref().filter(|scope| !scope.is_empty()) {
        bounded_text(scope, "scope")?;
    }
    if let Some(url) = &input.token_url {
        check_endpoint(
            &manifest,
            &installed.configuration,
            &current.host_permission_id,
            url,
        )?;
    }
    if let Some(url) = &input.device_authorization_url {
        if current.grant_type != GrantType::DeviceCode.as_str() {
            return Err(ApiError::invalid_input(
                "device_authorization_url applies only to the device code grant".into(),
            ));
        }
        check_endpoint(
            &manifest,
            &installed.configuration,
            &current.host_permission_id,
            url,
        )?;
    }
    if let Some(url) = input
        .authorization_url
        .as_ref()
        .filter(|url| !url.is_empty())
    {
        check_authorization_url(&current.grant_type, url)?;
    }
    bounded_secret(input.client_secret.as_ref(), "client_secret")?;
    bounded_secret(input.refresh_token.as_ref(), "refresh_token")?;
    if let Some(parameters) = &input.parameters {
        bounded_parameters(parameters)?;
        if let Some(schema) = manifest.server.as_ref().and_then(|server| {
            server
                .connections
                .iter()
                .find(|kind| kind.id == current.kind)
                .and_then(|kind| kind.parameters_schema.as_ref())
        }) {
            validate_schema(schema, parameters)
                .map_err(|error| ApiError::invalid_input(error.to_string()))?;
        }
    }
    Ok(Json(with_redirect_uri(
        repository
            .update_extension_connection(
                &extension_id,
                &connection,
                ExtensionConnectionPatch {
                    display_name: input.display_name.map(|name| name.trim().to_owned()),
                    token_url: input.token_url,
                    device_authorization_url: input.device_authorization_url.map(Some),
                    authorization_url: input
                        .authorization_url
                        .map(|url| (!url.is_empty()).then_some(url)),
                    scope: input
                        .scope
                        .map(|scope| (!scope.is_empty()).then_some(scope)),
                    parameters: input.parameters,
                    client_secret: input.client_secret,
                    refresh_token: input.refresh_token,
                },
            )
            .await?,
    )))
}

pub(super) async fn delete_connection(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
) -> Result<NoContent, ApiError> {
    if repository
        .delete_extension_connection(&extension_id, &connection)
        .await?
    {
        Ok(NoContent)
    } else {
        Err(ApiError::not_found("extension connection"))
    }
}

pub(super) async fn start_device_authorization(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
) -> Result<Json<ExtensionConnection>, ApiError> {
    let installation = runtime_installation(&repository, &extension_id).await?;
    Ok(Json(with_redirect_uri(
        connections::start_device_authorization(&repository, &installation, &connection)
            .await
            .map_err(token_error)?,
    )))
}

pub(super) async fn poll_device_authorization(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
) -> Result<Json<ExtensionConnection>, ApiError> {
    let installation = runtime_installation(&repository, &extension_id).await?;
    Ok(Json(with_redirect_uri(
        connections::poll_device_authorization(&repository, &installation, &connection)
            .await
            .map_err(token_error)?,
    )))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct AuthorizationCodeRequest {
    code: String,
    redirect_uri: String,
    #[serde(default)]
    code_verifier: Option<String>,
}

pub(super) async fn exchange_authorization_code(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<AuthorizationCodeRequest>,
) -> Result<Json<ExtensionConnection>, ApiError> {
    bounded_text(&input.code, "code")?;
    bounded_text(&input.redirect_uri, "redirect_uri")?;
    if let Some(verifier) = &input.code_verifier {
        bounded_text(verifier, "code_verifier")?;
    }
    let installation = runtime_installation(&repository, &extension_id).await?;
    Ok(Json(with_redirect_uri(
        connections::exchange_authorization_code(
            &repository,
            &installation,
            &connection,
            &input.code,
            &input.redirect_uri,
            input.code_verifier.as_deref(),
        )
        .await
        .map_err(token_error)?,
    )))
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct BrowserAuthorization {
    /// Where to send the operator to approve the app at the provider.
    authorization_url: String,
}

/// Starts a browser authorization of an authorization-code connection. The
/// provider sends the operator back to the public OAuth callback, which
/// completes it only in this same signed-in browser session, so it cannot be
/// started with an API token.
pub(super) async fn start_browser_authorization(
    ScopedRepository(repository): ScopedRepository,
    session: Result<AuthenticatedSession, ApiError>,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
) -> Result<Json<BrowserAuthorization>, ApiError> {
    let AuthenticatedSession(session) = session.map_err(|_| {
        ApiError::invalid_input("start browser authorization from a signed-in browser".into())
    })?;
    let installation = runtime_installation(&repository, &extension_id).await?;
    let url = connections::start_browser_authorization(
        &repository,
        &installation,
        &connection,
        &connections::authorization_session_binding(session.as_bytes()),
    )
    .await
    .map_err(token_error)?;
    Ok(Json(BrowserAuthorization {
        authorization_url: url.into(),
    }))
}

/// The `authorization` outcomes the OAuth callback reports to the web app.
const AUTHORIZATION_CONNECTED: &str = "connected";
const AUTHORIZATION_FAILED: &str = "failed";
/// The state is unknown, used, expired or another session's.
const AUTHORIZATION_EXPIRED: &str = "expired";
/// The browser carries no session valid for the workspace.
const AUTHORIZATION_SIGNED_OUT: &str = "signed_out";

/// The provider's redirect after an operator approved or declined an app.
/// Providers may add parameters of their own, such as `iss` or `scope`.
#[derive(Deserialize, schemars::JsonSchema)]
pub(super) struct OAuthCallbackQuery {
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// `GET /public/extension-oauth/callback`, a public route. The single-use
/// `state` names the pending authorization and its workspace. The browser
/// must still carry the session that started it, valid for that workspace
/// and allowed to manage extensions; only then is the request taken and
/// the code exchanged with its PKCE verifier. The browser is sent back to
/// the extension's management page with `authorization=connected` or
/// `failed`, or to the extension list with `expired` (unknown, used, expired
/// or another session's state) or `signed_out` (no valid session). Failure
/// details are stored as the connection's last error, never put in the URL.
pub(super) async fn oauth_callback(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<OAuthCallbackQuery>,
    headers: HeaderMap,
) -> Result<RedirectResponse, ApiError> {
    let callback =
        connections::oauth_callback().ok_or_else(|| ApiError::not_found("OAuth callback"))?;
    let redirect = |extension_id: Option<&str>, connection: Option<&str>, outcome: &str| {
        let mut url = callback.return_base.clone();
        if let Some(extension_id) = extension_id {
            // Extension IDs are URL-safe: letters, digits, '.', '_' and '-'.
            url = url.join(extension_id).unwrap_or(url);
        }
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(connection) = connection {
                pairs.append_pair("connection", connection);
            }
            pairs.append_pair("authorization", outcome);
        }
        super::conditional::see_other(url.as_str())
    };
    let Some(oauth_state) = query
        .state
        .as_deref()
        .filter(|value| !value.is_empty() && value.len() <= MAX_OPAQUE_TOKEN_BYTES)
    else {
        return redirect(None, None, AUTHORIZATION_EXPIRED).map(RedirectResponse);
    };
    let digest = connections::authorization_state_digest(oauth_state);
    let Some((workspace_id, extension_id, connection)) = state
        .repository
        .resolve_extension_authorization_state(&digest)
        .await?
    else {
        return redirect(None, None, AUTHORIZATION_EXPIRED).map(RedirectResponse);
    };
    state
        .repository
        .ensure_workspace_not_suspended(workspace_id)
        .await?;
    // The callback is public, so the session is checked here as the
    // authorization layer would: live, for this workspace, and still allowed
    // to manage extensions. Nothing is changed for a browser without one.
    let Some(session) = auth::session_cookie_digest(&headers) else {
        return redirect(None, None, AUTHORIZATION_SIGNED_OUT).map(RedirectResponse);
    };
    let operator = match state.repository.validate_browser_session(&session).await? {
        Some(operator) if operator.workspace_id == workspace_id => operator,
        _ => return redirect(None, None, AUTHORIZATION_SIGNED_OUT).map(RedirectResponse),
    };
    if !state
        .repository
        .principal_may(
            AuthorizationActor {
                user_id: operator.user_id,
                token_id: None,
            },
            workspace_id,
            Permission::ExtensionsManage,
            None,
            None,
        )
        .await?
    {
        return redirect(None, None, AUTHORIZATION_SIGNED_OUT).map(RedirectResponse);
    }
    let binding = connections::authorization_session_binding(session.as_bytes());
    let repository = state.repository.for_workspace(workspace_id);
    let code = query
        .code
        .as_deref()
        .filter(|code| !code.is_empty() && code.len() <= MAX_CONNECTION_TEXT_BYTES);
    let installation = match runtime_installation(&repository, &extension_id).await {
        Err(error) if error.status().is_server_error() => return Err(error),
        installation => installation.ok(),
    };
    let failure = match (code, query.error.as_deref(), installation) {
        (Some(code), None, Some(installation)) => {
            match connections::complete_browser_authorization(
                &repository,
                &installation,
                &connection,
                oauth_state,
                &binding,
                code,
            )
            .await
            {
                Ok(Some(_)) => {
                    return redirect(
                        Some(&extension_id),
                        Some(&connection),
                        AUTHORIZATION_CONNECTED,
                    )
                    .map(RedirectResponse);
                }
                // Not pending for this session: change nothing.
                Ok(None) => {
                    return redirect(None, None, AUTHORIZATION_EXPIRED).map(RedirectResponse);
                }
                Err(error) => error.to_string(),
            }
        }
        (code, error, _) => {
            // The request is used up either way, so a replayed redirect
            // cannot complete it later. Another session's request stays.
            if repository
                .take_extension_authorization_request(&extension_id, &connection, &digest, &binding)
                .await?
                .is_none()
            {
                return redirect(None, None, AUTHORIZATION_EXPIRED).map(RedirectResponse);
            }
            if code.is_some() && error.is_none() {
                EXTENSION_UNAVAILABLE.to_owned()
            } else {
                // Only a short, plain error code from the provider is kept.
                let reason = error
                    .filter(|error| {
                        error.len() <= MAX_PROVIDER_ERROR_BYTES
                            && error
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                    })
                    .unwrap_or("invalid_response");
                format!("the provider did not authorize the app ({reason})")
            }
        }
    };
    repository
        .fail_extension_authorization(&extension_id, &connection, &failure)
        .await?;
    redirect(Some(&extension_id), Some(&connection), AUTHORIZATION_FAILED).map(RedirectResponse)
}

/// Obtains (or reuses) an access token, to check a connection.
pub(super) async fn test_connection(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, connection)): ApiPath<(String, String)>,
) -> Result<Json<ExtensionConnection>, ApiError> {
    let installation = runtime_installation(&repository, &extension_id).await?;
    connections::access_token(&repository, &installation, &connection)
        .await
        .map_err(token_error)?;
    Ok(Json(with_redirect_uri(
        repository
            .extension_connection(&extension_id, &connection)
            .await?,
    )))
}

// ---- request budgets ------------------------------------------------------

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct HostPermissionBudget {
    host_permission_id: String,
    declared: Option<RateLimit>,
    lowered: Option<LoweredBudget>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct LoweredBudget {
    requests: i32,
    per_seconds: i32,
}

pub(super) async fn list_budgets(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<List<HostPermissionBudget>, ApiError> {
    let installed = repository.installed_extension(&extension_id).await?;
    // The extension's page reads this while offering the way out of a release
    // this version can't read.
    let Ok(manifest) = installed_manifest(&installed.manifest) else {
        return Ok(List(Vec::new()));
    };
    let lowered = repository
        .extension_host_permission_budgets(&extension_id)
        .await?;
    Ok(List(
        manifest
            .host_permissions
            .iter()
            .chain(&manifest.optional_host_permissions)
            .map(|rule| HostPermissionBudget {
                host_permission_id: rule.id.clone(),
                declared: rule.rate_limit,
                lowered: lowered.iter().find(|(id, ..)| id == &rule.id).map(
                    |(_, requests, per_seconds)| LoweredBudget {
                        requests: *requests,
                        per_seconds: *per_seconds,
                    },
                ),
            })
            .collect(),
    ))
}

/// Lowers a rule's budget; it can never exceed the declared one.
pub(super) async fn set_budget(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, host_permission_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<LoweredBudget>,
) -> Result<NoContent, ApiError> {
    let installed = repository.installed_extension(&extension_id).await?;
    let manifest = installed_manifest(&installed.manifest)?;
    let rule = manifest
        .host_permission(&host_permission_id)
        .ok_or_else(|| ApiError::not_found("host permission"))?;
    let Some(declared) = rule.rate_limit else {
        return Err(ApiError::invalid_input(
            "only a rule with a declared budget can be lowered".into(),
        ));
    };
    if input.requests < 1
        || input.requests as u32 > MAX_RATE_LIMIT_REQUESTS
        || input.per_seconds < 1
        || input.per_seconds as u32 > MAX_RATE_LIMIT_SECONDS
        || u64::from(input.requests as u32) * u64::from(declared.per_seconds)
            > u64::from(declared.requests) * u64::from(input.per_seconds as u32)
    {
        return Err(ApiError::invalid_input(
            "a lowered budget must be positive and no higher than the declared one".into(),
        ));
    }
    repository
        .set_extension_host_permission_budget(
            &extension_id,
            &host_permission_id,
            Some((input.requests, input.per_seconds)),
        )
        .await?;
    crate::extension_runtime::forget_lowered_budget(
        repository.workspace_id(),
        &extension_id,
        &host_permission_id,
    );
    Ok(NoContent)
}

pub(super) async fn clear_budget(
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, host_permission_id)): ApiPath<(String, String)>,
) -> Result<NoContent, ApiError> {
    repository
        .set_extension_host_permission_budget(&extension_id, &host_permission_id, None)
        .await?;
    crate::extension_runtime::forget_lowered_budget(
        repository.workspace_id(),
        &extension_id,
        &host_permission_id,
    );
    Ok(NoContent)
}

// ---- resync ---------------------------------------------------------------

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ResyncRequest {
    idempotency_key: String,
    /// Only these records; otherwise every published record.
    #[serde(default)]
    record_ids: Option<Vec<Uuid>>,
    /// Only records with this export status on the job's connection.
    #[serde(default)]
    status: Option<String>,
}

/// Re-exports every published record of a job, or a filtered set, to its
/// destination. The component skips records whose content hash is unchanged.
pub(super) async fn resync_connector_job(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<ResyncRequest>,
) -> Result<Accepted<StartedRuns>, ApiError> {
    // The idempotency key covers the request's selection, not the records
    // a status resolves to now, so a retried request finds its run.
    let selection = match (&input.record_ids, &input.status) {
        (Some(ids), None) => Some(format!("records:{}", record_ids_selection(ids))),
        (None, Some(status)) => Some(format!("status:{status}")),
        _ => None,
    };
    let record_ids = match (input.record_ids, input.status) {
        (Some(_), Some(_)) => {
            return Err(ApiError::invalid_input(
                "filter a resync by record IDs or by status, not both".into(),
            ));
        }
        // The run selects each record once, as its idempotency key does.
        (Some(ids), None) => Some(sorted_record_ids(&ids)),
        (None, Some(status)) => {
            if ExportStatus::parse(&status).is_none() {
                return Err(ApiError::invalid_input("unknown export status".into()));
            }
            let job = repository
                .blueprint_connector_job(id)
                .await?
                .ok_or_else(|| ApiError::not_found("blueprint connector job"))?;
            let ids = repository
                .export_status_record_ids(
                    &job.extension_id,
                    job.connection.as_deref(),
                    &status,
                    job.blueprint_id,
                    MAX_CONNECTOR_RECORD_FILTER as i64,
                )
                .await?
                .ok_or_else(|| {
                    ApiError::invalid_input(format!(
                        "more than {MAX_CONNECTOR_RECORD_FILTER} records have this status; resync the whole job instead"
                    ))
                })?;
            if ids.is_empty() {
                return Ok(Accepted(StartedRuns {
                    run_ids: Vec::new(),
                }));
            }
            Some(ids)
        }
        (None, None) => None,
    };
    let runs = repository
        .resync_blueprint_connector_job(
            id,
            &input.idempotency_key,
            selection.as_deref(),
            record_ids,
        )
        .await?;
    Ok(Accepted(StartedRuns { run_ids: runs }))
}

// ---- preview --------------------------------------------------------------

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PreviewRequest {
    record_id: Uuid,
    #[serde(default)]
    connection: Option<String>,
}

/// Returns the destination payload an export would push for one record,
/// with any validation issues, without pushing it. The preview command runs
/// with the extension's catalog access, so it needs a caller who can read the
/// whole workspace, and only a connection of the export's kind.
pub(super) async fn preview_export(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    principal: AuthenticatedPrincipal,
    workspace: ActiveWorkspace,
    ApiPath((extension_id, export_id)): ApiPath<(String, String)>,
    ApiJson(input): ApiJson<PreviewRequest>,
) -> Result<Json<Value>, ApiError> {
    // Without a target only a workspace-wide grant matches, so the command
    // cannot read anything the caller could not.
    principal
        .require_workspace_permission(&state.repository, workspace.0, Permission::RecordsRead)
        .await?;
    let installation = runtime_installation(&repository, &extension_id).await?;
    // A preview is a client command, so it needs the same grant.
    if !installation.capability_grants.contains("client.commands") {
        return Err(ApiError::forbidden());
    }
    let server = installation
        .manifest
        .server
        .as_ref()
        .ok_or_else(|| ApiError::not_found("export destination"))?;
    let export = server
        .exports
        .iter()
        .find(|export| export.id == export_id)
        .ok_or_else(|| ApiError::not_found("export destination"))?;
    let command_id = export
        .preview_command
        .as_ref()
        .ok_or_else(|| ApiError::not_found("export preview"))?;
    let command = server
        .commands
        .iter()
        .find(|command| &command.id == command_id)
        .ok_or_else(|| ApiError::not_found("export preview"))?;
    if let Some(connection) = &input.connection {
        let found = repository
            .extension_connection(&extension_id, connection)
            .await?;
        if export
            .connection
            .as_ref()
            .is_none_or(|kind| *kind != found.kind)
        {
            return Err(ApiError::invalid_input(
                "the connection is not a destination of this export".into(),
            ));
        }
    }
    let payload = json!({
        "export_id": export_id,
        "record_id": input.record_id,
        "connection": input.connection,
    });
    let response = state
        .extension_runtime
        .invoke_command(
            &installation,
            repository.for_extension(&extension_id),
            crate::extension_runtime::ExtensionHook::ExportPreview,
            &command.handler,
            &payload.to_string(),
            &crate::extension_runtime::Viewer::default(),
            command.max_response_bytes,
        )
        .await
        .map_err(|_| {
            tracing::warn!(extension = %extension_id, export = %export_id, "export preview failed");
            ApiError::service_unavailable("export preview failed")
        })?;
    let response: Value = serde_json::from_str(&response)
        .map_err(|_| ApiError::service_unavailable("export preview returned invalid JSON"))?;
    validate_schema(&command.response_schema, &response)
        .map_err(|_| ApiError::service_unavailable("export preview returned invalid data"))?;
    Ok(Json(response))
}

// ---- public file links ----------------------------------------------------

/// Serves a file through an extension-issued public link. The link stays
/// valid only while it is unexpired and unrevoked, the extension is enabled
/// with `attricat.files.public_links` and `attricat.files.read`, and the live record it was issued for
/// still references the file.
pub(super) async fn public_file(
    State(state): State<AppState>,
    ApiPath(token): ApiPath<String>,
    headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    if token.is_empty() || token.len() > MAX_OPAQUE_TOKEN_BYTES {
        return Err(ApiError::not_found("file"));
    }
    let digest = hex::encode(Sha256::digest(token.as_bytes()));
    let Some((workspace_id, file_id, extension_id, record_id)) = state
        .repository
        .resolve_extension_file_link(&digest)
        .await?
    else {
        return Err(ApiError::not_found("file"));
    };
    state
        .repository
        .ensure_workspace_not_suspended(workspace_id)
        .await?;
    let repository = state.repository.for_workspace(workspace_id);
    let installed = match repository.installed_extension(&extension_id).await {
        Ok(installed) => installed,
        Err(RepositoryError::NotFound(_)) => return Err(ApiError::not_found("file")),
        Err(error) => return Err(error.into()),
    };
    let allowed = repository
        .runtime_extension_installation(&extension_id, installed.installed_release_id)
        .await?
        // A link keeps needing every grant it was issued under.
        .is_some_and(|installation| {
            crate::repository::PUBLIC_FILE_LINK_GRANTS
                .iter()
                .all(|grant| installation.capability_grants.contains(*grant))
        });
    if !allowed
        || !repository
            .file_read_targets(file_id)
            .await?
            .iter()
            .any(|target| target.record_id == record_id)
    {
        return Err(ApiError::not_found("file"));
    }
    let file = repository.file_object(file_id, None).await?;
    super::files::download(&state, file, &headers)
        .await
        .map(FileResponse)
}

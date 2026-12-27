//! Stored client modules, development builds and extension-produced downloads.

use super::*;
use crate::http::openapi::FileResponse;
use axum::response::NoContent;

/// Extension-chosen media must never run as active content on the API origin.
pub(in super::super) const SANDBOXED_CONTENT_POLICY: &str = "sandbox; default-src 'none'";

/// Opens a stored object as a response body; the messages name the resource
/// when storage is unavailable or the object cannot be read.
pub(in super::super) async fn stored_object_body(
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
            ObjectStoreError::Unavailable
            | ObjectStoreError::UntrustedCertificate
            | ObjectStoreError::TimedOut(_) => ApiError::service_unavailable(unavailable),
            ObjectStoreError::NotFound | ObjectStoreError::Operation(_) => {
                ApiError::internal(unreadable)
            }
        })?;
    Ok(Body::from_stream(object.stream))
}

/// An extension-produced file as an inert download. Its media type is
/// extension-controlled, so a browser must never render it (e.g. `text/html`
/// or SVG) as active content on the API origin.
pub(in super::super) fn sandboxed_download(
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
pub(in super::super) async fn dev_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiBytes(bundle): ApiBytes,
) -> Result<NoContent, ApiError> {
    if !state.devtools_enabled {
        return Err(ApiError::not_found("extension development build"));
    }
    if bundle.is_empty() || bundle.len() > MAX_NATIVE_ARTIFACT_BYTES {
        return Err(ApiError::invalid_input(format!(
            "a development build must have 1-{MAX_NATIVE_ARTIFACT_BYTES} bytes"
        )));
    }
    let (release_id, _) = repository.extension_native_artifact(&extension_id).await?;
    let revision = store_dev_artifact(&state, release_id, bundle).await?;
    repository
        .record_extension_dev_artifact(release_id, &revision)
        .await?;
    Ok(NoContent)
}

/// Stores a development build beside its release and returns its revision,
/// the digest of its bytes.
async fn store_dev_artifact(
    state: &AppState,
    release_id: Uuid,
    bytes: Bytes,
) -> Result<String, ApiError> {
    let revision = hex::encode(Sha256::digest(&bytes));
    state
        .object_store
        .put(
            &dev_artifact_key(release_id, &revision),
            StoredObject {
                bytes,
                content_type: None,
            },
        )
        .await
        .map_err(|_| ApiError::service_unavailable("extension artifact storage is unavailable"))?;
    Ok(revision)
}

/// How a WebAssembly component begins: the magic number, then the version and
/// layer that distinguish it from a core module.
const WASM_COMPONENT_PREAMBLE: [u8; 8] = *b"\0asm\x0d\0\x01\0";

/// Replaces an installed release's server component with a development build,
/// so `acli extension dev` can hot-swap it without a new upload or new grants.
/// Only a server running with `ATTRICAT_DEVTOOLS` accepts it.
pub(in super::super) async fn dev_server_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    ApiBytes(component): ApiBytes,
) -> Result<NoContent, ApiError> {
    if !state.devtools_enabled {
        return Err(ApiError::not_found("extension development build"));
    }
    if !component.starts_with(&WASM_COMPONENT_PREAMBLE) {
        return Err(ApiError::invalid_input(
            "a development server build must be a WebAssembly component".into(),
        ));
    }
    let release_id = repository.extension_server_release(&extension_id).await?;
    let revision = store_dev_artifact(&state, release_id, component).await?;
    repository
        .record_extension_dev_server_artifact(release_id, &revision)
        .await?;
    Ok(NoContent)
}

pub(in super::super) async fn artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath((extension_id, contribution_id)): ApiPath<(String, String)>,
    request_headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    let contribution = repository
        .client_extension_contribution(&extension_id, &contribution_id)
        .await
        .map_err(ApiError::from)?;
    contribution_module_response(&state, &request_headers, contribution)
        .await
        .map(FileResponse)
}

/// A contribution's stored client module.
async fn contribution_module_response(
    state: &AppState,
    request_headers: &HeaderMap,
    contribution: ClientExtensionContribution,
) -> Result<Response, ApiError> {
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
    client_module_response(
        state,
        request_headers,
        &tag,
        "extension artifact tag is invalid",
        &artifact_key,
    )
    .await
}

/// The installation's configuration editor, in any installation state; 404
/// when the release declares none, so the page keeps its JSON editor.
pub(in super::super) async fn configuration_editor(
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
) -> Result<Json<RuntimeContribution>, ApiError> {
    repository
        .extension_configuration_editor(&extension_id)
        .await?
        .map(|editor| Json(runtime_contribution(editor)))
        .ok_or_else(|| ApiError::not_found("extension configuration editor"))
}

/// The configuration editor's native Worker bundle.
pub(in super::super) async fn configuration_editor_artifact(
    State(state): State<AppState>,
    ScopedRepository(repository): ScopedRepository,
    ApiPath(extension_id): ApiPath<String>,
    request_headers: HeaderMap,
) -> Result<FileResponse, ApiError> {
    let editor = repository
        .extension_configuration_editor(&extension_id)
        .await?
        .ok_or_else(|| ApiError::not_found("extension configuration editor"))?;
    contribution_module_response(&state, &request_headers, editor)
        .await
        .map(FileResponse)
}

/// A stored client module, revalidated against its release-scoped `tag`.
pub(in super::super) async fn client_module_response(
    state: &AppState,
    request_headers: &HeaderMap,
    tag: &str,
    invalid_tag: &'static str,
    artifact_key: &str,
) -> Result<Response, ApiError> {
    let etag = conditional::entity_tag(tag).ok_or_else(|| ApiError::internal(invalid_tag))?;
    if conditional::not_modified(request_headers, &etag) {
        return Ok(conditional::not_modified_response(
            etag,
            conditional::REVALIDATE,
        ));
    }
    let body = stored_object_body(
        state,
        artifact_key,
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

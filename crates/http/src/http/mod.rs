mod agent_settings;
mod agents;
mod audit;
mod audit_events;
mod auth;
mod blueprints;
mod catalog_reset;
mod cli_login;
mod client_config;
mod conditional;
mod contexts;
mod data_health;
mod demo;
mod error;
mod event_deliveries;
mod extension_exports;
mod extension_failures;
mod extension_field_notes;
mod extension_form_assist;
mod extension_questions;
mod extension_registries;
mod extension_runs;
mod extension_secrets;
mod extension_webhooks;
mod extensions;
mod extractors;
mod files;
mod identity_providers;
mod lexicon;
mod members;
mod multipart_limit;
mod notifications;
mod oidc;
mod openapi;
mod operator;
mod operator_solution_packs;
mod page_cursor;
mod pagination;
mod presentation_assets;
mod record_comments;
mod record_controls;
mod record_events;
mod record_imports;
mod record_reads;
mod records;
mod reusable_attributes;
mod roles;
mod routes;
mod rules;
mod saved_views;
mod sessions;
mod sign_in_metrics;
mod solution_pack_catalog;
mod solution_pack_installs;
mod solution_packs;
mod streams;
mod system;
mod tag_colors;
mod teams;
mod tokens;
mod two_step;
mod workflows;
mod workspace_exports;
mod workspace_navigation;
mod workspace_usage;

use self::error::ApiError;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    agents::AgentProviderConfig,
    extension_registry::{GitHubRegistry, GitHubRepository},
    extension_runtime::ExtensionRuntime,
    extensions::MAX_EXTENSION_ARCHIVE_BYTES,
    file_access::FileAccessPolicy,
    mail::MailDelivery,
    repository::SystemRepository,
    solution_pack_extensions::OfficialExtensionReleases,
    solution_pack_installs::SolutionPackReleases,
    solution_packs::MAX_SOLUTION_PACK_ARCHIVE_BYTES,
    storage::ObjectStore,
    telemetry::{PROMETHEUS_CONTENT_TYPE, register_request_timing, unregister_request_timing},
};
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use metrics_exporter_prometheus::PrometheusHandle;
use tokio::sync::Semaphore;
use tower_http::{
    catch_panic::CatchPanicLayer,
    services::{ServeDir, ServeFile},
};
use tracing::{Instrument, field::Empty};
use uuid::Uuid;

mod timing;

pub(crate) use timing::{MILLIS_PER_SECOND, RequestTiming};
use timing::{SERVER_TIMING, canonical_route, server_timing};

#[derive(Clone)]
pub struct AppState {
    pub repository: SystemRepository,
    pub agent_provider: Option<AgentProviderConfig>,
    pub registry: Arc<GitHubRegistry>,
    pub official_registry: GitHubRepository,
    /// Release source for extensions that solution packs install.
    pub official_extension_releases: Arc<dyn OfficialExtensionReleases>,
    /// The solution packs the official registry lists, and their archives.
    pub solution_pack_releases: Arc<dyn SolutionPackReleases>,
    /// Storage is injected at startup so future file routes never construct a
    /// provider client from request data.
    pub object_store: Arc<dyn ObjectStore>,
    pub extension_runtime: ExtensionRuntime,
    pub file_access_policy: Arc<dyn FileAccessPolicy>,
    pub mail_delivery: Arc<dyn MailDelivery>,
    pub password_reset_url: String,
    pub workspace_invitation_url: String,
    pub workspace_onboarding_url: String,
    /// The web page where a signed-in person approves a command-line login.
    pub cli_login_url: url::Url,
    pub metrics: PrometheusHandle,
    // Preview expansion is request-controlled, so these limits keep cyclic or
    // high-cardinality relationship graphs from turning one read into an
    // unbounded amount of database work.
    pub max_preview_relationship_depth: u8,
    pub max_preview_relationship_items: u32,
    pub max_record_page_size: u32,
    pub max_incoming_relationship_page_size: u32,
    pub max_relationship_facet_nodes: u32,
    /// Independently enforced while multipart fields stream to temporary storage.
    pub max_upload_file_bytes: u64,
    pub max_upload_files: usize,
    pub data_health_cache_ttl_seconds: u64,
    pub data_health_cache: DataHealthCache,
    /// Form assist calls running per workspace.
    pub form_assist_permits: FormAssistPermits,
    pub session_cookie_secure: bool,
    pub allow_trusted_headers: bool,
    /// Bounds in-flight requests before expensive extractors or handlers run.
    pub request_permits: Arc<Semaphore>,
    pub request_timeout: Duration,
    /// Separate admission for response bodies that outlive handler execution.
    pub stream_control: StreamControl,
    /// Admission for record change streams, kept apart from `stream_control`
    /// so open record pages cannot crowd out agent run streams.
    pub record_stream_control: StreamControl,
    pub readiness_permits: Arc<Semaphore>,
    pub default_body_limit: usize,
    /// Enables sanitized development-only timing phases for the Explorer.
    pub devtools_enabled: bool,
    /// A public demo: actions that could lock visitors out are refused.
    pub demo_mode: bool,
    /// Allows setup-only operations, such as the catalog reset, that would
    /// destroy data a deployment in use needs.
    pub setup_mode: bool,
    /// Single sign-on settings; workspaces cannot sign in through a provider
    /// without them.
    pub oidc: Option<OidcSettings>,
    /// The header a trusted reverse proxy puts the client's address in.
    /// Sign-in attempts and sign-on starts are limited per client only when
    /// this says who that is.
    pub client_ip_header: Option<axum::http::HeaderName>,
    /// Enables the operator API when set.
    pub operator_token: Option<OperatorToken>,
    /// The packs the operator API can install; empty without
    /// `SOLUTION_PACK_CATALOG_DIR`.
    pub solution_pack_catalog: SolutionPackCatalog,
    /// The workspace the deployment configures, which the operator cannot
    /// delete: startup needs it.
    pub bootstrap_workspace_id: Uuid,
    /// The `api_metrics_token` secret. `/metrics` stays closed without it.
    pub metrics_token: Option<OperatorToken>,
    /// Seeded per-role accounts that the web sign-in offers to pre-fill.
    pub sample_logins: Option<SampleLogins>,
    /// Public settings the web app loads before it renders.
    pub client_config: ClientConfig,
    pub build_info: BuildInfo,
    /// Compiled SPA directory served outside `/api`; production images set
    /// it to the Vite output.
    pub web_dist_dir: Option<String>,
}

pub use self::data_health::DataHealthCache;
pub use self::extension_form_assist::FormAssistPermits;
pub use self::operator::OperatorToken;
pub use self::solution_pack_catalog::{SOLUTION_PACK_CATALOG_FILE, SolutionPackCatalog};

impl OidcSettings {
    /// The redirect URI a workspace registers with its provider. Each has its
    /// own, so a provider only ever returns a code to the workspace whose client
    /// it belongs to. With a shared one, a workspace administrator's provider
    /// could relay a browser to another workspace's client and receive that
    /// code at its own token endpoint.
    pub fn redirect_uri(&self, workspace_id: Uuid) -> String {
        format!(
            "{}/{workspace_id}",
            self.callback_url.as_str().trim_end_matches('/')
        )
    }
}

/// Deployment-wide OpenID Connect settings.
#[derive(Clone)]
pub struct OidcSettings {
    /// The externally reachable `/api/auth/oidc/callback`, below which each
    /// workspace has its own redirect URI.
    pub callback_url: url::Url,
    /// Hosts of internal providers, exempt from the outbound check that
    /// otherwise refuses non-public addresses. Workspace administrators
    /// supply issuers, so only the operator can widen this.
    pub allowed_private_hosts: Arc<[String]>,
    /// PEM certificates trusted for provider connections beyond the system
    /// roots, for a provider behind a corporate CA.
    pub extra_root_certificates_pem: Option<Arc<[u8]>>,
    pub starting_metadata: oidc::StartingMetadataCache,
}
pub use self::client_config::{ClientConfig, FaroClientConfig, FaroConfig, InterfaceLanguage};
pub use self::sessions::{SampleAccount, SampleLogins};
pub use self::streams::StreamControl;
pub use self::system::BuildInfo;

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
/// Request body headroom for the plan form fields sent beside the archive.
const SOLUTION_PACK_PLAN_FIELDS_BYTES: usize = 128 * 1024;
/// Concurrent archive decompression/validation jobs, each of which can expand
/// to hundreds of MiB.
const MAX_CONCURRENT_ARCHIVE_WORK: usize = 2;

// Request admission alone cannot bound archive work: timed-out requests leave
// spawn_blocking threads running.
static ARCHIVE_WORK: Semaphore = Semaphore::const_new(MAX_CONCURRENT_ARCHIVE_WORK);

/// Runs archive decompression and validation off the async workers, retaining
/// its memory/CPU admission permit until the blocking work actually finishes.
/// A panic in `work` is re-raised here, exactly as if it had run inline.
pub(crate) async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    let permit = ARCHIVE_WORK
        .acquire()
        .await
        .expect("archive semaphore is never closed");
    run_blocking_with_permit(permit, work).await
}

async fn run_blocking_with_permit<T: Send + 'static>(
    permit: tokio::sync::SemaphorePermit<'static>,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    match tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

async fn request_limits(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let Ok(_permit) = state.request_permits.clone().try_acquire_owned() else {
        return ApiError::service_unavailable("server is at request capacity").into_response();
    };
    match tokio::time::timeout(state.request_timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_) => ApiError::request_timeout().into_response(),
    }
}

pub fn router(state: AppState) -> Router {
    let probes = Router::new()
        .route("/metrics", get(metrics))
        .route("/health", get(data_health::liveness))
        .route("/health/live", get(data_health::liveness))
        .route("/health/ready", get(data_health::readiness))
        .with_state(state.clone());
    let api = openapi::routes_without_description(routes::member_routes())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::authorize,
        ))
        // Added after the layer above, so member authorization does not wrap
        // these routes; they carry their own operator check.
        .merge(operator::routes(state.clone()))
        .with_state(state.clone())
        .layer(axum::extract::DefaultBodyLimit::max(
            state.default_body_limit,
        ))
        .layer(CatchPanicLayer::custom(panic_response))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            request_limits,
        ))
        // Probes do not compete with ordinary request admission. Readiness
        // has its own bounded budget and dependency deadlines.
        .merge(probes.clone())
        .layer(middleware::from_fn_with_state(state.clone(), server_timing));

    let web_dist = state.web_dist_dir.clone();
    let web_dist = web_dist
        .as_deref()
        .map(str::trim)
        .filter(|dist| !dist.is_empty());
    mount(
        api,
        probes.layer(middleware::from_fn_with_state(state, server_timing)),
        web_dist,
    )
}

/// The API lives below `/api` only, so it never shares a path with a
/// client-side route such as `/records/{id}`. Health probes also answer at
/// the root for load balancers and container checks, and every other path
/// belongs to the web app when one is served.
fn mount(api: Router, probes: Router, web_dist: Option<&str>) -> Router {
    let app = Router::new()
        .nest("/api", api.fallback(api_route_not_found))
        .merge(probes);
    // After the web app, so its pages carry the headers too: a layer does not
    // cover a fallback added later.
    match web_dist {
        Some(web_dist) => app.fallback_service(web_app(web_dist)),
        None => app,
    }
    .layer(middleware::from_fn(security_headers))
}

/// An unknown API path must not fall through to the web app's `200 OK`.
async fn api_route_not_found() -> ApiError {
    ApiError::not_found("route")
}

/// Headers that hold for every response, whatever a proxy adds. HTTPS, and so
/// HSTS, ends at the proxy.
async fn security_headers(
    request: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::X_CONTENT_TYPE_OPTIONS,
        axum::http::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::REFERRER_POLICY,
        axum::http::HeaderValue::from_static("same-origin"),
    );
    // File and extension responses set a stricter policy of their own.
    headers
        .entry(axum::http::header::CONTENT_SECURITY_POLICY)
        .or_insert(axum::http::HeaderValue::from_static(
            "frame-ancestors 'none'",
        ));
    response
}

/// Serves the compiled web app. Paths without a file are client-side routes,
/// so they receive `index.html` with `200 OK`; `not_found_service` would send
/// the same page as a 404, which monitors, proxies, and crawlers treat as broken.
fn web_app(web_dist: &str) -> ServeDir<ServeFile> {
    ServeDir::new(web_dist).fallback(ServeFile::new(format!("{web_dist}/index.html")))
}

/// A handler panic becomes a logged JSON 500 instead of an aborted connection,
/// so clients get a response and request metrics record the failure.
fn panic_response(panic: Box<dyn std::any::Any + Send + 'static>) -> Response {
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("non-string panic payload");
    tracing::error!(panic = message, "request handler panicked");
    ApiError::internal("internal server error").into_response()
}

/// Metrics describe the whole process, across workspaces, so they answer to a
/// deployment secret and never to a workspace's session or token. Without the
/// secret nobody can read them.
async fn metrics(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let authorized = state.metrics_token.as_ref().is_some_and(|token| {
        auth::bearer_credentials(&headers).is_some_and(|supplied| token.matches(supplied))
    });
    if !authorized {
        return ApiError::unauthenticated().into_response();
    }
    (
        [(header::CONTENT_TYPE, PROMETHEUS_CONTENT_TYPE)],
        state.metrics.render(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERMIT_RELEASE_TIMEOUT: Duration = Duration::from_secs(2);

    #[test]
    fn handler_panics_become_json_internal_errors() {
        for payload in [
            Box::new("static") as Box<dyn std::any::Any + Send>,
            Box::new(String::from("owned")),
            Box::new(7_u8),
        ] {
            let response = panic_response(payload);
            assert_eq!(
                response.status(),
                axum::http::StatusCode::INTERNAL_SERVER_ERROR
            );
            assert_eq!(response.headers()["content-type"], "application/json");
        }
    }

    #[tokio::test]
    async fn cancelled_archive_requests_keep_blocking_work_bounded() {
        static PERMITS: Semaphore = Semaphore::const_new(1);
        let permit = PERMITS.acquire().await.unwrap();
        let (started, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let task = tokio::spawn(run_blocking_with_permit(permit, move || {
            started.send(()).unwrap();
            blocked.recv().unwrap();
        }));
        waiting.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(PERMITS.try_acquire().is_err());
        release.send(()).unwrap();
        let _permit = tokio::time::timeout(PERMIT_RELEASE_TIMEOUT, PERMITS.acquire())
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn web_app_serves_client_routes_as_index_with_ok() {
        use tower::ServiceExt;

        let dist = std::env::temp_dir().join(format!("web-dist-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dist.join("assets")).unwrap();
        std::fs::write(dist.join("index.html"), "<!doctype html>index").unwrap();
        std::fs::write(dist.join("assets/app.js"), "app").unwrap();

        for (path, body) in [
            ("/", "<!doctype html>index"),
            ("/login", "<!doctype html>index"),
            ("/records/123/edit", "<!doctype html>index"),
            ("/assets/app.js", "app"),
        ] {
            let request = axum::http::Request::builder()
                .uri(path)
                .body(axum::body::Body::empty())
                .unwrap();
            let response = web_app(dist.to_str().unwrap())
                .oneshot(request)
                .await
                .unwrap();
            assert_eq!(response.status(), axum::http::StatusCode::OK, "{path}");
            let bytes = axum::body::to_bytes(axum::body::Body::new(response.into_body()), 1024)
                .await
                .unwrap();
            assert_eq!(bytes, body.as_bytes(), "{path}");
        }

        std::fs::remove_dir_all(dist).unwrap();
    }

    #[tokio::test]
    async fn api_lives_below_api_and_client_routes_receive_the_web_app() {
        use axum::http::StatusCode;
        use tower::ServiceExt;

        let dist = std::env::temp_dir().join(format!("web-dist-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("index.html"), "<!doctype html>index").unwrap();
        let api = Router::new()
            .route("/records/{record_id}", get(|| async { "record json" }))
            .route("/health", get(|| async { "ok" }));
        let probes = Router::new().route("/health", get(|| async { "ok" }));

        let served = mount(api.clone(), probes.clone(), Some(dist.to_str().unwrap()));
        for (path, status, body) in [
            ("/api/records/123", StatusCode::OK, "record json"),
            ("/api/health", StatusCode::OK, "ok"),
            ("/health", StatusCode::OK, "ok"),
            // Client-side routes that the API also has below `/api`.
            ("/records/123", StatusCode::OK, "<!doctype html>index"),
            ("/login", StatusCode::OK, "<!doctype html>index"),
        ] {
            assert_response(&served, path, status, body).await;
        }

        // Without a web build, only the API and probes answer.
        let api_only = mount(api, probes, None);
        assert_response(&api_only, "/api/records/123", StatusCode::OK, "record json").await;
        assert_response(&api_only, "/health", StatusCode::OK, "ok").await;
        assert_response(&api_only, "/records/123", StatusCode::NOT_FOUND, "").await;

        std::fs::remove_dir_all(dist).unwrap();

        async fn assert_response(app: &Router, path: &str, status: StatusCode, body: &str) {
            let response = app
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(path)
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{path}");
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(bytes, body.as_bytes(), "{path}");
        }
    }
}

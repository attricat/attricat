mod agent_settings;
mod agents;
mod audit;
mod audit_events;
mod auth;
mod blueprints;
mod catalog_reset;
mod client_config;
mod conditional;
mod contexts;
mod data_health;
mod error;
mod event_deliveries;
mod extension_exports;
mod extension_failures;
mod extension_field_notes;
mod extension_form_assist;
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
mod operator;
mod page_cursor;
mod pagination;
mod presentation_assets;
mod record_comments;
mod record_controls;
mod record_reads;
mod records;
mod reusable_attributes;
mod roles;
mod rules;
mod saved_views;
mod sessions;
mod sign_in_metrics;
mod solution_packs;
mod streams;
mod system;
mod tag_colors;
mod teams;
mod tokens;
mod workflows;
mod workspace_navigation;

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
    routing::{get, post, put},
};
use metrics_exporter_prometheus::PrometheusHandle;
use tokio::sync::Semaphore;
use tower_http::{
    catch_panic::CatchPanicLayer,
    services::{ServeDir, ServeFile},
};
use tracing::{Instrument, field::Empty};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub repository: SystemRepository,
    pub agent_provider: Option<AgentProviderConfig>,
    pub registry: Arc<GitHubRegistry>,
    pub official_registry: GitHubRepository,
    /// Release source for extensions that solution packs install.
    pub official_extension_releases: Arc<dyn OfficialExtensionReleases>,
    /// Storage is injected at startup so future file routes never construct a
    /// provider client from request data.
    pub object_store: Arc<dyn ObjectStore>,
    pub extension_runtime: ExtensionRuntime,
    pub file_access_policy: Arc<dyn FileAccessPolicy>,
    pub mail_delivery: Arc<dyn MailDelivery>,
    pub password_reset_url: String,
    pub workspace_invitation_url: String,
    pub workspace_onboarding_url: String,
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
    /// Enables the operator API when set.
    pub operator_token: Option<OperatorToken>,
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
    /// The header a trusted reverse proxy puts the client's address in. Sign-on
    /// starts are rate limited per client only when this says who that is.
    pub client_ip_header: Option<axum::http::HeaderName>,
    pub starting_metadata: oidc::StartingMetadataCache,
}
pub use self::client_config::{ClientConfig, FaroClientConfig, FaroConfig, InterfaceLanguage};
pub use self::sessions::{SampleAccount, SampleLogins};
pub use self::streams::StreamControl;
pub use self::system::BuildInfo;

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
const REQUEST_ID_HEADER: &str = "x-request-id";
const SERVER_TIMING: HeaderName = HeaderName::from_static("server-timing");
pub(crate) const MILLIS_PER_SECOND: f64 = 1_000.0;
/// Request body headroom for the plan form fields sent beside the archive.
const SOLUTION_PACK_PLAN_FIELDS_BYTES: usize = 128 * 1024;
/// Concurrent archive decompression/validation jobs, each of which can expand
/// to hundreds of MiB.
const MAX_CONCURRENT_ARCHIVE_WORK: usize = 2;

const TIMING_PHASES: [&str; 4] = ["candidate", "page", "related", "serialize"];
/// Only Explorer requests publish development SQL and phase breakdowns.
/// Other API responses retain the standard aggregate `app` timing.
const EXPLORER_TIMING_ROUTES: [&str; 2] = [
    "/v1/records/search",
    "/v1/records/facets/relationship-tree/children",
];
/// SQL breakdowns are limited to Explorer result and facet retrieval.
const SQL_TIMING_LABELS: [&str; 3] = ["relationship-facet", "records-page", "table-values-hydrate"];

/// Request-local, aggregate timings. Its API only permits fixed metric names,
/// so headers cannot accidentally contain SQL, identifiers, parameters, or bodies.
#[derive(Clone)]
pub(crate) struct RequestTiming {
    enabled: bool,
    phases: Arc<std::sync::Mutex<Vec<(&'static str, f64)>>>,
    sql: Arc<std::sync::Mutex<SqlTiming>>,
}

#[derive(Default)]
struct SqlTiming {
    duration_ms: f64,
    queries: u32,
    labels: HashMap<&'static str, (f64, u32)>,
}

impl RequestTiming {
    fn new(enabled: bool) -> Self {
        Self {
            enabled,
            phases: Arc::new(std::sync::Mutex::new(Vec::new())),
            sql: Arc::new(std::sync::Mutex::new(SqlTiming::default())),
        }
    }

    pub(super) fn record(&self, phase: &'static str, started: Instant) {
        if !self.enabled || !TIMING_PHASES.contains(&phase) {
            return;
        }
        self.phases
            .lock()
            .expect("timing lock is not poisoned")
            .push((phase, elapsed_ms(started)));
    }

    pub(crate) fn record_sql(&self, label: Option<&str>, duration_ms: f64) {
        if !self.enabled {
            return;
        }
        let Some(label) = label.and_then(|request_label| {
            SQL_TIMING_LABELS
                .iter()
                .find(|allowed| **allowed == request_label)
        }) else {
            return;
        };
        let mut sql = self.sql.lock().expect("timing lock is not poisoned");
        sql.duration_ms += duration_ms;
        sql.queries += 1;
        let entry = sql.labels.entry(*label).or_default();
        entry.0 += duration_ms;
        entry.1 += 1;
    }

    fn server_timing(&self) -> String {
        let mut timings = self
            .phases
            .lock()
            .expect("timing lock is not poisoned")
            .iter()
            .map(|(phase, duration)| format!("{phase};dur={duration:.2}"))
            .collect::<Vec<_>>();
        let sql = self.sql.lock().expect("timing lock is not poisoned");
        if sql.queries > 0 {
            timings.push(format!(
                "sql;dur={:.2};desc=queries-{}",
                sql.duration_ms, sql.queries
            ));
            for label in SQL_TIMING_LABELS {
                if let Some((duration, queries)) = sql.labels.get(label) {
                    timings.push(format!(
                        "sql-{label};dur={duration:.2};desc=queries-{queries}"
                    ));
                }
            }
        }
        timings.join(", ")
    }
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * MILLIS_PER_SECOND
}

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

fn canonical_route(route: &str) -> &str {
    route
        .strip_prefix("/api")
        .filter(|suffix| suffix.starts_with('/'))
        .unwrap_or(route)
}

fn request_id(request: &axum::extract::Request) -> Uuid {
    request
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Uuid>().ok())
        .unwrap_or_else(Uuid::new_v4)
}

/// The method as a metric label. Clients can send any method name, and every
/// distinct label value is a series kept for the life of the process.
fn method_label(method: &axum::http::Method) -> &'static str {
    use axum::http::Method;
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "other",
    }
}

async fn server_timing(
    State(state): State<AppState>,
    mut request: axum::extract::Request,
    next: Next,
) -> Response {
    let method = method_label(request.method());
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|path| canonical_route(path.as_str()).to_owned())
        .unwrap_or_else(|| "unmatched".to_owned());
    // Use one validated ID for the response, request logs, and mutation audits.
    let request_id = request_id(&request);
    let timing = RequestTiming::new(
        state.devtools_enabled && EXPLORER_TIMING_ROUTES.contains(&route.as_str()),
    );
    request.extensions_mut().insert(request_id);
    request.extensions_mut().insert(timing.clone());
    let span = tracing::info_span!(
        "http.request",
        method = %method,
        route = %route,
        request_id = %request_id,
        status = Empty,
        duration_ms = Empty
    );
    // Spans have no ID when tracing is disabled (including some integration-test
    // subscribers). Timing remains optional in that case.
    let timing_span = span.id();
    if let Some(id) = &timing_span {
        register_request_timing(id.clone(), timing.clone());
    }
    let started_at = Instant::now();
    let mut response = attricat_repository::round_trips::measure(
        format!("{method} {route}"),
        next.run(request).instrument(span.clone()),
    )
    .await;
    let status_code = response.status();
    let status = status_code.as_u16();
    let duration_ms = elapsed_ms(started_at);
    span.record("status", status)
        .record("duration_ms", duration_ms);
    metrics::counter!("attricat_http_requests_total", "method" => method, "route" => route.clone(), "status" => status.to_string()).increment(1);
    metrics::histogram!("attricat_http_request_duration_seconds", "method" => method, "route" => route).record(duration_ms / MILLIS_PER_SECOND);
    if status_code.is_server_error() {
        tracing::error!(parent: &span, status, duration_ms, "request failed");
    } else {
        tracing::info!(parent: &span, status, duration_ms, "request completed");
    }
    let duration_ms = elapsed_ms(started_at);
    let phases = timing.server_timing();
    let value = match response
        .headers()
        .get(SERVER_TIMING)
        .and_then(|value| value.to_str().ok())
    {
        Some(existing) if phases.is_empty() => format!("{existing}, app;dur={duration_ms:.2}"),
        Some(existing) => format!("{existing}, {phases}, app;dur={duration_ms:.2}"),
        None if phases.is_empty() => format!("app;dur={duration_ms:.2}"),
        None => format!("{phases}, app;dur={duration_ms:.2}"),
    };
    response.headers_mut().insert(
        HeaderName::from_static(REQUEST_ID_HEADER),
        HeaderValue::from_str(&request_id.to_string()).expect("UUID is a valid header value"),
    );
    response.headers_mut().insert(
        SERVER_TIMING,
        HeaderValue::from_str(&value).expect("server timing values are valid header values"),
    );
    if let Some(id) = timing_span {
        unregister_request_timing(id);
    }
    response
}

pub fn router(state: AppState) -> Router {
    let probes = Router::new()
        .route("/metrics", get(metrics))
        .route("/health", get(data_health::liveness))
        .route("/health/live", get(data_health::liveness))
        .route("/health/ready", get(data_health::readiness))
        .with_state(state.clone());
    let api = Router::new()
        .route("/agent/conversations", post(agents::create_conversation))
        .route(
            "/agent/conversations/search",
            get(agents::search_conversations),
        )
        .route(
            "/agent/conversations/{conversation_id}",
            get(agents::get_conversation)
                .patch(agents::update_conversation)
                .delete(agents::delete_conversation),
        )
        .route(
            "/agent/conversations/{conversation_id}/auto-approval",
            put(agents::set_auto_approval),
        )
        .route(
            "/agent/conversations/{conversation_id}/messages",
            get(agents::list_messages).post(agents::send_message),
        )
        .route(
            "/agent/conversations/{conversation_id}/uploads",
            // The handler streams each file to disk and enforces
            // `max_upload_file_bytes` and `max_upload_files` itself.
            post(files::upload_conversation)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/agent/conversations/{conversation_id}/runs",
            get(agents::list_runs),
        )
        .route("/agent/runs/{run_id}", get(agents::get_run))
        .route("/agent/runs/{run_id}/events", get(agents::stream_events))
        .route("/agent/approvals", get(agents::list_pending_approvals))
        .route(
            "/agent/tool-calls/{tool_call_id}/approve",
            post(agents::approve),
        )
        .route(
            "/agent/tool-calls/{tool_call_id}/reject",
            post(agents::reject),
        )
        .route("/system/health", get(system::health))
        .route(
            "/extension-registries",
            get(extension_registries::list).post(extension_registries::create),
        )
        .route(
            "/extension-registries/discover",
            get(extension_registries::discover),
        )
        .route(
            "/extension-registries/updates",
            get(extension_registries::updates),
        )
        .route(
            "/extension-registries/extensions/{owner}/{repository}",
            get(extension_registries::extension_details),
        )
        .route(
            "/extension-registries/{id}",
            axum::routing::delete(extension_registries::remove),
        )
        .route(
            "/extensions",
            get(extensions::list).post(extensions::install),
        )
        .route(
            "/extensions/{extension_id}/upgrade-archive",
            post(extensions::upgrade_archive).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .route(
            "/extensions/sideload",
            post(extensions::sideload).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .route("/presentation-assets", get(presentation_assets::list))
        .route(
            "/presentation-assets/{asset_id}",
            get(presentation_assets::get),
        )
        .route(
            "/presentation-assets/{asset_id}/content",
            get(presentation_assets::content),
        )
        .route(
            "/solution-packs/inspect",
            post(solution_packs::inspect).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES,
            )),
        )
        .route(
            "/solution-packs/plans",
            post(solution_packs::create_plan).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES + SOLUTION_PACK_PLAN_FIELDS_BYTES,
            )),
        )
        .route(
            "/solution-packs/plans/{plan_id}",
            get(solution_packs::get_plan),
        )
        .route(
            "/solution-packs/plans/{plan_id}/apply",
            post(solution_packs::apply_plan),
        )
        .route(
            "/solution-packs/applications",
            get(solution_packs::list_applications),
        )
        .route(
            "/solution-packs/applications/{application_id}",
            get(solution_packs::get_application),
        )
        .route(
            "/solution-packs/applications/{application_id}/abandon",
            post(solution_packs::abandon_application),
        )
        .route(
            "/solution-packs/applications/{application_id}/checks",
            get(solution_packs::list_check_runs).post(solution_packs::rerun_checks),
        )
        .route(
            "/solution-packs/applications/{application_id}/checks/{run_id}",
            get(solution_packs::get_check_run),
        )
        .route("/extensions/runtime", get(extensions::runtime))
        .route(
            "/extension-operation-runs",
            get(extensions::list_operation_runs),
        )
        .route(
            "/extension-operation-runs/{id}",
            get(extensions::get_operation_run),
        )
        .route(
            "/extension-operation-runs/{run_id}/artifacts",
            get(extensions::list_operation_artifacts),
        )
        .route(
            "/extension-operation-runs/{run_id}/deliveries",
            get(extensions::list_operation_deliveries),
        )
        .route(
            "/extension-operation-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extensions::download_operation_artifact),
        )
        .route(
            "/extension-operation-runs/{id}/cancel",
            post(extensions::cancel_operation),
        )
        .route(
            "/extension-operation-runs/{id}/replay",
            post(extensions::replay_operation),
        )
        .route(
            "/workspace/extensions-mode",
            put(extensions::set_workspace_mode),
        )
        .route(
            "/extensions/{extension_id}",
            get(extensions::detail).delete(extensions::remove),
        )
        .route(
            "/extensions/{extension_id}/upgrade",
            post(extensions::upgrade),
        )
        .route(
            "/extensions/{extension_id}/configure",
            put(extensions::configure),
        )
        .route("/extensions/{extension_id}/grants", post(extensions::grant))
        .route(
            "/extensions/{extension_id}/grants/{grant_kind}/{grant_id}",
            axum::routing::delete(extensions::revoke),
        )
        .route(
            "/extensions/{extension_id}/enable",
            post(extensions::enable),
        )
        .route(
            "/extensions/{extension_id}/disable",
            post(extensions::disable),
        )
        .route(
            "/extensions/{extension_id}/quarantine",
            post(extensions::quarantine),
        )
        .route(
            "/extensions/{extension_id}/operations",
            post(extensions::start_operation),
        )
        .route(
            "/extensions/{extension_id}/operation-schedules",
            post(extensions::create_operation_schedule),
        )
        .route(
            "/blueprints/{blueprint_id}/connector-jobs",
            get(extensions::list_blueprint_connector_jobs),
        )
        .route(
            "/blueprint-connector-jobs/{id}/run",
            post(extensions::run_blueprint_connector_job),
        )
        .route(
            "/extension-operation-schedules",
            get(extensions::list_operation_schedules),
        )
        .route(
            "/extension-operation-schedules/{id}",
            axum::routing::patch(extensions::update_operation_schedule),
        )
        .route(
            "/extensions/{extension_id}/dev-server-artifact",
            axum::routing::put(extensions::dev_server_artifact).layer(
                axum::extract::DefaultBodyLimit::max(MAX_EXTENSION_ARCHIVE_BYTES),
            ),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/input-uploads",
            // Streams and limits the file itself, like record uploads.
            post(files::upload_extension_input)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/extensions/{extension_id}/dev-artifact",
            axum::routing::put(extensions::dev_artifact).layer(
                axum::extract::DefaultBodyLimit::max(crate::extensions::MAX_NATIVE_ARTIFACT_BYTES),
            ),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/command",
            post(extensions::command),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/operations",
            post(extension_runs::start),
        )
        .route(
            "/extensions/{extension_id}/export-status",
            get(extension_exports::extension_export_status),
        )
        .route(
            "/extensions/{extension_id}/failures/runs",
            get(extension_failures::run_failures),
        )
        .route(
            "/extensions/{extension_id}/failures/deliveries",
            get(extension_failures::delivery_failures),
        )
        .route(
            "/extension-failures/runs",
            get(extension_failures::all_run_failures),
        )
        .route(
            "/extension-failures/deliveries",
            get(extension_failures::all_delivery_failures),
        )
        .route(
            "/extensions/{extension_id}/lifecycle",
            get(extensions::lifecycle),
        )
        .route(
            "/extensions/{extension_id}/export-status/retry",
            post(extension_exports::retry_export),
        )
        .route(
            "/export-status",
            get(extension_exports::workspace_export_status),
        )
        .route(
            "/v1/records/{record_id}/export-status",
            get(extension_exports::record_export_status),
        )
        .route(
            "/extensions/{extension_id}/connections",
            get(extension_exports::list_connections).post(extension_exports::create_connection),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}",
            axum::routing::patch(extension_exports::update_connection)
                .delete(extension_exports::delete_connection),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization",
            post(extension_exports::start_device_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization/poll",
            post(extension_exports::poll_device_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/authorization",
            post(extension_exports::start_browser_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/authorization-code",
            post(extension_exports::exchange_authorization_code),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/test",
            post(extension_exports::test_connection),
        )
        .route(
            "/extensions/{extension_id}/host-permission-budgets",
            get(extension_exports::list_budgets),
        )
        .route(
            "/extensions/{extension_id}/host-permission-budgets/{host_permission_id}",
            put(extension_exports::set_budget).delete(extension_exports::clear_budget),
        )
        .route(
            "/blueprint-connector-jobs/{id}/resync",
            post(extension_exports::resync_connector_job),
        )
        .route(
            "/extensions/{extension_id}/exports/{export_id}/preview",
            post(extension_exports::preview_export),
        )
        .route(
            "/public/extension-files/{token}",
            get(extension_exports::public_file),
        )
        .route(
            "/public/extension-oauth/callback",
            get(extension_exports::oauth_callback),
        )
        .route(
            "/public/extension-webhooks/{token}",
            get(extension_webhooks::receive).post(extension_webhooks::receive),
        )
        .route(
            "/extensions/{extension_id}/secrets",
            get(extension_secrets::list),
        )
        .route(
            "/extensions/{extension_id}/secrets/{name}",
            put(extension_secrets::put).delete(extension_secrets::delete),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints",
            get(extension_webhooks::list_endpoints).post(extension_webhooks::create_endpoint),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}",
            axum::routing::delete(extension_webhooks::delete_endpoint),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate",
            post(extension_webhooks::rotate_endpoint),
        )
        .route(
            "/extensions/{extension_id}/annotation-namespace",
            get(extension_runs::annotation_namespace)
                .post(extension_runs::adopt_annotation_namespace),
        )
        .route(
            "/extensions/{extension_id}/annotation-namespace/records/{record_id}",
            post(extension_runs::repair_annotations),
        )
        .route("/extension-runs", get(extension_runs::list))
        .route("/extension-runs/{run_id}", get(extension_runs::detail))
        .route(
            "/extension-runs/{run_id}/cancel",
            post(extension_runs::cancel),
        )
        .route(
            "/extension-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extension_runs::download),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/storage/{release_id}",
            post(extensions::storage),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/artifact",
            get(extensions::artifact),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/frame-failures",
            post(extensions::frame_failure),
        )
        .route(
            "/extensions/{extension_id}/field-notes-source",
            get(extension_field_notes::client_source),
        )
        .route("/auth/sample-logins", get(sessions::sample_logins))
        .route("/client-config", get(client_config::client_config))
        .route("/auth/discover", post(sessions::discover))
        .route("/auth/login", post(sessions::login))
        .route(
            "/auth/password-reset",
            post(sessions::request_password_reset),
        )
        .route(
            "/auth/password-reset/confirm",
            post(sessions::confirm_password_reset),
        )
        .route("/auth/session", get(sessions::current_session))
        .route("/auth/access", post(sessions::check_access))
        .route(
            "/auth/preferences",
            axum::routing::patch(sessions::update_preferences),
        )
        .route(
            "/auth/display-name",
            axum::routing::put(sessions::update_display_name).delete(sessions::clear_display_name),
        )
        .route(
            "/auth/avatar",
            axum::routing::put(files::upload_avatar)
                .delete(files::delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(
                    files::AVATAR_MAX_BODY_BYTES,
                )),
        )
        .route("/notifications", get(notifications::list))
        .route(
            "/notifications/unread-count",
            get(notifications::unread_count),
        )
        .route(
            "/notifications/read-all",
            post(notifications::mark_all_read),
        )
        .route(
            "/notifications/{notification_id}",
            get(notifications::get)
                .patch(notifications::update)
                .delete(notifications::delete),
        )
        .route("/auth/oidc/start", post(oidc::start))
        .route("/auth/oidc/callback/{workspace_id}", get(oidc::callback))
        .route("/auth/oidc/invitation", post(oidc::invitation_options))
        .route("/auth/oidc/link", get(oidc::link_status).post(oidc::link))
        .route(
            "/workspace/members/{member_id}/identity",
            axum::routing::delete(oidc::unlink_member),
        )
        .route("/auth/logout", post(sessions::logout))
        .route("/auth/renew", post(sessions::renew))
        .route("/auth/password", post(sessions::change_password))
        .route(
            "/data-health/background-processing",
            get(data_health::background_processing_status),
        )
        .route(
            "/data-health/summary",
            get(data_health::data_health_summary),
        )
        .route(
            "/data-health/blueprints",
            get(data_health::data_health_blueprints),
        )
        .route(
            "/data-health/freshness",
            get(data_health::data_health_freshness),
        )
        .route(
            "/data-health/completeness",
            get(data_health::data_health_completeness),
        )
        .route(
            "/data-health/contexts",
            get(data_health::data_health_contexts),
        )
        .route(
            "/data-health/relationships",
            get(data_health::data_health_relationships),
        )
        .route(
            "/data-health/storage",
            get(data_health::data_health_storage),
        )
        .route(
            "/data-health/refresh",
            post(data_health::refresh_data_health),
        )
        .route("/audit-events", get(audit_events::list))
        .route(
            "/lexicon/entries",
            get(lexicon::list)
                .put(lexicon::upsert)
                .delete(lexicon::delete),
        )
        .route("/lexicon/export", get(lexicon::export))
        .route(
            "/lexicon/import",
            post(lexicon::import).layer(axum::extract::DefaultBodyLimit::max(
                lexicon::MAX_IMPORT_BYTES,
            )),
        )
        .route("/lexicon/report", get(lexicon::report))
        .route(
            "/saved-views",
            get(saved_views::list).post(saved_views::create),
        )
        .route(
            "/saved-views/{id}",
            get(saved_views::get)
                .put(saved_views::update)
                .delete(saved_views::delete),
        )
        .route("/view-state-links", post(saved_views::create_link))
        .route("/view-state-links/{id}", get(saved_views::get_link))
        .route(
            "/event-deliveries/dead-letters",
            get(event_deliveries::list),
        )
        .route(
            "/event-deliveries/{consumer_id}/{event_id}/replay",
            post(event_deliveries::replay),
        )
        .route(
            "/workspace/identity-provider",
            get(identity_providers::get)
                .put(identity_providers::put)
                .patch(identity_providers::patch)
                .delete(identity_providers::delete),
        )
        .route("/workspace/roles", get(roles::list).post(roles::create))
        .route(
            "/workspace/navigation",
            get(workspace_navigation::configured).put(workspace_navigation::update),
        )
        .route(
            "/workspace/agent-settings",
            get(agent_settings::configured).put(agent_settings::update),
        )
        .route(
            "/workspace/tag-colors",
            get(tag_colors::get).patch(tag_colors::update),
        )
        .route("/workspace/catalog-reset", post(catalog_reset::reset))
        .route(
            "/workspace/extension-layout",
            get(extensions::workspace_extension_layout)
                .put(extensions::update_workspace_extension_layout),
        )
        .route(
            "/workspace/navigation/sidebar",
            get(workspace_navigation::sidebar),
        )
        .route(
            "/workspace/assignable-roles",
            get(roles::list_assignable_roles),
        )
        .route("/workspace/permissions", get(roles::list_permissions))
        .route(
            "/workspace/token-permissions",
            get(roles::list_token_permissions),
        )
        .route(
            "/workspace/grant-targets/{scope_type}",
            get(roles::list_grant_targets),
        )
        .route("/workspace/roles/{role_id}", put(roles::update))
        .route(
            "/workspace/roles/{role_id}/duplicate",
            post(roles::duplicate),
        )
        .route("/workspace/roles/{role_id}/retire", post(roles::retire))
        .route("/directory", get(teams::directory))
        .route("/directory/users/{user_id}", get(teams::directory_user))
        .route("/workspace/teams", get(teams::list).post(teams::create))
        .route(
            "/workspace/teams/{team_id}",
            axum::routing::patch(teams::update).delete(teams::delete),
        )
        .route("/workspace/members", get(members::list_members))
        .route(
            "/workspace/members/{member_id}",
            put(members::update_member),
        )
        .route(
            "/workspace/members/{member_id}/grants",
            post(members::grant_role),
        )
        .route(
            "/workspace/members/{member_id}/grants/{grant_id}",
            axum::routing::delete(members::revoke_role),
        )
        .route(
            "/workspace/members/{member_id}/transfer-ownership",
            post(members::transfer_ownership),
        )
        .route(
            "/workspace/invitations",
            get(members::list_invitations).post(members::create_invitation),
        )
        .route("/workspace/users", post(members::create_workspace_user))
        .route("/onboarding/complete", post(members::complete_onboarding))
        .route(
            "/workspace/invitations/{invitation_id}",
            axum::routing::delete(members::revoke_invitation),
        )
        .route(
            "/workspace/invitations/accept",
            post(members::accept_invitation),
        )
        .route(
            "/personal-access-tokens",
            get(tokens::list).post(tokens::create),
        )
        .route(
            "/personal-access-tokens/{token_id}",
            axum::routing::delete(tokens::revoke),
        )
        .route(
            "/blueprints",
            get(blueprints::list_record_blueprints).post(blueprints::create_blueprint),
        )
        .route("/blueprints/validate", post(blueprints::validate_blueprint))
        .route("/rules", get(rules::list).post(rules::create))
        .route("/rules/validate", post(rules::validate))
        .route("/rules/{rule_id}", get(rules::get).put(rules::update))
        .route("/rules/{rule_id}/revisions", get(rules::revisions))
        .route("/rules/{rule_id}/revisions/{version}", get(rules::revision))
        .route("/rules/{rule_id}/enable", post(rules::enable))
        .route("/rules/{rule_id}/disable", post(rules::disable))
        .route("/rules/{rule_id}/run-now", post(rules::run_now))
        .route("/rule-runs", get(rules::list_runs))
        .route("/rule-runs/{run_id}", get(rules::get_run))
        .route("/rule-runs/{run_id}/replay", post(rules::replay_run))
        .route("/rule-findings", get(rules::findings))
        .route("/rule-findings/count", get(rules::finding_count))
        .route("/rule-findings/recheck", post(rules::recheck_record))
        .route("/rule-findings/acknowledge", post(rules::acknowledge_many))
        .route(
            "/rule-findings/{finding_id}/acknowledge",
            post(rules::acknowledge),
        )
        .route("/workflows", get(workflows::list).post(workflows::create))
        .route("/workflows/validate", post(workflows::validate))
        .route("/workflows/{workflow_id}", get(workflows::get))
        .route(
            "/workflows/{workflow_id}/versions",
            get(workflows::list_versions).post(workflows::create_revision),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}",
            get(workflows::get_version),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}/publish",
            post(workflows::publish),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}/enable",
            post(workflows::enable),
        )
        .route("/workflows/{workflow_id}/run-now", post(workflows::run_now))
        .route("/workflows/{workflow_id}/disable", post(workflows::disable))
        .route("/workflow-runs", get(workflows::list_runs))
        .route("/workflow-runs/summary", get(workflows::run_summaries))
        .route(
            "/workflow-runs/{run_id}/targets",
            get(workflows::list_run_targets),
        )
        .route(
            "/workflow-runs/{run_id}/replay",
            post(workflows::replay_run),
        )
        .route(
            "/reusable-attributes",
            get(reusable_attributes::list).post(reusable_attributes::create),
        )
        .route(
            "/reusable-attributes/validate",
            post(reusable_attributes::validate),
        )
        .route(
            "/reusable-attributes/{definition_id}/versions",
            post(reusable_attributes::create_revision),
        )
        .route(
            "/reusable-attributes/{definition_id}/versions/validate",
            post(reusable_attributes::validate_revision),
        )
        .route(
            "/reusable-attribute-revisions/{revision_id}/publish",
            post(reusable_attributes::publish_revision),
        )
        .route(
            "/reusable-attribute-groups",
            get(reusable_attributes::list_groups).post(reusable_attributes::create_group),
        )
        .route(
            "/reusable-attribute-groups/{group_id}",
            axum::routing::patch(reusable_attributes::update_group)
                .delete(reusable_attributes::delete_group),
        )
        .route(
            "/v1/records/reusable-attributes",
            get(reusable_attributes::list_blueprint_filter_fields),
        )
        .route(
            "/v1/records/{record_id}/reusable-attributes",
            post(reusable_attributes::attach),
        )
        .route(
            "/v1/records/{record_id}/reusable-attribute-groups/{group_id}",
            post(reusable_attributes::attach_group),
        )
        .route("/blueprints/catalogue", get(blueprints::list_blueprints))
        .route(
            "/blueprints/{blueprint_id}/versions",
            get(blueprints::list_blueprint_revisions).post(blueprints::create_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/validate",
            post(blueprints::validate_blueprint_revision),
        )
        .route("/blueprints/{blueprint_id}", get(blueprints::get_blueprint))
        .route(
            "/blueprints/{blueprint_id}/versions/{version}",
            get(blueprints::get_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/publish",
            post(blueprints::publish_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications",
            post(blueprints::publish_blueprint_records),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all",
            post(blueprints::publish_blueprint_records_all_channels),
        )
        .route(
            "/blueprints/{blueprint_id}/migration-batches",
            get(blueprints::list_blueprint_migration_batches),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-impact",
            get(blueprints::safe_blueprint_migration_impact),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-batches",
            post(blueprints::start_safe_blueprint_migration_batch),
        )
        .route(
            "/blueprints/{blueprint_id}/sequences",
            get(blueprints::list_generated_sequences),
        )
        .route(
            "/blueprints/{blueprint_id}/sequences/{attribute_code}/advance",
            post(blueprints::advance_generated_sequence),
        )
        .route(
            "/blueprints/by-code/{code}",
            get(blueprints::get_blueprint_by_code),
        )
        .route(
            "/blueprints/by-code/{code}/versions/{version}",
            get(blueprints::get_blueprint_by_code_and_version),
        )
        .route(
            "/blueprints/by-code/{code}/incoming-relationships",
            get(blueprints::list_incoming_relationship_blueprints),
        )
        .route(
            "/contexts",
            get(contexts::list_contexts).post(contexts::create_context),
        )
        .route(
            "/publication-channels",
            get(contexts::list_publication_channels),
        )
        .route(
            "/publication-channels/{context_id}",
            put(contexts::set_publication_channel),
        )
        .route("/contexts/{code}", get(contexts::get_context))
        .route(
            "/contexts/id/{id}",
            put(contexts::update_context).delete(contexts::delete_context),
        )
        .route(
            "/v1/records/search",
            post(record_reads::search_record_previews),
        )
        .route("/v1/records/labels", post(record_reads::record_labels))
        .route(
            "/v1/records/default-values",
            post(record_reads::default_values),
        )
        .route("/v1/records/form-assists", get(extension_form_assist::list))
        .route("/v1/records/form-assist", post(extension_form_assist::run))
        .route(
            "/v1/records/publications",
            post(record_reads::record_publications),
        )
        .route(
            "/v1/records/facets/relationship-tree/children",
            post(record_reads::relationship_tree_facet_children),
        )
        .route(
            "/v1/records/facets/system-tags",
            post(record_reads::system_tag_facet),
        )
        .route("/v1/records", post(records::create_record_form))
        .route("/v1/records/batch", post(records::apply_record_batch))
        .route(
            "/v1/records/{record_id}",
            get(records::get_record_form).put(records::update_record_form),
        )
        .route(
            "/v1/records/{record_id}/duplicate",
            post(records::duplicate_record),
        )
        .route(
            "/v1/records/{record_id}/duplicate/preview",
            get(records::duplicate_record_preview),
        )
        .route("/agent/smart-fill", post(records::smart_fill_record_form))
        .route(
            "/v1/records/{record_id}/incoming-relationships",
            post(records::list_incoming_relationships),
        )
        .route(
            "/v1/records/{record_id}/publications",
            get(records::list_record_publications).post(records::publish_record),
        )
        .route(
            "/v1/records/{record_id}/publications/readiness",
            get(records::record_publication_readiness),
        )
        .route(
            "/v1/records/{record_id}/publications/unpublish",
            post(records::unpublish_record),
        )
        .route(
            "/v1/records/{record_id}/publications/publish-all",
            post(records::publish_record_all_channels),
        )
        .route(
            "/v1/records/{record_id}/blueprint-migration/preview",
            post(records::preview_record_migration),
        )
        .route(
            "/v1/records/{record_id}/blueprint-migration",
            post(records::migrate_record_to_latest),
        )
        .route(
            "/records/{record_id}/file-attributes/{attribute_code}/uploads",
            post(files::upload)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads",
            // Streams and limits each file itself, like record uploads.
            post(files::upload_staged)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/records/{record_id}/file-attributes/{attribute_code}/references",
            put(files::update_references),
        )
        .route(
            "/v1/records/{record_id}/status-transitions",
            get(record_controls::status_transitions),
        )
        .route(
            "/v1/records/{record_id}/status-unlock",
            post(record_controls::unlock_status),
        )
        .route(
            "/v1/records/{record_id}/approvals",
            get(record_controls::approvals),
        )
        .route(
            "/v1/records/{record_id}/retention-holds",
            get(record_controls::record_holds),
        )
        .route(
            "/files/{file_id}/retention-holds",
            get(record_controls::file_holds).post(record_controls::place_hold),
        )
        .route(
            "/files/{file_id}/retention-holds/{hold_id}/release",
            post(record_controls::release_hold),
        )
        .route("/files/{file_id}", get(files::metadata))
        .route("/files/{file_id}/download", get(files::download_original))
        .route(
            "/files/{file_id}/variants/{kind}/download",
            get(files::download_variant),
        )
        .route(
            "/v1/records/{record_id}/comments",
            get(record_comments::list).post(record_comments::create),
        )
        .route(
            "/v1/records/{record_id}/comments/count",
            get(record_comments::count),
        )
        .route(
            "/v1/records/{record_id}/comments/{comment_id}",
            axum::routing::patch(record_comments::update).delete(record_comments::delete),
        )
        .route(
            "/v1/records/{record_id}/rule-findings",
            get(rules::record_findings),
        )
        .route(
            "/v1/records/{record_id}/rule-findings/count",
            get(rules::record_finding_count),
        )
        .route("/v1/records/{record_id}/rule-runs", get(rules::record_runs))
        .route("/v1/records/{record_id}/rules", get(rules::record_rules))
        .route(
            "/v1/records/{record_id}/movements",
            get(records::get_movement_ledger),
        )
        .route("/records", get(record_reads::list_previews))
        .route(
            "/records/{record_id}",
            get(record_reads::get_record).delete(records::delete_record),
        )
        .route(
            "/records/{record_id}/preview",
            get(record_reads::get_preview),
        )
        .route(
            "/records/{record_id}/resolved-preview",
            get(record_reads::get_resolved_preview),
        )
        .route(
            "/records/extension-field-notes",
            post(extension_field_notes::post),
        )
        .route(
            "/records/{record_id}/hierarchy",
            get(record_reads::get_record_hierarchy),
        )
        .route("/records/{record_id}/values", post(records::append_values))
        .route(
            "/records/{record_id}/changes",
            get(records::get_record_changes),
        )
        .route(
            "/records/{record_id}/values/history",
            get(records::get_value_history),
        )
        .route(
            "/records/{record_id}/values/history/{history_id}/restore",
            post(records::restore_value),
        )
        .route(
            "/records/{record_id}/relationships/replace",
            post(records::replace_relationships),
        )
        .route(
            "/records/{record_id}/relationships/remove",
            post(records::remove_relationships),
        )
        .route(
            "/records/{record_id}/values/current",
            get(records::get_current_values),
        )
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
mod timing_tests {
    use super::*;

    const PERMIT_RELEASE_TIMEOUT: Duration = Duration::from_secs(2);

    #[test]
    fn middleware_routes_ignore_the_api_prefix() {
        assert_eq!(
            canonical_route("/api/blueprints/{blueprint_id}"),
            "/blueprints/{blueprint_id}"
        );
        assert_eq!(
            canonical_route("/blueprints/{blueprint_id}"),
            "/blueprints/{blueprint_id}"
        );
        assert_eq!(canonical_route("/apiary"), "/apiary");
    }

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

    #[test]
    fn request_ids_accept_only_uuids_and_generate_missing_ids() {
        let id = Uuid::new_v4();
        let request = axum::http::Request::builder()
            .header(REQUEST_ID_HEADER, id.to_string())
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(request_id(&request), id);

        let invalid = axum::http::Request::builder()
            .header(REQUEST_ID_HEADER, "not-a-uuid")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_ne!(request_id(&invalid), Uuid::nil());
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

    #[test]
    fn development_phases_are_gated_and_allowlisted() {
        let disabled = RequestTiming::new(false);
        disabled.record("candidate", Instant::now());
        assert!(disabled.server_timing().is_empty());

        let enabled = RequestTiming::new(true);
        enabled.record("candidate", Instant::now());
        enabled.record("unknown", Instant::now());
        enabled.record_sql(Some("records-page"), 12.345);
        let header = enabled.server_timing();
        assert!(header.starts_with("candidate;dur="));
        assert!(header.contains("sql;dur=12.35;desc=queries-1"));
        assert!(header.contains("sql-records-page;dur=12.35;desc=queries-1"));
        assert!(!header.contains("SELECT"));
    }
}

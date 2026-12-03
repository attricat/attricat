//! Per-request tracing, metrics and the development `Server-Timing` header.

use super::*;

pub(super) const REQUEST_ID_HEADER: &str = "x-request-id";

pub(super) const SERVER_TIMING: HeaderName = HeaderName::from_static("server-timing");

pub(crate) const MILLIS_PER_SECOND: f64 = 1_000.0;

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
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            phases: Arc::new(std::sync::Mutex::new(Vec::new())),
            sql: Arc::new(std::sync::Mutex::new(SqlTiming::default())),
        }
    }

    pub(in super::super) fn record(&self, phase: &'static str, started: Instant) {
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

pub(super) fn canonical_route(route: &str) -> &str {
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

pub(super) async fn server_timing(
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

#[cfg(test)]
mod tests {
    use super::*;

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

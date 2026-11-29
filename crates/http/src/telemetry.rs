use std::{
    collections::HashMap,
    error::Error,
    io::IsTerminal,
    str::FromStr,
    sync::{Mutex, OnceLock},
};

use attricat_repository::round_trips::ROUND_TRIPS_PER_OPERATION_METRIC;
use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use opentelemetry::{KeyValue, global, trace::TracerProvider};
use opentelemetry_otlp::{SpanExporter, WithExportConfig};
use opentelemetry_sdk::{resource::Resource, trace::SdkTracerProvider};
use tracing::{Event, Id, Subscriber};
use tracing_subscriber::{
    EnvFilter, Layer, Registry, fmt,
    layer::{Context, SubscriberExt},
    registry::LookupSpan,
    util::SubscriberInitExt,
};

use crate::{
    extension_runtime,
    http::{MILLIS_PER_SECOND, RequestTiming},
    json_log::{JsonLines, TraceIdLayer},
};

/// Content type of the Prometheus text exposition format.
pub const PROMETHEUS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";
const DEFAULT_LOG_FILTER: &str = "info";

/// How log lines are written to standard output, `ATTRICAT_LOG_FORMAT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogFormat {
    /// Human-readable lines, coloured only on a terminal.
    #[default]
    Text,
    /// One JSON object per line, for Loki and other log stores.
    Json,
}

impl LogFormat {
    pub const ALL: [Self; 2] = [Self::Text, Self::Json];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
        }
    }
}

impl FromStr for LogFormat {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|format| format.as_str() == value)
            .ok_or(())
    }
}

/// Upper bounds, in seconds, of every `_seconds` histogram: from a cached read
/// to an extension call near its time limit. Buckets, unlike summaries, can be
/// added up across replicas and turned into any quantile by the dashboard.
const DURATION_BUCKETS_SECONDS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0,
];
/// Upper bounds of every `_bytes` histogram, 64 KiB to 1 GiB in steps of four.
const SIZE_BUCKETS_BYTES: &[f64] = &[
    65_536.0,
    262_144.0,
    1_048_576.0,
    4_194_304.0,
    16_777_216.0,
    67_108_864.0,
    268_435_456.0,
    1_073_741_824.0,
];
/// Upper bounds of database round trips per request, task or loop.
const ROUND_TRIP_BUCKETS: &[f64] = &[1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];
const DURATION_SUFFIX: &str = "_seconds";
const SIZE_SUFFIX: &str = "_bytes";

static METRICS: Mutex<Option<PrometheusHandle>> = Mutex::new(None);
static REQUEST_TIMINGS: OnceLock<Mutex<HashMap<Id, RequestTiming>>> = OnceLock::new();
static SQL_OPERATIONS: OnceLock<Mutex<HashMap<Id, String>>> = OnceLock::new();

fn request_timings() -> &'static Mutex<HashMap<Id, RequestTiming>> {
    REQUEST_TIMINGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sql_operations() -> &'static Mutex<HashMap<Id, String>> {
    SQL_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn register_request_timing(id: Id, timing: RequestTiming) {
    request_timings()
        .lock()
        .expect("request timing lock is not poisoned")
        .insert(id, timing);
}

pub(crate) fn unregister_request_timing(id: Id) {
    request_timings()
        .lock()
        .expect("request timing lock is not poisoned")
        .remove(&id);
}

/// Collects SQLx's measured execution durations without retaining or exposing
/// statements, bind values, rows, or identifiers.
struct SqlTimingLayer;

impl<S> Layer<S> for SqlTimingLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_new_span(&self, attributes: &tracing::span::Attributes<'_>, id: &Id, _: Context<'_, S>) {
        if attributes.metadata().name() != "sql.operation" {
            return;
        }
        let mut visitor = SqlOperationLabel::default();
        attributes.record(&mut visitor);
        if let Some(label) = visitor.label {
            sql_operations()
                .lock()
                .expect("SQL operation lock is not poisoned")
                .insert(id.clone(), label);
        }
    }

    fn on_close(&self, id: Id, _: Context<'_, S>) {
        sql_operations()
            .lock()
            .expect("SQL operation lock is not poisoned")
            .remove(&id);
        // The middleware unregisters on completion, but a cancelled request
        // (client disconnect, timeout) never reaches that point. Span IDs are
        // reused, so a leaked entry would also misattribute later timings.
        unregister_request_timing(id);
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        if attricat_repository::pool_metrics::observe_acquire(event) {
            return;
        }
        if event.metadata().target() != "sqlx::query" {
            return;
        }
        let mut visitor = ElapsedSeconds::default();
        event.record(&mut visitor);
        let Some(elapsed_seconds) = visitor.elapsed_seconds else {
            return;
        };
        attricat_repository::round_trips::record_round_trip();
        let Some(scope) = context.event_scope(event) else {
            return;
        };
        let mut label = None;
        let mut timing = None;
        for span in scope.from_root() {
            if label.is_none() {
                label = sql_operations()
                    .lock()
                    .expect("SQL operation lock is not poisoned")
                    .get(&span.id())
                    .cloned();
            }
            if timing.is_none() {
                timing = request_timings()
                    .lock()
                    .expect("request timing lock is not poisoned")
                    .get(&span.id())
                    .cloned();
            }
        }
        if let Some(timing) = timing {
            timing.record_sql(label.as_deref(), elapsed_seconds * MILLIS_PER_SECOND);
        }
    }
}

#[derive(Default)]
struct ElapsedSeconds {
    elapsed_seconds: Option<f64>,
}

#[derive(Default)]
struct SqlOperationLabel {
    label: Option<String>,
}

impl tracing::field::Visit for SqlOperationLabel {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "label" {
            self.label = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

impl tracing::field::Visit for ElapsedSeconds {
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        if field.name() == "elapsed_secs" {
            self.elapsed_seconds = Some(value);
        }
    }

    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

/// Installs the global subscriber. `log_filter` is a `RUST_LOG`-style
/// directive (`info` when unset or invalid); spans are exported over
/// OTLP/gRPC only when `otlp_traces_endpoint` is configured.
pub fn init_tracing(
    service_name: &str,
    log_filter: Option<&str>,
    log_format: LogFormat,
    otlp_traces_endpoint: Option<&str>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let filter = log_filter
        .and_then(|directives| EnvFilter::try_new(directives).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_LOG_FILTER));
    let output: Box<dyn Layer<Registry> + Send + Sync> = match log_format {
        // Colour codes would end up in files and log stores.
        LogFormat::Text => fmt::layer()
            .with_target(false)
            .with_ansi(std::io::stdout().is_terminal())
            .with_filter(filter)
            .boxed(),
        LogFormat::Json => fmt::layer()
            .fmt_fields(fmt::format::JsonFields::new())
            .event_format(JsonLines)
            .with_filter(filter)
            .boxed(),
    };
    let subscriber = tracing_subscriber::registry()
        .with(output)
        .with(SqlTimingLayer);

    if let Some(endpoint) = otlp_traces_endpoint.filter(|endpoint| !endpoint.trim().is_empty()) {
        let exporter = SpanExporter::builder()
            .with_tonic()
            .with_endpoint(endpoint)
            .build()?;
        let provider = SdkTracerProvider::builder()
            .with_resource(
                Resource::builder()
                    .with_attribute(KeyValue::new("service.name", service_name.to_owned()))
                    .build(),
            )
            .with_batch_exporter(exporter)
            .build();
        let tracer = provider.tracer(service_name.to_owned());
        global::set_tracer_provider(provider);
        subscriber
            .with(tracing_opentelemetry::layer().with_tracer(tracer))
            .with(TraceIdLayer::default())
            .try_init()?;
    } else {
        subscriber.try_init()?;
    }
    Ok(())
}

pub fn init_metrics() -> Result<PrometheusHandle, Box<dyn Error + Send + Sync>> {
    let mut metrics = METRICS
        .lock()
        .expect("metrics initialization lock is not poisoned");
    if let Some(handle) = metrics.as_ref() {
        return Ok(handle.clone());
    }
    let handle = PrometheusBuilder::new()
        .set_buckets_for_metric(
            Matcher::Suffix(DURATION_SUFFIX.to_owned()),
            DURATION_BUCKETS_SECONDS,
        )?
        .set_buckets_for_metric(Matcher::Suffix(SIZE_SUFFIX.to_owned()), SIZE_BUCKETS_BYTES)?
        .set_buckets_for_metric(
            Matcher::Full(ROUND_TRIPS_PER_OPERATION_METRIC.to_owned()),
            ROUND_TRIP_BUCKETS,
        )?
        .set_buckets_for_metric(
            Matcher::Full(extension_runtime::COMPONENT_FUEL_METRIC.to_owned()),
            extension_runtime::COMPONENT_FUEL_BUCKETS,
        )?
        .install_recorder()?;
    *metrics = Some(handle.clone());
    Ok(handle)
}

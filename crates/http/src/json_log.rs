//! Log lines as JSON objects, one per line, for Loki and other log stores.
//!
//! Each line holds the event's fields and those of every span it happened in,
//! flattened so `request_id`, `route` and `status` can be filtered on
//! directly. Inner spans and the event itself win when names clash. When
//! spans are exported over OTLP, `trace_id` and `span_id` link the line to
//! its trace.

use std::{fmt, sync::OnceLock};

use chrono::{SecondsFormat, Utc};
use opentelemetry::trace::TraceContextExt;
use serde_json::{Map, Value};
use tracing::{
    Dispatch, Event, Subscriber,
    dispatcher::WeakDispatch,
    field::Field,
    span::{Attributes, Id},
};
use tracing_log::NormalizeEvent;
use tracing_subscriber::{
    Layer,
    fmt::{
        FmtContext, FormatEvent, FormattedFields,
        format::{JsonFields, Writer},
    },
    layer::Context,
    registry::LookupSpan,
};

const TIMESTAMP_KEY: &str = "timestamp";
const LEVEL_KEY: &str = "level";
const TARGET_KEY: &str = "target";
/// The prefix of the fields `tracing-log` adds to records from the `log` crate.
const LOG_FIELD_PREFIX: &str = "log.";
const TRACE_ID_KEY: &str = "trace_id";
const SPAN_ID_KEY: &str = "span_id";

/// Formats events as JSON lines. Pair it with [`JsonFields`], which stores
/// each span's fields as the JSON object this format merges.
pub(crate) struct JsonLines;

impl<S> FormatEvent<S, JsonFields> for JsonLines
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, JsonFields>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        // Records from the `log` crate arrive with target "log"; report the
        // target they were logged under, as the built-in formatters do.
        let normalized = event.normalized_metadata();
        let metadata = normalized.as_ref().unwrap_or_else(|| event.metadata());
        let mut line = Map::new();
        line.insert(
            TIMESTAMP_KEY.to_owned(),
            Utc::now()
                .to_rfc3339_opts(SecondsFormat::Micros, true)
                .into(),
        );
        line.insert(
            LEVEL_KEY.to_owned(),
            metadata.level().as_str().to_lowercase().into(),
        );
        line.insert(TARGET_KEY.to_owned(), metadata.target().into());

        if let Some(scope) = context.event_scope() {
            let mut trace = None;
            for span in scope.from_root() {
                let extensions = span.extensions();
                if let Some(fields) = extensions.get::<FormattedFields<JsonFields>>()
                    && let Ok(Value::Object(fields)) = serde_json::from_str(fields.as_str())
                {
                    line.extend(fields);
                }
                if let Some(ids) = extensions.get::<TraceIds>() {
                    trace = Some(ids.clone());
                }
            }
            if let Some(TraceIds { trace_id, span_id }) = trace {
                line.insert(TRACE_ID_KEY.to_owned(), trace_id.into());
                line.insert(SPAN_ID_KEY.to_owned(), span_id.into());
            }
        }

        event.record(&mut EventFields(&mut line));
        let text = serde_json::to_string(&line).map_err(|_| fmt::Error)?;
        writeln!(writer, "{text}")
    }
}

/// The OpenTelemetry IDs of a span, kept in its extensions for [`JsonLines`].
#[derive(Clone)]
struct TraceIds {
    trace_id: String,
    span_id: String,
}

/// Stores each new span's [`TraceIds`]. Add it after the OpenTelemetry layer,
/// which must have seen the span first.
///
/// The IDs are read when the span starts because a formatter cannot reach the
/// dispatcher while an event is being handled.
#[derive(Default)]
pub(crate) struct TraceIdLayer {
    dispatch: OnceLock<WeakDispatch>,
}

impl<S> Layer<S> for TraceIdLayer
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
{
    fn on_register_dispatch(&self, dispatch: &Dispatch) {
        let _ = self.dispatch.set(dispatch.downgrade());
    }

    fn on_new_span(&self, _: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let Some(dispatch) = self.dispatch.get().and_then(WeakDispatch::upgrade) else {
            return;
        };
        // No extensions may be borrowed here: the lookup locks them.
        let Some(trace) = tracing_opentelemetry::get_otel_context(id, &dispatch) else {
            return;
        };
        let span = trace.span();
        let span_context = span.span_context();
        if !span_context.is_valid() {
            return;
        }
        let ids = TraceIds {
            trace_id: span_context.trace_id().to_string(),
            span_id: span_context.span_id().to_string(),
        };
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(ids);
        }
    }
}

/// Copies an event's fields into the line, keeping numbers and booleans as
/// JSON values.
struct EventFields<'line>(&'line mut Map<String, Value>);

impl EventFields<'_> {
    fn insert(&mut self, field: &Field, value: Value) {
        // `log` records carry their origin as fields that the normalized
        // metadata already reports.
        if field.name().starts_with(LOG_FIELD_PREFIX) {
            return;
        }
        self.0.insert(field.name().to_owned(), value);
    }
}

impl tracing::field::Visit for EventFields<'_> {
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.into());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, value.into());
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.insert(field, value.to_string().into());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.insert(field, format!("{value:?}").into());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        sync::{Arc, Mutex},
    };

    use opentelemetry::trace::TracerProvider;
    use opentelemetry_sdk::trace::SdkTracerProvider;
    use tracing_subscriber::{Registry, fmt::MakeWriter, layer::SubscriberExt};

    use super::*;

    #[derive(Clone, Default)]
    struct Lines(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'writer> MakeWriter<'writer> for Lines {
        type Writer = Self;

        fn make_writer(&'writer self) -> Self::Writer {
            self.clone()
        }
    }

    impl Lines {
        fn parsed(&self) -> Vec<Value> {
            String::from_utf8(self.0.lock().unwrap().clone())
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
    }

    fn json_layer<S>(lines: &Lines) -> impl tracing_subscriber::Layer<S>
    where
        S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    {
        tracing_subscriber::fmt::layer()
            .fmt_fields(JsonFields::new())
            .event_format(JsonLines)
            .with_writer(lines.clone())
    }

    fn log_request() {
        let span = tracing::info_span!(
            "http.request",
            route = "/api/records",
            request_id = "7b0c",
            status = tracing::field::Empty
        );
        let _entered = span.enter();
        span.record("status", 500);
        tracing::error!(duration_ms = 12.5, retried = false, "request failed");
    }

    #[test]
    fn lines_carry_span_and_event_fields_as_json_values() {
        let lines = Lines::default();
        let subscriber = Registry::default().with(json_layer(&lines));
        tracing::subscriber::with_default(subscriber, log_request);

        let [line] = lines.parsed().try_into().unwrap();
        assert_eq!(line[LEVEL_KEY], "error");
        assert_eq!(line["message"], "request failed");
        assert_eq!(line["route"], "/api/records");
        assert_eq!(line["request_id"], "7b0c");
        assert_eq!(line["status"], 500);
        assert_eq!(line["duration_ms"], 12.5);
        assert_eq!(line["retried"], false);
        assert!(line[TIMESTAMP_KEY].as_str().unwrap().ends_with('Z'));
        assert!(line.get(TRACE_ID_KEY).is_none());
    }

    #[test]
    fn traced_lines_name_their_trace() {
        let lines = Lines::default();
        let provider = SdkTracerProvider::builder().build();
        let subscriber = Registry::default()
            .with(json_layer(&lines))
            .with(tracing_opentelemetry::layer().with_tracer(provider.tracer("test")))
            .with(TraceIdLayer::default());
        tracing::subscriber::with_default(subscriber, log_request);

        let [line] = lines.parsed().try_into().unwrap();
        let trace_id = line[TRACE_ID_KEY].as_str().unwrap();
        assert_eq!(trace_id.len(), 32);
        assert_eq!(line[SPAN_ID_KEY].as_str().unwrap().len(), 16);
    }
}

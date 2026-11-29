//! Labels of extension metrics and measurements of component execution.
//!
//! Every `attricat_extension_*` series carries the installation's `extension`
//! ID, which the installed extensions bound. Series about one invocation also
//! carry its `hook`, the entry point the host called. No label ever holds a
//! record ID, URL or message.

use std::time::{Duration, Instant};

use metrics::{counter, histogram};
use wasmtime::Trap;

use super::NetworkWait;

/// How long each component call took, by `extension`, `hook` and `outcome`.
pub const COMPONENT_DURATION_METRIC: &str = "attricat_extension_component_duration_seconds";
/// Fuel each component call consumed, by `extension` and `hook`.
pub const COMPONENT_FUEL_METRIC: &str = "attricat_extension_component_fuel_consumed";
/// The linear memory each invocation held at its peak, all its memories
/// together, by `extension` and `hook`.
pub const COMPONENT_MEMORY_METRIC: &str = "attricat_extension_component_memory_bytes";
/// Component calls that ended abnormally, by `extension`, `hook` and `reason`.
pub const COMPONENT_TERMINATIONS_METRIC: &str = "attricat_extension_component_terminations_total";
/// Upper bounds of [`COMPONENT_FUEL_METRIC`]: from a trivial command to the
/// default allowance of a billion and beyond, for a raised limit.
pub const COMPONENT_FUEL_BUCKETS: &[f64] = &[1e4, 1e5, 1e6, 1e7, 5e7, 1e8, 2.5e8, 5e8, 1e9, 1e10];

/// The entry point through which the host called a component, the `hook`
/// label of extension metrics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtensionHook {
    /// An event handler's delivery.
    Event,
    /// A command a client contribution sent.
    Command,
    /// A record form assist's command.
    FormAssist,
    /// A record field notes command.
    FieldNotes,
    /// An export's preview command.
    ExportPreview,
    /// A batch of an operation run.
    Operation,
    /// A public webhook request.
    WebhookReceive,
}

impl ExtensionHook {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Command => "command",
            Self::FormAssist => "form_assist",
            Self::FieldNotes => "field_notes",
            Self::ExportPreview => "export_preview",
            Self::Operation => "operation",
            Self::WebhookReceive => "webhook_receive",
        }
    }
}

/// How a component call ended, the `outcome` label of
/// [`COMPONENT_DURATION_METRIC`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ComponentOutcome {
    /// The component returned a result.
    Completed,
    /// The component returned its own error or refusal.
    Failed,
    /// The call ended abnormally; see [`ComponentTermination`].
    Terminated,
    /// The host stopped waiting for the call before its deadline, as when the
    /// request that started it went away.
    Cancelled,
}

impl ComponentOutcome {
    const fn label(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Terminated => "terminated",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Why a component call ended abnormally, the `reason` label of
/// [`COMPONENT_TERMINATIONS_METRIC`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ComponentTermination {
    /// A trap, or an error the host raised during the call, other than those
    /// below.
    Trap,
    FuelExhausted,
    /// The component trapped after it was refused more linear memory.
    MemoryLimit,
    Timeout,
}

impl ComponentTermination {
    const fn label(self) -> &'static str {
        match self {
            Self::Trap => "trap",
            Self::FuelExhausted => "fuel_exhausted",
            Self::MemoryLimit => "memory_limit",
            Self::Timeout => "timeout",
        }
    }

    fn of(trap: Option<Trap>, usage: &ComponentUsage) -> Self {
        match trap {
            Some(Trap::OutOfFuel) => Self::FuelExhausted,
            Some(Trap::Interrupt) => Self::Timeout,
            _ if usage.fuel_left == 0 => Self::FuelExhausted,
            _ if usage.memory_refused => Self::MemoryLimit,
            _ => Self::Trap,
        }
    }
}

/// What a component call returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CallEnd {
    Completed,
    Failed,
    /// The call raised an error instead of returning, with its trap if it
    /// was one.
    Trapped(Option<Trap>),
}

impl CallEnd {
    /// The end of a call to an export that returns a `result`.
    pub(super) fn of<T, E>(result: &wasmtime::Result<Result<T, E>>) -> Self {
        match result {
            Ok(Ok(_)) => Self::Completed,
            Ok(Err(_)) => Self::Failed,
            Err(error) => Self::trapped(error),
        }
    }

    pub(super) fn trapped(error: &wasmtime::Error) -> Self {
        Self::Trapped(error.downcast_ref::<Trap>().copied())
    }
}

/// An invocation's use of its limits when a call ended.
#[derive(Clone, Copy, Debug)]
pub(super) struct ComponentUsage {
    pub fuel_left: u64,
    pub peak_memory_bytes: usize,
    /// Whether a memory growth was refused for exceeding the limit.
    pub memory_refused: bool,
}

/// Measures one component call. [`Self::finish`] records it; a probe dropped
/// unfinished, because its future was dropped, records the call as timed out
/// when it outlived its deadline and as cancelled otherwise.
pub(super) struct ComponentProbe {
    extension: String,
    hook: ExtensionHook,
    started: Instant,
    fuel_at_start: u64,
    timeout: Duration,
    network_wait: NetworkWait,
    finished: bool,
}

impl ComponentProbe {
    pub(super) fn start(
        extension: &str,
        hook: ExtensionHook,
        fuel_at_start: u64,
        timeout: Duration,
        network_wait: NetworkWait,
    ) -> Self {
        Self {
            extension: extension.to_owned(),
            hook,
            started: Instant::now(),
            fuel_at_start,
            timeout,
            network_wait,
            finished: false,
        }
    }

    pub(super) fn finish(mut self, usage: ComponentUsage, end: CallEnd) {
        self.finished = true;
        let outcome = match end {
            CallEnd::Completed => ComponentOutcome::Completed,
            CallEnd::Failed => ComponentOutcome::Failed,
            CallEnd::Trapped(_) => ComponentOutcome::Terminated,
        };
        self.record_duration(outcome);
        histogram!(
            COMPONENT_FUEL_METRIC,
            "extension" => self.extension.clone(),
            "hook" => self.hook.label()
        )
        .record(self.fuel_at_start.saturating_sub(usage.fuel_left) as f64);
        histogram!(
            COMPONENT_MEMORY_METRIC,
            "extension" => self.extension.clone(),
            "hook" => self.hook.label()
        )
        .record(usage.peak_memory_bytes as f64);
        if let CallEnd::Trapped(trap) = end {
            self.record_termination(ComponentTermination::of(trap, &usage));
        }
    }

    fn record_duration(&self, outcome: ComponentOutcome) {
        histogram!(
            COMPONENT_DURATION_METRIC,
            "extension" => self.extension.clone(),
            "hook" => self.hook.label(),
            "outcome" => outcome.label()
        )
        .record(self.started.elapsed());
    }

    fn record_termination(&self, reason: ComponentTermination) {
        counter!(
            COMPONENT_TERMINATIONS_METRIC,
            "extension" => self.extension.clone(),
            "hook" => self.hook.label(),
            "reason" => reason.label()
        )
        .increment(1);
    }
}

impl Drop for ComponentProbe {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        // Time spent on outbound requests does not count against the
        // deadline, as in `limit_invocation_time`.
        if self.started.elapsed() >= self.timeout + self.network_wait.total() {
            self.record_duration(ComponentOutcome::Terminated);
            self.record_termination(ComponentTermination::Timeout);
        } else {
            self.record_duration(ComponentOutcome::Cancelled);
        }
    }
}

#[cfg(test)]
mod tests {
    use metrics::{Key, Label};
    use metrics_util::{
        CompositeKey, MetricKind,
        debugging::{DebugValue, DebuggingRecorder},
    };

    use super::*;

    const EXTENSION: &str = "acme.metrics";
    const FUEL: u64 = 1_000;
    const TIMEOUT: Duration = Duration::from_secs(10);

    fn usage(fuel_left: u64, memory_refused: bool) -> ComponentUsage {
        ComponentUsage {
            fuel_left,
            peak_memory_bytes: 65_536,
            memory_refused,
        }
    }

    /// Runs `measure` against a recorder of its own and returns what it
    /// recorded.
    fn recorded(measure: impl FnOnce()) -> Vec<(CompositeKey, DebugValue)> {
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        metrics::with_local_recorder(&recorder, measure);
        snapshotter
            .snapshot()
            .into_vec()
            .into_iter()
            .map(|(key, _, _, value)| (key, value))
            .collect()
    }

    fn key(
        kind: MetricKind,
        name: &'static str,
        labels: &[(&'static str, &'static str)],
    ) -> CompositeKey {
        CompositeKey::new(
            kind,
            Key::from_parts(
                name,
                labels
                    .iter()
                    .map(|(key, value)| Label::new(*key, *value))
                    .collect::<Vec<_>>(),
            ),
        )
    }

    fn probe() -> ComponentProbe {
        ComponentProbe::start(
            EXTENSION,
            ExtensionHook::Command,
            FUEL,
            TIMEOUT,
            NetworkWait::default(),
        )
    }

    #[test]
    fn a_completed_call_records_its_duration_fuel_and_memory() {
        let metrics = recorded(|| probe().finish(usage(FUEL - 250, false), CallEnd::Completed));
        let labels = [("extension", EXTENSION), ("hook", "command")];
        let value = |key: &CompositeKey| {
            metrics
                .iter()
                .find(|(recorded, _)| recorded == key)
                .map(|(_, value)| value)
        };
        assert!(matches!(
            value(&key(
                MetricKind::Histogram,
                COMPONENT_DURATION_METRIC,
                &[("extension", EXTENSION), ("hook", "command"), ("outcome", "completed")],
            )),
            Some(DebugValue::Histogram(values)) if values.len() == 1
        ));
        assert_eq!(
            value(&key(MetricKind::Histogram, COMPONENT_FUEL_METRIC, &labels)),
            Some(&DebugValue::Histogram(vec![250.0.into()]))
        );
        assert_eq!(
            value(&key(
                MetricKind::Histogram,
                COMPONENT_MEMORY_METRIC,
                &labels
            )),
            Some(&DebugValue::Histogram(vec![65_536.0.into()]))
        );
        assert!(
            metrics
                .iter()
                .all(|(key, _)| key.key().name() != COMPONENT_TERMINATIONS_METRIC)
        );
    }

    #[test]
    fn abnormal_ends_are_counted_by_reason() {
        for (trap, usage, reason) in [
            (Some(Trap::OutOfFuel), usage(0, false), "fuel_exhausted"),
            (Some(Trap::Interrupt), usage(FUEL, false), "timeout"),
            // A Rust guest refused memory aborts with `unreachable`.
            (
                Some(Trap::UnreachableCodeReached),
                usage(FUEL, true),
                "memory_limit",
            ),
            (
                Some(Trap::UnreachableCodeReached),
                usage(FUEL, false),
                "trap",
            ),
            (None, usage(FUEL, false), "trap"),
        ] {
            let metrics = recorded(|| probe().finish(usage, CallEnd::Trapped(trap)));
            let expected = key(
                MetricKind::Counter,
                COMPONENT_TERMINATIONS_METRIC,
                &[
                    ("extension", EXTENSION),
                    ("hook", "command"),
                    ("reason", reason),
                ],
            );
            assert!(
                metrics
                    .iter()
                    .any(|(key, value)| *key == expected && *value == DebugValue::Counter(1)),
                "{reason}: {metrics:?}"
            );
        }
    }

    #[test]
    fn a_dropped_call_is_cancelled_before_its_deadline_and_timed_out_after_it() {
        let cancelled = recorded(|| drop(probe()));
        assert!(
            cancelled
                .iter()
                .any(|(key, _)| *key == key_of_duration("cancelled"))
        );
        assert!(
            cancelled
                .iter()
                .all(|(key, _)| key.key().name() != COMPONENT_TERMINATIONS_METRIC)
        );

        let timed_out = recorded(|| {
            drop(ComponentProbe::start(
                EXTENSION,
                ExtensionHook::Command,
                FUEL,
                Duration::ZERO,
                NetworkWait::default(),
            ))
        });
        assert!(
            timed_out
                .iter()
                .any(|(key, _)| *key == key_of_duration("terminated"))
        );
        assert!(timed_out.iter().any(|(recorded, value)| *recorded
            == key(
                MetricKind::Counter,
                COMPONENT_TERMINATIONS_METRIC,
                &[
                    ("extension", EXTENSION),
                    ("hook", "command"),
                    ("reason", "timeout")
                ],
            )
            && *value == DebugValue::Counter(1)));
    }

    fn key_of_duration(outcome: &'static str) -> CompositeKey {
        key(
            MetricKind::Histogram,
            COMPONENT_DURATION_METRIC,
            &[
                ("extension", EXTENSION),
                ("hook", "command"),
                ("outcome", outcome),
            ],
        )
    }

    #[test]
    fn a_call_end_is_read_from_its_result() {
        assert_eq!(CallEnd::of::<(), ()>(&Ok(Ok(()))), CallEnd::Completed);
        assert_eq!(CallEnd::of::<(), ()>(&Ok(Err(()))), CallEnd::Failed);
        assert_eq!(
            CallEnd::of::<(), ()>(&Err(Trap::OutOfFuel.into())),
            CallEnd::Trapped(Some(Trap::OutOfFuel))
        );
        assert_eq!(
            CallEnd::of::<(), ()>(&Err(wasmtime::format_err!("host failure"))),
            CallEnd::Trapped(None)
        );
    }
}

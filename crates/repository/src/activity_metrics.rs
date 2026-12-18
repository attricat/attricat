//! Counters of what the repository did on behalf of requests and workers:
//! requests a rate limiter rejected and committed record mutations.

use std::sync::atomic::{AtomicU64, Ordering};

use uuid::Uuid;

use crate::domain_events::{
    ATTRIBUTE_VALUE_RESTORED_V1, RECORD_CREATED_V1, RECORD_DELETED_V1, RECORD_MIGRATED_V1,
};

pub const RATE_LIMITED_REQUESTS_METRIC: &str = "attricat_rate_limited_requests_total";
pub const RECORD_MUTATIONS_METRIC: &str = "attricat_record_mutations_total";

const LIMITER_LABEL: &str = "limiter";
const WORKSPACE_LABEL: &str = "workspace_id";
const OPERATION_LABEL: &str = "operation";

/// A request rate limiter, the `limiter` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateLimiterKind {
    /// Password guesses per account from browsers that never signed in to
    /// it, per account and browser from those that did, and per account in
    /// a password change.
    Login,
    /// Failed password sign-ins per client address.
    LoginClient,
    /// Wrong two-step login codes per account.
    TwoStep,
    /// Unknown workspace identifiers per identifier.
    WorkspaceDiscovery,
    /// Single sign-on starts per client address.
    OidcStart,
    /// Password reset requests per address.
    PasswordReset,
}

impl RateLimiterKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::LoginClient => "login_client",
            Self::TwoStep => "two_step",
            Self::WorkspaceDiscovery => "workspace_discovery",
            Self::OidcStart => "oidc_start",
            Self::PasswordReset => "password_reset",
        }
    }

    /// Counts one request this limiter rejected.
    pub fn rejected(self) {
        metrics::counter!(RATE_LIMITED_REQUESTS_METRIC, LIMITER_LABEL => self.as_str())
            .increment(1);
    }
}

/// What a committed write did to a record, the `operation` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordMutation {
    Created,
    /// A copy of another record, which is also a creation.
    Duplicated,
    Updated,
    Deleted,
    /// Moved to another revision of its blueprint.
    Migrated,
    /// A value put back from the record's history.
    Restored,
}

impl RecordMutation {
    const ALL: [Self; 6] = [
        Self::Created,
        Self::Duplicated,
        Self::Updated,
        Self::Deleted,
        Self::Migrated,
        Self::Restored,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Duplicated => "duplicated",
            Self::Updated => "updated",
            Self::Deleted => "deleted",
            Self::Migrated => "migrated",
            Self::Restored => "restored",
        }
    }

    /// The mutation a record write's outbox event announces. Every other
    /// record event (values, relationships, annotations) is an update.
    pub fn for_event_type(event_type: &str) -> Self {
        match event_type {
            RECORD_CREATED_V1 => Self::Created,
            RECORD_DELETED_V1 => Self::Deleted,
            RECORD_MIGRATED_V1 => Self::Migrated,
            ATTRIBUTE_VALUE_RESTORED_V1 => Self::Restored,
            _ => Self::Updated,
        }
    }

    const fn index(self) -> usize {
        self as usize
    }

    /// Counts `records` of this mutation that `workspace_id` committed.
    pub fn committed(self, workspace_id: Uuid, records: u64) {
        if records == 0 {
            return;
        }
        metrics::counter!(
            RECORD_MUTATIONS_METRIC,
            WORKSPACE_LABEL => workspace_id.to_string(),
            OPERATION_LABEL => self.as_str()
        )
        .increment(records);
    }
}

/// Record mutations staged in one transaction, counted once it commits. A
/// transaction that rolls back drops its tally uncounted.
#[derive(Debug, Default)]
pub struct RecordMutationTally {
    staged: [AtomicU64; RecordMutation::ALL.len()],
}

impl RecordMutationTally {
    pub fn stage(&self, mutation: RecordMutation) {
        self.staged[mutation.index()].fetch_add(1, Ordering::Relaxed);
    }

    /// Counts and clears what was staged, after its transaction committed.
    pub fn committed(&self, workspace_id: Uuid) {
        for mutation in RecordMutation::ALL {
            mutation.committed(
                workspace_id,
                self.staged[mutation.index()].swap(0, Ordering::Relaxed),
            );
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
    use crate::domain_events::{RECORD_ANNOTATIONS_CHANGED_V1, RECORD_UPDATED_V1};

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

    fn counter(name: &'static str, labels: Vec<Label>) -> CompositeKey {
        CompositeKey::new(MetricKind::Counter, Key::from_parts(name, labels))
    }

    #[test]
    fn indexes_follow_the_declaration_order() {
        for (position, mutation) in RecordMutation::ALL.into_iter().enumerate() {
            assert_eq!(mutation.index(), position);
        }
    }

    #[test]
    fn event_types_name_their_mutation() {
        assert_eq!(
            RecordMutation::for_event_type(RECORD_CREATED_V1),
            RecordMutation::Created
        );
        assert_eq!(
            RecordMutation::for_event_type(RECORD_UPDATED_V1),
            RecordMutation::Updated
        );
        assert_eq!(
            RecordMutation::for_event_type(RECORD_ANNOTATIONS_CHANGED_V1),
            RecordMutation::Updated
        );
        assert_eq!(
            RecordMutation::for_event_type(RECORD_DELETED_V1),
            RecordMutation::Deleted
        );
        assert_eq!(
            RecordMutation::for_event_type(RECORD_MIGRATED_V1),
            RecordMutation::Migrated
        );
        assert_eq!(
            RecordMutation::for_event_type(ATTRIBUTE_VALUE_RESTORED_V1),
            RecordMutation::Restored
        );
    }

    #[test]
    fn a_tally_counts_each_staged_record_once() {
        let workspace_id = Uuid::new_v4();
        let tally = RecordMutationTally::default();
        for _ in 0..3 {
            tally.stage(RecordMutation::Created);
        }
        tally.stage(RecordMutation::Deleted);
        let recorded = recorded(|| {
            tally.committed(workspace_id);
            // A second commit of the same tally has nothing left to count.
            tally.committed(workspace_id);
        });
        let labels = |operation: &'static str| {
            vec![
                Label::new(WORKSPACE_LABEL, workspace_id.to_string()),
                Label::new(OPERATION_LABEL, operation),
            ]
        };
        assert_eq!(recorded.len(), 2);
        assert!(recorded.contains(&(
            counter(RECORD_MUTATIONS_METRIC, labels("created")),
            DebugValue::Counter(3)
        )));
        assert!(recorded.contains(&(
            counter(RECORD_MUTATIONS_METRIC, labels("deleted")),
            DebugValue::Counter(1)
        )));
    }

    #[test]
    fn a_rejection_counts_under_its_limiter() {
        let recorded = recorded(|| RateLimiterKind::PasswordReset.rejected());
        assert_eq!(
            recorded,
            vec![(
                counter(
                    RATE_LIMITED_REQUESTS_METRIC,
                    vec![Label::new(LIMITER_LABEL, "password_reset")]
                ),
                DebugValue::Counter(1)
            )]
        );
    }
}

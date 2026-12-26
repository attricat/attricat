use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

/// The core event consumers, registered when a workspace is provisioned. A
/// consumer starts from the newest event when it registers, so one registered
/// later would miss what the workspace did first.
pub const RULES_EVENT_CONSUMER: &str = "attricat.rules";
pub const WORKFLOWS_EVENT_CONSUMER: &str = "attricat.workflows";

pub const RECORD_CREATED_V1: &str = "record.created.v1";
pub const RECORD_UPDATED_V1: &str = "record.updated.v1";
pub const RECORD_DELETED_V1: &str = "record.deleted.v1";
pub const RECORD_MIGRATED_V1: &str = "record.migrated.v1";
pub const RECORD_PUBLISHED_V1: &str = "record.published.v1";
pub const RECORD_UNPUBLISHED_V1: &str = "record.unpublished.v1";
/// An extension changed its own namespace of record system tags/metadata.
pub const RECORD_ANNOTATIONS_CHANGED_V1: &str = "record.annotations_changed.v1";
pub const ATTRIBUTE_VALUE_CHANGED_V1: &str = "attribute_value.changed.v1";
pub const ATTRIBUTE_VALUE_RESTORED_V1: &str = "attribute_value.restored.v1";
pub const RELATIONSHIP_CHANGED_V1: &str = "relationship.changed.v1";
pub const BLUEPRINT_CREATED_V1: &str = "blueprint.created.v1";
pub const BLUEPRINT_REVISION_CREATED_V1: &str = "blueprint.revision_created.v1";
pub const BLUEPRINT_PUBLISHED_V1: &str = "blueprint.published.v1";
/// A record blueprint was archived: no longer offered for new records.
pub const BLUEPRINT_ARCHIVED_V1: &str = "blueprint.archived.v1";
pub const BLUEPRINT_RESTORED_V1: &str = "blueprint.restored.v1";
pub const CONTEXT_CREATED_V1: &str = "context.created.v1";
pub const CONTEXT_UPDATED_V1: &str = "context.updated.v1";
pub const CONTEXT_DELETED_V1: &str = "context.deleted.v1";
/// An operator asked an export extension to push a record again. Only the
/// extension named in the payload receives it.
pub const EXPORT_RETRY_REQUESTED_V1: &str = "export.retry_requested.v1";
/// An extension's webhook endpoint kept a request's payload. Only the
/// extension named in the payload receives it.
pub const WEBHOOK_RECEIVED_V1: &str = "webhook.received.v1";

/// [`AffectedFactV1::change_kind`] values: a scalar value was set, replaced,
/// removed or restored from history, or a relationship target was added or
/// removed.
pub const CHANGE_KIND_SET: &str = "set";
pub const CHANGE_KIND_REPLACE: &str = "replace";
pub const CHANGE_KIND_REMOVE: &str = "remove";
pub const CHANGE_KIND_RESTORE: &str = "restore";
pub const CHANGE_KIND_RELATIONSHIP_ADD: &str = "relationship_add";
pub const CHANGE_KIND_RELATIONSHIP_REMOVE: &str = "relationship_remove";
pub const CHANGE_KINDS_V1: &[&str] = &[
    CHANGE_KIND_SET,
    CHANGE_KIND_REPLACE,
    CHANGE_KIND_REMOVE,
    CHANGE_KIND_RESTORE,
    CHANGE_KIND_RELATIONSHIP_ADD,
    CHANGE_KIND_RELATIONSHIP_REMOVE,
];

pub const ALL_EVENT_TYPES_V1: &[&str] = &[
    RECORD_CREATED_V1,
    RECORD_UPDATED_V1,
    RECORD_DELETED_V1,
    RECORD_MIGRATED_V1,
    RECORD_PUBLISHED_V1,
    RECORD_UNPUBLISHED_V1,
    RECORD_ANNOTATIONS_CHANGED_V1,
    ATTRIBUTE_VALUE_CHANGED_V1,
    ATTRIBUTE_VALUE_RESTORED_V1,
    RELATIONSHIP_CHANGED_V1,
    BLUEPRINT_CREATED_V1,
    BLUEPRINT_REVISION_CREATED_V1,
    BLUEPRINT_PUBLISHED_V1,
    BLUEPRINT_ARCHIVED_V1,
    BLUEPRINT_RESTORED_V1,
    CONTEXT_CREATED_V1,
    CONTEXT_UPDATED_V1,
    CONTEXT_DELETED_V1,
    EXPORT_RETRY_REQUESTED_V1,
    WEBHOOK_RECEIVED_V1,
];
/// Events that change what a record exports: values, relationships,
/// publication and lifecycle. Each advances the record's content revision to
/// its sequence. Annotation changes deliberately do not, so an exporter's own
/// bookkeeping never makes its output look stale.
pub const RECORD_CONTENT_EVENT_TYPES_V1: &[&str] = &[
    RECORD_CREATED_V1,
    RECORD_UPDATED_V1,
    RECORD_DELETED_V1,
    RECORD_MIGRATED_V1,
    RECORD_PUBLISHED_V1,
    RECORD_UNPUBLISHED_V1,
    ATTRIBUTE_VALUE_CHANGED_V1,
    ATTRIBUTE_VALUE_RESTORED_V1,
    RELATIONSHIP_CHANGED_V1,
];
/// Record events a rule or workflow may trigger on: content changes a record
/// still exists after, and its schema migrations.
pub const RECORD_TRIGGER_EVENT_TYPES_V1: &[&str] = &[
    RECORD_CREATED_V1,
    RECORD_UPDATED_V1,
    RECORD_MIGRATED_V1,
    ATTRIBUTE_VALUE_CHANGED_V1,
    ATTRIBUTE_VALUE_RESTORED_V1,
    RELATIONSHIP_CHANGED_V1,
];
const CORE_EVENT_PREFIXES: &[&str] = &[
    "record.",
    "attribute_value.",
    "relationship.",
    "blueprint.",
    "context.",
    "export.",
    "webhook.",
];
const MAX_JSON_BYTES: usize = 64 * 1024;
/// The longest aggregate kind, source name, or event type segment.
const MAX_IDENTIFIER_BYTES: usize = 128;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSourceKind {
    Api,
    Worker,
    Plugin,
    System,
}

impl EventSourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Worker => "worker",
            Self::Plugin => "plugin",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct EventSource {
    pub kind: EventSourceKind,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NewDomainEvent {
    pub event_type: String,
    pub aggregate_kind: String,
    pub aggregate_id: Uuid,
    pub correlation_id: Uuid,
    pub causation_id: Option<Uuid>,
    pub source: EventSource,
    pub metadata: Value,
    pub payload: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DomainEvent {
    pub id: Uuid,
    pub sequence: i64,
    pub workspace_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub event_type: String,
    pub aggregate_kind: String,
    pub aggregate_id: Uuid,
    pub correlation_id: Uuid,
    pub causation_id: Option<Uuid>,
    pub source_kind: String,
    pub source_name: String,
    pub metadata: Value,
    pub payload: Value,
}

impl DomainEvent {
    /// The record content revision this event created, for record events that
    /// change what a record exports.
    pub fn record_content_revision(&self) -> Option<i64> {
        (self.aggregate_kind == "record"
            && RECORD_CONTENT_EVENT_TYPES_V1.contains(&self.event_type.as_str()))
        .then_some(self.sequence)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BlueprintRevisionV1 {
    pub blueprint_id: Uuid,
    pub code: String,
    pub kind: String,
    pub version: i64,
}

/// Why a `record.unpublished.v1` event withdrew a channel's approval: a person
/// unpublished the record.
pub const UNPUBLISHED_MANUAL: &str = "manual";
/// A record edit withdrew every publication.
pub const UNPUBLISHED_RECORD_CHANGED: &str = "record_changed";
/// A retained edit left the record failing the channel's checks.
pub const UNPUBLISHED_CHECKS_FAILED: &str = "checks_failed";
/// The channel's context was changed or deleted.
pub const UNPUBLISHED_CONTEXT_CHANGED: &str = "context_changed";
/// The record was deleted.
pub const UNPUBLISHED_RECORD_DELETED: &str = "record_deleted";
/// Reasons that end an approval without anyone deciding to take the record
/// down. An exporter may keep the last approved version live after them, so
/// the record can still be unpublished.
pub const APPROVAL_LAPSED_REASONS: [&str; 2] =
    [UNPUBLISHED_RECORD_CHANGED, UNPUBLISHED_CONTEXT_CHANGED];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecordPublicationV1 {
    pub record_id: Uuid,
    pub context_id: Uuid,
    pub published_at: Option<DateTime<Utc>>,
    pub published_by_user_id: Option<Uuid>,
    /// Why a `record.unpublished.v1` withdrew the approval: one of the
    /// `UNPUBLISHED_*` reasons.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecordMigratedV1 {
    pub record_id: Uuid,
    pub blueprint_id: Uuid,
    pub source_version: i64,
    pub target_version: i64,
    pub migration_id: Uuid,
    /// Relationship targets the migration stopped referencing, because it
    /// dropped or re-pointed a relationship. The event carries no `facts`, so
    /// this lets consumers such as rule fan-out reach the released records.
    /// Absent when the migration released none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub released_relationships: Vec<ReleasedRelationshipV1>,
}

/// The targets one relationship attribute released in a migration, at most
/// [`MAX_RELEASED_RELATIONSHIP_TARGETS`] in ascending order. Across all
/// attributes an event lists at most [`MAX_RELEASED_TARGETS_PER_EVENT`], so
/// the payload stays within its size limit however many relationships the
/// migration released.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReleasedRelationshipV1 {
    pub attribute_code: String,
    pub target_record_ids: Vec<Uuid>,
}

/// The most released targets `record.migrated.v1` lists per relationship.
pub const MAX_RELEASED_RELATIONSHIP_TARGETS: usize = 100;

/// The most released targets `record.migrated.v1` lists across all
/// relationships; about 40 KB of the 64 KiB payload limit.
pub const MAX_RELEASED_TARGETS_PER_EVENT: usize = 1_000;

/// The most bytes the serialized `released_relationships` may use, so many
/// relationships with long codes also stay within the payload limit.
pub const MAX_RELEASED_RELATIONSHIPS_BYTES: usize = 48 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ContextCreatedV1 {
    pub context_id: Uuid,
    pub code: String,
    pub parent_id: Option<Uuid>,
}

/// A normalized catalog fact affected by a record mutation. This deliberately
/// excludes record projections and other snapshots so consumers can update
/// their own state from the smallest useful before/after representation.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AffectedFactV1 {
    pub attribute_id: Uuid,
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
    pub context_code: Option<String>,
    pub relationship_target_record_id: Option<Uuid>,
    pub change_kind: String,
    pub before_value: Option<Value>,
    pub after_value: Option<Value>,
    /// Why core, not the writer, supplied the value: [`FACT_ORIGIN_DEFAULT_FROM`]
    /// when it was copied by an attribute's `default_from`. Omitted for values
    /// the writer supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// The origin of a value an attribute's `default_from` copied from a related
/// record.
pub const FACT_ORIGIN_DEFAULT_FROM: &str = "default_from";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecordMutationV1 {
    pub record_id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub facts: Vec<AffectedFactV1>,
    /// System tags the mutation added to the record, in the record's tag
    /// order. Omitted when none were added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags_added: Vec<String>,
    /// System tags the mutation removed from the record. Omitted when none
    /// were removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags_removed: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AttributeValueMutationV1 {
    pub record_id: Uuid,
    pub facts: Vec<AffectedFactV1>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RelationshipMutationV1 {
    pub record_id: Uuid,
    pub facts: Vec<AffectedFactV1>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EventContractError {
    #[error(
        "event type must be a known core type or a namespaced plugin type ending in .v<version>"
    )]
    InvalidEventType,
    #[error("plugin event types cannot use a reserved core namespace")]
    ReservedCoreNamespace,
    #[error(
        "aggregate kind and source name must be non-blank ASCII identifiers no longer than {MAX_IDENTIFIER_BYTES} bytes"
    )]
    InvalidRoutingField,
    #[error("event metadata and payload must be JSON objects no larger than 64 KiB")]
    InvalidJsonFacts,
}

impl NewDomainEvent {
    pub fn validate(&self) -> Result<(), EventContractError> {
        validate_event_type(&self.event_type)?;
        if !valid_identifier(&self.aggregate_kind) || !valid_source_name(&self.source.name) {
            return Err(EventContractError::InvalidRoutingField);
        }
        if !json_object_within_limit(&self.metadata) || !json_object_within_limit(&self.payload) {
            return Err(EventContractError::InvalidJsonFacts);
        }
        Ok(())
    }
}

fn validate_event_type(event_type: &str) -> Result<(), EventContractError> {
    if ALL_EVENT_TYPES_V1.contains(&event_type) {
        return Ok(());
    }
    if CORE_EVENT_PREFIXES
        .iter()
        .any(|prefix| event_type.starts_with(prefix))
    {
        return Err(EventContractError::ReservedCoreNamespace);
    }
    let Some(version) = event_type.rsplit('.').next() else {
        return Err(EventContractError::InvalidEventType);
    };
    if !event_type.starts_with("plugin.")
        || !version.starts_with('v')
        || version.len() == 1
        || !version[1..].bytes().all(|byte| byte.is_ascii_digit())
        || event_type.split('.').count() < 4
        || !event_type.split('.').all(valid_identifier)
    {
        return Err(EventContractError::InvalidEventType);
    }
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_IDENTIFIER_BYTES
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn valid_source_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_IDENTIFIER_BYTES
        && value.bytes().enumerate().all(|(index, byte)| {
            if index == 0 {
                byte.is_ascii_alphabetic()
            } else {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':')
            }
        })
}

fn json_object_within_limit(value: &Value) -> bool {
    value.is_object() && serde_json::to_vec(value).is_ok_and(|bytes| bytes.len() <= MAX_JSON_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(event_type: &str) -> NewDomainEvent {
        NewDomainEvent {
            event_type: event_type.to_owned(),
            aggregate_kind: "context".to_owned(),
            aggregate_id: Uuid::new_v4(),
            correlation_id: Uuid::new_v4(),
            causation_id: None,
            source: EventSource {
                kind: EventSourceKind::Api,
                name: "attricat_api".to_owned(),
            },
            metadata: json!({}),
            payload: json!({}),
        }
    }

    #[test]
    fn validates_core_and_plugin_event_types() {
        assert!(event(CONTEXT_CREATED_V1).validate().is_ok());
        assert!(event("plugin.acme.score_recomputed.v1").validate().is_ok());
        assert_eq!(
            event("context.plugin_event.v1").validate(),
            Err(EventContractError::ReservedCoreNamespace)
        );
        assert_eq!(event("plugin.acme.score_recomputed.v0").validate(), Ok(()));
        assert_eq!(
            event("plugin.acme.score_recomputed").validate(),
            Err(EventContractError::InvalidEventType)
        );
    }

    #[test]
    fn accepts_extension_source_names() {
        let mut event = event(CONTEXT_CREATED_V1);
        event.source.name = "extension:attricat-extension-example".to_owned();
        assert!(event.validate().is_ok());
    }

    #[test]
    fn envelope_serializes_with_a_stable_shape() {
        let encoded = serde_json::to_value(ContextCreatedV1 {
            context_id: Uuid::nil(),
            code: "regional".to_owned(),
            parent_id: Some(Uuid::nil()),
        })
        .unwrap();
        assert_eq!(
            encoded,
            json!({"context_id": Uuid::nil(), "code": "regional", "parent_id": Uuid::nil()})
        );
    }
}

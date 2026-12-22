//! Strict, inert workflow definition parsing. Execution is owned by the API runtime.
use attricat_validation::{
    is_valid_code,
    predicate::{MAX_SYSTEM_TAGS, MAX_TAG_LENGTH},
};
use cron::Schedule;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    str::FromStr,
};
use thiserror::Error;

mod schema;

#[derive(Debug, Error)]
pub enum WorkflowError {
    #[error("invalid YAML: {0}")]
    Yaml(#[from] attricat_yaml::Error),
    #[error("unsupported format_version {0}")]
    UnsupportedFormatVersion(u32),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct WorkflowDefinition {
    pub format_version: u32,
    pub code: String,
    pub name: String,
    pub triggers: Vec<Trigger>,
    pub actions: Vec<Action>,
}
/// A deliberately closed trigger set.  v1 event syntax is retained for stored revisions.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[schemars(rename = "WorkflowTrigger")]
pub enum Trigger {
    Event {
        event_type: String,
        envelope: BTreeMap<String, Value>,
        facts: BTreeMap<String, Value>,
        /// Optional changed-attribute filter: the event matches only when one
        /// of its payload facts names one of these attribute codes. Empty means
        /// no filter, which keeps stored revisions without the field unchanged.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attributes: Vec<String>,
        /// Optional blueprint filter: the event matches only when its record
        /// belongs to one of these blueprint codes. Empty means every
        /// blueprint, which keeps stored revisions without the field unchanged.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blueprints: Vec<String>,
        /// Optional change-kind filter: the event matches only when one of its
        /// payload facts has one of these change kinds and, with
        /// `attributes`, names one of those attributes. Empty means no filter.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        change_kinds: Vec<String>,
        /// Optional added-tag filter: the event matches only when its payload
        /// `tags_added` holds one of these system tags. Empty means no filter.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags_added: Vec<String>,
        /// Optional removed-tag filter, as `tags_added` for `tags_removed`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags_removed: Vec<String>,
    },
    /// A management caller supplies one UUID record target; no arbitrary payload is accepted.
    Manual,
    /// Six-field UTC cron only. UTC is intentional: it eliminates DST duplicate/skipped local times.
    Schedule {
        cron: String,
        timezone: String,
        target_record_id: String,
    },
    /// Reserved contract shape; delivery is intentionally not enabled until the extension dispatcher
    /// has a dynamic, grant-rechecked consumer path.
    ExtensionEvent {
        provider: String,
        event_type: String,
        contract_version: u32,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    SystemTagsAdd {
        tags: Vec<String>,
    },
    SystemTagsRemove {
        tags: Vec<String>,
    },
    SystemMetadataMerge {
        values: BTreeMap<String, Value>,
    },
    SystemMetadataDelete {
        keys: Vec<String>,
    },
    AttributeWrite {
        attribute_code: String,
        value: ScalarSource,
    },
    /// Applies fixed local actions to every live record whose
    /// `relationship_attribute` currently targets the trigger record. Each
    /// target is a separate, idempotent record write; more than `max_targets`
    /// referencing records fails the action before any target is changed.
    ReferencingRecordsUpdate {
        relationship_attribute: String,
        max_targets: u32,
        actions: Vec<Action>,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ScalarSource {
    Fixed { fixed: Value },
    Event { event_field: String },
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
pub struct CompiledWorkflow {
    pub code: String,
    pub name: String,
    pub format_version: u32,
    pub triggers: Vec<Trigger>,
    pub actions: Vec<Action>,
    pub raw_definition_hash: String,
}

/// An automation that applies fixed record actions when one of its triggers fires.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "Attricat workflow definition",
    transform = schema::definition_cross_field_rules
)]
struct Raw {
    /// Definition format version. `1` accepts only record event triggers;
    /// `2` also accepts `manual`, `schedule` and `extension_event` triggers.
    #[schemars(extend("enum" = FORMAT_VERSIONS))]
    format_version: u32,
    /// Stable workflow identifier, unique within its owner.
    #[schemars(regex(pattern = attricat_validation::CODE_PATTERN))]
    code: String,
    /// Human-readable workflow name.
    #[schemars(regex(pattern = NON_BLANK_PATTERN))]
    name: String,
    /// What starts the workflow. At least one.
    #[schemars(length(min = 1))]
    triggers: Vec<RawTrigger>,
    /// Record actions applied in order when a trigger fires. At least one.
    #[schemars(length(min = 1))]
    actions: Vec<RawAction>,
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum RawTrigger {
    V1(RawEventTrigger),
    V2 {
        #[serde(rename = "type")]
        kind: String,
        cron: Option<String>,
        timezone: Option<String>,
        target_record_id: Option<String>,
        provider: Option<String>,
        event_type: Option<String>,
        contract_version: Option<u32>,
    },
}
/// Runs when a record event occurs. Event triggers have no `type` key.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "EventTrigger", transform = schema::event_trigger_rules)]
struct RawEventTrigger {
    /// Record event that starts the workflow.
    #[schemars(extend("enum" = RECORD_TRIGGER_EVENTS))]
    event_type: String,
    /// Scalar values the event envelope must match: `event_type`,
    /// `aggregate_kind`, `source_kind`, `source_name` or `metadata.<path>`.
    #[serde(default)]
    #[schemars(schema_with = "schema::envelope_schema")]
    envelope: BTreeMap<String, Value>,
    /// Scalar values the event facts must match, keyed `facts.<index>.<field>`.
    #[serde(default)]
    #[schemars(schema_with = "schema::facts_schema")]
    facts: BTreeMap<String, Value>,
    /// Match only events whose changed facts name one of these attribute
    /// codes. Not allowed with `record.migrated.v1`.
    // `default` only keeps a custom-schema `Option` optional in the schema.
    #[serde(default)]
    #[schemars(schema_with = "schema::trigger_attributes_schema")]
    attributes: Option<Vec<String>>,
    /// Match only events of records of these blueprints, by code. Omit to
    /// match every blueprint.
    #[serde(default)]
    #[schemars(schema_with = "schema::trigger_blueprints_schema")]
    blueprints: Option<Vec<String>>,
    /// Match only events with a changed fact of one of these kinds, such as
    /// `relationship_add` or `relationship_remove`. With `attributes`, the
    /// same fact must also name one of those attributes. Not allowed with
    /// `record.migrated.v1`.
    #[serde(default)]
    #[schemars(schema_with = "schema::trigger_change_kinds_schema")]
    change_kinds: Option<Vec<String>>,
    /// Match only events that added one of these system tags. Allowed with
    /// `record.created.v1` and `record.updated.v1`.
    #[serde(default)]
    #[schemars(schema_with = "schema::system_tags_schema")]
    tags_added: Option<Vec<String>>,
    /// Match only events that removed one of these system tags. Allowed with
    /// `record.updated.v1`.
    #[serde(default)]
    #[schemars(schema_with = "schema::system_tags_schema")]
    tags_removed: Option<Vec<String>>,
}
/// Schema of the typed (`format_version: 2`) triggers. [`RawTrigger::V2`]
/// reads them loosely and [`trigger`] applies these rules.
#[derive(JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[expect(
    dead_code,
    reason = "describes RawTrigger::V2 for the JSON Schema only"
)]
enum TypedTriggerSchema {
    /// Runs when started on demand for one record. Requires `format_version: 2`.
    Manual,
    /// Runs on a UTC cron schedule for one fixed record. Requires `format_version: 2`.
    Schedule {
        /// Six-field cron expression, including seconds: `sec min hour day month weekday`.
        #[schemars(regex(pattern = SIX_FIELD_CRON_PATTERN))]
        cron: String,
        /// Schedule time zone. Only `UTC` is supported.
        #[schemars(extend("enum" = [SCHEDULE_TIMEZONE]))]
        timezone: String,
        /// UUID of the record the scheduled run acts on.
        #[schemars(regex(pattern = UUID_PATTERN))]
        target_record_id: String,
    },
    /// Reserved: runs when an extension emits a versioned event. Delivery is
    /// not enabled yet. Requires `format_version: 2`.
    ExtensionEvent {
        /// Extension that emits the event.
        #[schemars(
            length(max = MAX_EXTENSION_PROVIDER_BYTES),
            regex(pattern = EXTENSION_PROVIDER_PATTERN)
        )]
        provider: String,
        /// Versioned extension event, such as `plugin.example.changed.v1`.
        #[schemars(regex(pattern = EXTENSION_EVENT_TYPE_PATTERN))]
        event_type: String,
        /// Version of the event payload contract.
        #[schemars(range(min = 1))]
        contract_version: u32,
    },
}
/// What starts the workflow.
impl JsonSchema for RawTrigger {
    fn schema_name() -> Cow<'static, str> {
        "Trigger".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let mut variants = vec![generator.subschema_for::<RawEventTrigger>().to_value()];
        if let Some(Value::Array(typed)) =
            TypedTriggerSchema::json_schema(generator).remove("oneOf")
        {
            variants.extend(typed);
        }
        json_schema!({ "description": "What starts the workflow.", "oneOf": variants })
    }
}
/// A record change the workflow makes.
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "Action")]
enum RawAction {
    /// Adds system tags to the record.
    SystemTagsAdd {
        /// Tags to add, each at most 128 bytes, without duplicates.
        #[schemars(schema_with = "schema::system_tags_schema")]
        tags: Vec<String>,
    },
    /// Removes system tags from the record.
    SystemTagsRemove {
        /// Tags to remove, without duplicates.
        #[schemars(schema_with = "schema::system_tags_schema")]
        tags: Vec<String>,
    },
    /// Merges scalar values into the record's system metadata.
    SystemMetadataMerge {
        /// Scalar values keyed by dotted metadata path, such as `review.state`.
        #[schemars(schema_with = "schema::metadata_values_schema")]
        values: BTreeMap<String, Value>,
    },
    /// Deletes keys from the record's system metadata.
    SystemMetadataDelete {
        /// Metadata keys to delete, without duplicates.
        #[schemars(schema_with = "schema::metadata_keys_schema")]
        keys: Vec<String>,
    },
    /// Writes one attribute value. Set exactly one of `fixed` and `event_field`.
    #[schemars(transform = schema::exactly_one_value_source)]
    AttributeWrite {
        /// Attribute to write.
        #[schemars(
            regex(pattern = attricat_validation::CODE_PATTERN),
            extend("x-attricat-reference" = "attribute")
        )]
        attribute_code: String,
        /// Scalar value to write.
        // `default` only keeps a custom-schema `Option` optional in the schema.
        #[serde(default)]
        #[schemars(schema_with = "schema::scalar_field_schema")]
        fixed: Option<Value>,
        /// Event fact to copy, as `facts.<index>.<field>`. Record event
        /// triggers only.
        #[schemars(regex(pattern = EVENT_FIELD_PATTERN))]
        event_field: Option<String>,
    },
    /// Applies fixed actions to every live record whose relationship
    /// attribute targets the trigger record.
    ReferencingRecordsUpdate {
        /// Relationship attribute of the referencing records.
        #[schemars(
            regex(pattern = attricat_validation::CODE_PATTERN),
            extend("x-attricat-reference" = "relationship_attribute")
        )]
        relationship_attribute: String,
        /// Most referencing records to update; more fails the action before
        /// any record changes.
        #[schemars(
            range(min = 1, max = MAX_REFERENCING_TARGETS),
            extend("default" = DEFAULT_REFERENCING_TARGETS)
        )]
        max_targets: Option<u32>,
        /// Actions applied to each referencing record. Attribute writes need
        /// `fixed` values and updates cannot nest.
        #[schemars(schema_with = "schema::nested_actions_schema")]
        actions: Vec<RawAction>,
    },
}

/// The format version that added typed (`manual`, `schedule` and
/// `extension_event`) triggers.
const TYPED_TRIGGER_FORMAT_VERSION: u32 = 2;
const FORMAT_VERSIONS: [u32; 2] = [1, TYPED_TRIGGER_FORMAT_VERSION];
const MANUAL_TRIGGER: &str = "manual";
const SCHEDULE_TRIGGER: &str = "schedule";
const EXTENSION_EVENT_TRIGGER: &str = "extension_event";
const SCHEDULE_TIMEZONE: &str = "UTC";
const REFERENCING_RECORDS_UPDATE_ACTION: &str = "referencing_records_update";
/// Matches text with at least one non-whitespace character.
const NON_BLANK_PATTERN: &str = r"\S";
const SIX_FIELD_CRON_PATTERN: &str = r"^\s*\S+(?:\s+\S+){5}\s*$";
/// The textual forms [`uuid::Uuid::parse_str`] accepts.
const UUID_PATTERN: &str = "^(?:[0-9A-Fa-f]{32}|[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}|\\{[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}\\}|urn:uuid:[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12})$";
const EXTENSION_PROVIDER_PATTERN: &str = r"^[A-Za-z0-9._-]+$";
const EXTENSION_EVENT_PREFIX: &str = "plugin.";
const EXTENSION_EVENT_SUFFIX: &str = ".v1";
const EXTENSION_EVENT_TYPE_PATTERN: &str = r"^plugin\.(?:[\s\S]*\.)?v1$";
/// A dotted path of codes, such as a metadata key.
const CODE_PATH_PATTERN: &str = r"^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*$";
/// `facts.<index>.<field>`, where the index is a `usize`.
const EVENT_FIELD_PATTERN: &str = r"^facts\.\+?[0-9]+(?:\.[A-Za-z0-9_-]+)+$";
const ENVELOPE_METADATA_PATTERN: &str = r"^metadata\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*$";

/// Default and hard upper bound for `referencing_records_update` targets.
pub(crate) const DEFAULT_REFERENCING_TARGETS: u32 = 100;
pub(crate) const MAX_REFERENCING_TARGETS: u32 = 500;
const MAX_NESTED_ACTIONS: usize = 20;
const MAX_TRIGGER_ATTRIBUTES: usize = 100;
const MAX_TRIGGER_BLUEPRINTS: usize = 100;
const MAX_EXTENSION_PROVIDER_BYTES: usize = 128;
/// Keys one system metadata delete action may remove.
const MAX_METADATA_KEYS_PER_ACTION: usize = 100;
/// Fields of a schedule cron expression, including seconds.
const CRON_FIELDS: usize = 6;

pub fn parse(source: &str) -> Result<WorkflowDefinition, WorkflowError> {
    let raw: Raw = attricat_yaml::from_str(source)?;
    if !FORMAT_VERSIONS.contains(&raw.format_version) {
        return Err(WorkflowError::UnsupportedFormatVersion(raw.format_version));
    }
    valid_code(&raw.code, "workflow code")?;
    non_empty(&raw.name, "workflow name")?;
    if raw.triggers.is_empty() {
        return Err(WorkflowError::Invalid(
            "at least one trigger is required".into(),
        ));
    }
    if raw.actions.is_empty() {
        return Err(WorkflowError::Invalid(
            "at least one action is required".into(),
        ));
    }
    let format_version = raw.format_version;
    let triggers = raw
        .triggers
        .into_iter()
        .map(|trigger_raw| trigger(trigger_raw, format_version))
        .collect::<Result<Vec<_>, _>>()?;
    let actions = raw
        .actions
        .into_iter()
        .map(action)
        .collect::<Result<Vec<_>, _>>()?;
    // Synthetic triggers never contain event facts, so dynamic reads are forbidden.
    if triggers
        .iter()
        .any(|t| matches!(t, Trigger::Manual | Trigger::Schedule { .. }))
        && actions.iter().any(|a| {
            matches!(
                a,
                Action::AttributeWrite {
                    value: ScalarSource::Event { .. },
                    ..
                }
            )
        })
    {
        return Err(WorkflowError::Invalid(
            "manual and schedule workflows require fixed action values".into(),
        ));
    }
    Ok(WorkflowDefinition {
        format_version: raw.format_version,
        code: raw.code,
        name: raw.name,
        triggers,
        actions,
    })
}
fn trigger(raw: RawTrigger, version: u32) -> Result<Trigger, WorkflowError> {
    match raw {
        RawTrigger::V1(RawEventTrigger {
            event_type,
            envelope,
            facts,
            attributes,
            blueprints,
            change_kinds,
            tags_added,
            tags_removed,
        }) => {
            if !RECORD_TRIGGER_EVENTS.contains(&event_type.as_str()) {
                return Err(WorkflowError::Invalid(format!(
                    "unsupported record workflow event type '{event_type}'"
                )));
            }
            envelope_map(&envelope)?;
            facts_map(&facts)?;
            let attributes = match attributes {
                None => Vec::new(),
                Some(codes) => {
                    if event_type == attricat_events::RECORD_MIGRATED_V1 {
                        return Err(WorkflowError::Invalid(
                            "record.migrated.v1 carries no attribute facts, so it cannot filter on attributes".into(),
                        ));
                    }
                    limited_codes(codes, "trigger attribute", MAX_TRIGGER_ATTRIBUTES)?
                }
            };
            let blueprints = match blueprints {
                None => Vec::new(),
                Some(codes) => limited_codes(codes, "trigger blueprint", MAX_TRIGGER_BLUEPRINTS)?,
            };
            let change_kinds = match change_kinds {
                None => Vec::new(),
                Some(kinds) => {
                    if event_type == attricat_events::RECORD_MIGRATED_V1 {
                        return Err(WorkflowError::Invalid(
                            "record.migrated.v1 carries no changed facts, so it cannot filter on change kinds".into(),
                        ));
                    }
                    let kinds = limited_strings(
                        kinds,
                        "trigger change kind",
                        attricat_events::CHANGE_KINDS_V1.len(),
                    )?;
                    if let Some(kind) = kinds
                        .iter()
                        .find(|kind| !attricat_events::CHANGE_KINDS_V1.contains(&kind.as_str()))
                    {
                        return Err(WorkflowError::Invalid(format!(
                            "unsupported trigger change kind '{kind}'"
                        )));
                    }
                    kinds
                }
            };
            let tags_added =
                trigger_tags(tags_added, &event_type, TAGS_ADDED_EVENTS, "tags_added")?;
            let tags_removed = trigger_tags(
                tags_removed,
                &event_type,
                TAGS_REMOVED_EVENTS,
                "tags_removed",
            )?;
            Ok(Trigger::Event {
                event_type,
                envelope,
                facts,
                attributes,
                blueprints,
                change_kinds,
                tags_added,
                tags_removed,
            })
        }
        RawTrigger::V2 {
            kind,
            cron,
            timezone,
            target_record_id,
            provider,
            event_type,
            contract_version,
        } => {
            if version != TYPED_TRIGGER_FORMAT_VERSION {
                return Err(WorkflowError::Invalid(
                    "typed triggers require format_version = 2".into(),
                ));
            }
            match kind.as_str() {
                MANUAL_TRIGGER => {
                    if cron.is_none()
                        && timezone.is_none()
                        && target_record_id.is_none()
                        && provider.is_none()
                        && event_type.is_none()
                        && contract_version.is_none()
                    {
                        Ok(Trigger::Manual)
                    } else {
                        Err(WorkflowError::Invalid(
                            "manual trigger has no fields".into(),
                        ))
                    }
                }
                SCHEDULE_TRIGGER => {
                    let cron = required(cron, "schedule cron")?;
                    let timezone = required(timezone, "schedule timezone")?;
                    let target_record_id = required(target_record_id, "schedule target_record_id")?;
                    if timezone != SCHEDULE_TIMEZONE {
                        return Err(WorkflowError::Invalid(
                            "schedule timezone must be UTC".into(),
                        ));
                    }
                    parse_six_field_cron(&cron)?;
                    if uuid::Uuid::parse_str(&target_record_id).is_err() {
                        return Err(WorkflowError::Invalid(
                            "schedule target_record_id must be a UUID".into(),
                        ));
                    }
                    if provider.is_some() || event_type.is_some() || contract_version.is_some() {
                        return Err(WorkflowError::Invalid(
                            "schedule has unsupported fields".into(),
                        ));
                    }
                    Ok(Trigger::Schedule {
                        cron,
                        timezone,
                        target_record_id,
                    })
                }
                EXTENSION_EVENT_TRIGGER => {
                    let provider = required(provider, "extension provider")?;
                    if provider.len() > MAX_EXTENSION_PROVIDER_BYTES
                        || !provider
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
                    {
                        return Err(WorkflowError::Invalid("invalid extension provider".into()));
                    }
                    let event_type = required(event_type, "extension event_type")?;
                    if !event_type.starts_with(EXTENSION_EVENT_PREFIX)
                        || !event_type.ends_with(EXTENSION_EVENT_SUFFIX)
                    {
                        return Err(WorkflowError::Invalid(
                            "extension event_type must be a versioned plugin event".into(),
                        ));
                    }
                    let contract_version = contract_version.ok_or_else(|| {
                        WorkflowError::Invalid("extension contract_version is required".into())
                    })?;
                    if contract_version == 0
                        || cron.is_some()
                        || timezone.is_some()
                        || target_record_id.is_some()
                    {
                        return Err(WorkflowError::Invalid(
                            "invalid extension_event trigger".into(),
                        ));
                    }
                    Ok(Trigger::ExtensionEvent {
                        provider,
                        event_type,
                        contract_version,
                    })
                }
                _ => Err(WorkflowError::Invalid("unsupported trigger type".into())),
            }
        }
    }
}
/// Parses the only schedule syntax accepted by the workflow contract.
///
/// The cron crate also accepts alternative field counts, so validate the
/// whitespace-delimited contract before delegating expression parsing.
pub fn parse_six_field_cron(value: &str) -> Result<Schedule, WorkflowError> {
    let invalid = || {
        WorkflowError::Invalid("schedule cron must be a valid six-field UTC cron expression".into())
    };
    if value.split_whitespace().count() != CRON_FIELDS {
        return Err(invalid());
    }
    Schedule::from_str(value).map_err(|_| invalid())
}

fn required(value: Option<String>, name: &str) -> Result<String, WorkflowError> {
    let v = value.ok_or_else(|| WorkflowError::Invalid(format!("{name} is required")))?;
    non_empty(&v, name)?;
    Ok(v)
}
pub fn compile(source: &str) -> Result<CompiledWorkflow, WorkflowError> {
    let d = parse(source)?;
    Ok(CompiledWorkflow {
        code: d.code,
        name: d.name,
        format_version: d.format_version,
        triggers: d.triggers,
        actions: d.actions,
        raw_definition_hash: raw_hash(source),
    })
}
pub fn raw_hash(source: &str) -> String {
    hex::encode(Sha256::digest(source.as_bytes()))
}
const RECORD_TRIGGER_EVENTS: &[&str] = attricat_events::RECORD_TRIGGER_EVENT_TYPES_V1;
/// Record events whose payload reports added system tags.
const TAGS_ADDED_EVENTS: &[&str] = &[
    attricat_events::RECORD_CREATED_V1,
    attricat_events::RECORD_UPDATED_V1,
];
/// Record events whose payload reports removed system tags.
const TAGS_REMOVED_EVENTS: &[&str] = &[attricat_events::RECORD_UPDATED_V1];
/// A trigger's `tags_added` or `tags_removed` filter, allowed only on
/// `event_types`.
fn trigger_tags(
    tags: Option<Vec<String>>,
    event_type: &str,
    event_types: &[&str],
    field: &str,
) -> Result<Vec<String>, WorkflowError> {
    let Some(tags) = tags else {
        return Ok(Vec::new());
    };
    if !event_types.contains(&event_type) {
        return Err(WorkflowError::Invalid(format!(
            "{event_type} does not report tag changes, so it cannot filter on {field}"
        )));
    }
    system_tags(tags)
}
const ENVELOPE_FIELDS: &[&str] = &["event_type", "aggregate_kind", "source_kind", "source_name"];
fn action(a: RawAction) -> Result<Action, WorkflowError> {
    match a {
        RawAction::SystemTagsAdd { tags } => Ok(Action::SystemTagsAdd {
            tags: system_tags(tags)?,
        }),
        RawAction::SystemTagsRemove { tags } => Ok(Action::SystemTagsRemove {
            tags: system_tags(tags)?,
        }),
        RawAction::SystemMetadataMerge { values } => {
            if values.is_empty() {
                return Err(WorkflowError::Invalid(
                    "metadata merge values cannot be empty".into(),
                ));
            };
            scalar_map(&values, "metadata merge values")?;
            Ok(Action::SystemMetadataMerge { values })
        }
        RawAction::SystemMetadataDelete { keys } => Ok(Action::SystemMetadataDelete {
            keys: limited_strings(keys, "metadata key", MAX_METADATA_KEYS_PER_ACTION)?,
        }),
        RawAction::AttributeWrite {
            attribute_code,
            fixed,
            event_field,
        } => {
            valid_code(&attribute_code, "attribute code")?;
            let value = match (fixed, event_field) {
                (Some(v), None) => {
                    scalar(&v, "attribute fixed value")?;
                    ScalarSource::Fixed { fixed: v }
                }
                (None, Some(field)) => {
                    valid_event_field(&field)?;
                    ScalarSource::Event { event_field: field }
                }
                _ => {
                    return Err(WorkflowError::Invalid(
                        "attribute_write requires exactly one of fixed or event_field".into(),
                    ));
                }
            };
            Ok(Action::AttributeWrite {
                attribute_code,
                value,
            })
        }
        RawAction::ReferencingRecordsUpdate {
            relationship_attribute,
            max_targets,
            actions,
        } => {
            valid_code(&relationship_attribute, "relationship_attribute")?;
            let max_targets = max_targets.unwrap_or(DEFAULT_REFERENCING_TARGETS);
            if max_targets == 0 || max_targets > MAX_REFERENCING_TARGETS {
                return Err(WorkflowError::Invalid(format!(
                    "max_targets must be between 1 and {MAX_REFERENCING_TARGETS}"
                )));
            }
            if actions.is_empty() || actions.len() > MAX_NESTED_ACTIONS {
                return Err(WorkflowError::Invalid(format!(
                    "referencing_records_update requires 1 to {MAX_NESTED_ACTIONS} actions"
                )));
            }
            let actions = actions
                .into_iter()
                .map(|nested| match nested {
                    RawAction::ReferencingRecordsUpdate { .. } => Err(WorkflowError::Invalid(
                        "referencing_records_update cannot be nested".into(),
                    )),
                    RawAction::AttributeWrite {
                        event_field: Some(_),
                        ..
                    } => Err(WorkflowError::Invalid(
                        "referencing_records_update attribute writes require fixed values".into(),
                    )),
                    nested => action(nested),
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Action::ReferencingRecordsUpdate {
                relationship_attribute,
                max_targets,
                actions,
            })
        }
    }
}

/// Whether a record event's payload facts name at least one of `attributes`.
/// An empty filter always matches. Facts exist only for values that actually
/// changed, so an unchanged write never satisfies a filter.
pub fn changed_attributes_match(attributes: &[String], payload: &Value) -> bool {
    changed_facts_match(attributes, &[], payload)
}
/// Whether one payload fact both names one of `attributes` and has one of
/// `change_kinds`. An empty list does not constrain its field, and two empty
/// lists always match.
pub fn changed_facts_match(
    attributes: &[String],
    change_kinds: &[String],
    payload: &Value,
) -> bool {
    let listed = |wanted: &[String], fact: &Value, field: &str| {
        wanted.is_empty()
            || fact
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|actual| wanted.iter().any(|wanted| wanted == actual))
    };
    (attributes.is_empty() && change_kinds.is_empty())
        || payload
            .get("facts")
            .and_then(Value::as_array)
            .is_some_and(|facts| {
                facts.iter().any(|fact| {
                    listed(attributes, fact, "attribute_code")
                        && listed(change_kinds, fact, "change_kind")
                })
            })
}
/// Payload fields of [`attricat_events::RecordMutationV1`] that list changed
/// system tags.
pub const TAGS_ADDED_FIELD: &str = "tags_added";
pub const TAGS_REMOVED_FIELD: &str = "tags_removed";
/// Whether a record event's payload `field` ([`TAGS_ADDED_FIELD`] or
/// [`TAGS_REMOVED_FIELD`])
/// holds at least one of `tags`. An empty filter always matches.
pub fn changed_tags_match(tags: &[String], payload: &Value, field: &str) -> bool {
    tags.is_empty()
        || payload
            .get(field)
            .and_then(Value::as_array)
            .is_some_and(|changed| {
                changed
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|tag| tags.iter().any(|wanted| wanted == tag))
            })
}
fn non_empty(v: &str, n: &str) -> Result<(), WorkflowError> {
    if v.trim().is_empty() {
        Err(WorkflowError::Invalid(format!("{n} cannot be empty")))
    } else {
        Ok(())
    }
}
fn valid_code(v: &str, n: &str) -> Result<(), WorkflowError> {
    if !is_valid_code(v) {
        Err(WorkflowError::Invalid(format!("invalid {n}")))
    } else {
        Ok(())
    }
}
fn valid_path(v: &str, n: &str) -> Result<(), WorkflowError> {
    if v.split('.').all(is_valid_code) {
        Ok(())
    } else {
        Err(WorkflowError::Invalid(format!("invalid {n}")))
    }
}
fn scalar(v: &Value, n: &str) -> Result<(), WorkflowError> {
    if v.is_string() || v.is_number() || v.is_boolean() || v.is_null() {
        Ok(())
    } else {
        Err(WorkflowError::Invalid(format!("{n} must be a scalar")))
    }
}
fn scalar_map(m: &BTreeMap<String, Value>, n: &str) -> Result<(), WorkflowError> {
    for (k, v) in m {
        valid_path(k, n)?;
        scalar(v, n)?
    }
    Ok(())
}
fn envelope_map(m: &BTreeMap<String, Value>) -> Result<(), WorkflowError> {
    for (key, value) in m {
        let valid = ENVELOPE_FIELDS.contains(&key.as_str())
            || key
                .strip_prefix("metadata.")
                .is_some_and(|p| !p.is_empty() && p.split('.').all(is_valid_code));
        if !valid {
            return Err(WorkflowError::Invalid(format!(
                "unsupported trigger envelope field '{key}'"
            )));
        }
        scalar(value, "trigger envelope")?
    }
    Ok(())
}
/// Whether `path` is `facts.<index>.<field>`: an event fact by position and
/// a field of it, which may be nested.
fn is_fact_path(path: &str) -> bool {
    let parts: Vec<_> = path.split('.').collect();
    parts.len() >= 3
        && parts[0] == "facts"
        && parts[1].parse::<usize>().is_ok()
        && parts[2..].iter().all(|part| is_valid_code(part))
}
fn facts_map(m: &BTreeMap<String, Value>) -> Result<(), WorkflowError> {
    for (key, value) in m {
        if !is_fact_path(key) {
            return Err(WorkflowError::Invalid(format!(
                "unsupported trigger fact path '{key}'"
            )));
        }
        scalar(value, "trigger facts")?
    }
    Ok(())
}
fn valid_event_field(v: &str) -> Result<(), WorkflowError> {
    if is_fact_path(v) {
        Ok(())
    } else {
        Err(WorkflowError::Invalid(
            "event_field must be a facts.<index>.<field> path".into(),
        ))
    }
}
fn limited_strings(
    values: Vec<String>,
    name: &str,
    max: usize,
) -> Result<Vec<String>, WorkflowError> {
    if values.is_empty() {
        return Err(WorkflowError::Invalid(format!("{name}s cannot be empty")));
    }
    if values.len() > max {
        return Err(WorkflowError::Invalid(format!(
            "at most {max} {name}s are allowed"
        )));
    }
    let mut seen = HashSet::new();
    for v in &values {
        non_empty(v, name)?;
        if !seen.insert(v) {
            return Err(WorkflowError::Invalid(format!("duplicate {name}")));
        }
    }
    Ok(values)
}
/// A non-empty list of at most `max` distinct codes.
fn limited_codes(codes: Vec<String>, name: &str, max: usize) -> Result<Vec<String>, WorkflowError> {
    let codes = limited_strings(codes, name, max)?;
    for code in &codes {
        valid_code(code, &format!("{name} code"))?;
    }
    Ok(codes)
}
/// A tag action's tags: no more than a record may carry, each within the
/// stored system-tag length.
fn system_tags(tags: Vec<String>) -> Result<Vec<String>, WorkflowError> {
    let tags = limited_strings(tags, "tag", MAX_SYSTEM_TAGS)?;
    if tags.iter().any(|tag| tag.len() > MAX_TAG_LENGTH) {
        return Err(WorkflowError::Invalid(format!(
            "tag must be no longer than {MAX_TAG_LENGTH} bytes"
        )));
    }
    Ok(tags)
}
#[cfg(test)]
mod tests;

//! JSON Schema shaping for the workflow definition contract.

use schemars::{Schema, SchemaGenerator, json_schema};
use serde_json::{Value, json};

use super::{
    CODE_PATH_PATTERN, ENVELOPE_FIELDS, ENVELOPE_METADATA_PATTERN, EVENT_FIELD_PATTERN,
    MANUAL_TRIGGER, MAX_METADATA_KEYS_PER_ACTION, MAX_NESTED_ACTIONS, MAX_SYSTEM_TAGS,
    MAX_TAG_LENGTH, MAX_TRIGGER_ATTRIBUTES, MAX_TRIGGER_BLUEPRINTS, NON_BLANK_PATTERN,
    REFERENCING_RECORDS_UPDATE_ACTION, RawAction, SCHEDULE_TRIGGER, TAGS_ADDED_EVENTS,
    TAGS_REMOVED_EVENTS,
};

/// YAML values a trigger filter or written value may hold.
fn scalar_schema() -> Value {
    json!({ "type": ["string", "number", "boolean"] })
}
pub(super) fn scalar_field_schema(_: &mut SchemaGenerator) -> Schema {
    Schema::try_from(scalar_schema()).expect("scalar schema is an object")
}
pub(super) fn envelope_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "default": {},
        "propertyNames": {
            "anyOf": [{ "enum": ENVELOPE_FIELDS }, { "pattern": ENVELOPE_METADATA_PATTERN }]
        },
        "additionalProperties": scalar_schema(),
        "x-attricat-key-suggestions": ENVELOPE_FIELDS,
    })
}
pub(super) fn facts_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "default": {},
        "propertyNames": { "pattern": EVENT_FIELD_PATTERN },
        "additionalProperties": scalar_schema(),
    })
}
pub(super) fn trigger_attributes_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "minItems": 1,
        "maxItems": MAX_TRIGGER_ATTRIBUTES,
        "uniqueItems": true,
        "items": {
            "type": "string",
            "pattern": attricat_validation::CODE_PATTERN,
            "x-attricat-reference": "attribute",
        },
    })
}
pub(super) fn trigger_blueprints_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "minItems": 1,
        "maxItems": MAX_TRIGGER_BLUEPRINTS,
        "uniqueItems": true,
        "items": {
            "type": "string",
            "pattern": attricat_validation::CODE_PATTERN,
            "x-attricat-reference": "blueprint",
        },
    })
}
pub(super) fn trigger_change_kinds_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "minItems": 1,
        "uniqueItems": true,
        "items": { "enum": attricat_events::CHANGE_KINDS_V1 },
    })
}
/// The parser limits a tag to [`MAX_TAG_LENGTH`] UTF-8 bytes, which JSON
/// Schema cannot express: `maxLength` counts characters. A string within the
/// byte limit never has more characters than bytes, so the same number as
/// `maxLength` never rejects a valid tag; the description states the real limit
/// for the longer non-ASCII tags only the parser rejects.
pub(super) fn system_tags_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "minItems": 1,
        "maxItems": MAX_SYSTEM_TAGS,
        "uniqueItems": true,
        "items": {
            "type": "string",
            "description": format!("At most {MAX_TAG_LENGTH} bytes of UTF-8."),
            "maxLength": MAX_TAG_LENGTH,
            "pattern": NON_BLANK_PATTERN,
        },
    })
}
pub(super) fn metadata_values_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "object",
        "minProperties": 1,
        "propertyNames": { "pattern": CODE_PATH_PATTERN },
        "additionalProperties": scalar_schema(),
    })
}
pub(super) fn metadata_keys_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "minItems": 1,
        "maxItems": MAX_METADATA_KEYS_PER_ACTION,
        "uniqueItems": true,
        "items": { "type": "string", "pattern": NON_BLANK_PATTERN },
    })
}
pub(super) fn nested_actions_schema(generator: &mut SchemaGenerator) -> Schema {
    let action = generator.subschema_for::<RawAction>();
    json_schema!({
        "type": "array",
        "minItems": 1,
        "maxItems": MAX_NESTED_ACTIONS,
        "items": {
            "$ref": action.get("$ref"),
            "not": {
                "anyOf": [
                    {
                        "properties": { "type": { "const": REFERENCING_RECORDS_UPDATE_ACTION } },
                        "required": ["type"],
                    },
                    { "required": ["event_field"] },
                ]
            },
        },
    })
}
pub(super) fn exactly_one_value_source(schema: &mut Schema) {
    schema.insert("if".into(), json!({ "required": ["fixed"] }));
    schema.insert(
        "then".into(),
        json!({ "not": { "required": ["event_field"] } }),
    );
    schema.insert("else".into(), json!({ "required": ["event_field"] }));
}
pub(super) fn event_trigger_rules(schema: &mut Schema) {
    let event_type_not_in = |event_types: &[&str]| {
        json!({
            "properties": { "event_type": { "not": { "enum": event_types } } },
            "required": ["event_type"],
        })
    };
    schema.insert(
        "allOf".into(),
        json!([
            {
                "if": {
                    "properties": { "event_type": { "const": attricat_events::RECORD_MIGRATED_V1 } },
                    "required": ["event_type"],
                },
                "then": {
                    "not": { "anyOf": [{ "required": ["attributes"] }, { "required": ["change_kinds"] }] }
                },
            },
            {
                "if": event_type_not_in(TAGS_ADDED_EVENTS),
                "then": { "not": { "required": ["tags_added"] } },
            },
            {
                "if": event_type_not_in(TAGS_REMOVED_EVENTS),
                "then": { "not": { "required": ["tags_removed"] } },
            },
        ]),
    );
}
pub(super) fn definition_cross_field_rules(schema: &mut Schema) {
    schema.insert(
        "allOf".into(),
        json!([
            {
                "description": "Format version 1 accepts only record event triggers.",
                "if": {
                    "properties": { "format_version": { "const": 1 } },
                    "required": ["format_version"],
                },
                "then": {
                    "properties": { "triggers": { "items": { "not": { "required": ["type"] } } } }
                },
            },
            {
                "description": "Manual and schedule triggers carry no event facts, so attribute writes need fixed values.",
                "if": {
                    "properties": {
                        "triggers": {
                            "contains": {
                                "properties": {
                                    "type": { "enum": [MANUAL_TRIGGER, SCHEDULE_TRIGGER] }
                                },
                                "required": ["type"],
                            }
                        }
                    },
                    "required": ["triggers"],
                },
                "then": {
                    "properties": {
                        "actions": { "items": { "not": { "required": ["event_field"] } } }
                    }
                },
            },
        ]),
    );
}

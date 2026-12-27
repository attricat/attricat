use serde_json::json;

use super::*;

#[test]
fn v1_remains_compatible() {
    assert!(parse("format_version: 1\ncode: x\nname: x\ntriggers:\n  - event_type: record.updated.v1\nactions:\n  - type: system_tags_add\n    tags: [x]").is_ok())
}
#[test]
fn v2_manual_and_utc_schedule_are_strict() {
    assert!(parse("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [x]").is_ok());
    assert!(parse("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: schedule\n    cron: '0 */5 * * * *'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'\nactions:\n  - type: system_tags_add\n    tags: [x]").is_ok());
    assert!(parse("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: schedule\n    cron: '0 */5 * * * *'\n    timezone: America/New_York\n    target_record_id: '00000000-0000-0000-0000-000000000001'\nactions:\n  - type: system_tags_add\n    tags: [x]").is_err());
    for cron in ["*/5 * * * *", "0 0 */5 * * * *"] {
        assert!(parse(&format!("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: schedule\n    cron: '{cron}'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err());
    }
}
#[test]
fn extension_contract_is_explicit_but_not_generic() {
    assert!(parse("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: extension_event\n    provider: example\n    event_type: plugin.example.changed.v1\n    contract_version: 1\nactions:\n  - type: system_tags_add\n    tags: [x]").is_ok());
    assert!(parse("format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: extension_event\n    provider: example\n    event_type: record.updated.v1\n    contract_version: 1\nactions:\n  - type: system_tags_add\n    tags: [x]").is_err())
}

const HEAD: &str = "format_version: 2\ncode: x\nname: x\n";

#[test]
fn event_trigger_filters_on_changed_attributes() {
    let parsed = parse(&format!("{HEAD}triggers:\n  - event_type: attribute_value.changed.v1\n    attributes: [body, title]\nactions:\n  - type: system_tags_add\n    tags: [x]")).unwrap();
    let Trigger::Event { attributes, .. } = &parsed.triggers[0] else {
        panic!("expected an event trigger")
    };
    assert_eq!(attributes, &["body".to_owned(), "title".to_owned()]);
    for invalid in [
        "attributes: []",
        "attributes: [a, a]",
        "attributes: [Not A Code]",
    ] {
        assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\n    {invalid}\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err(), "{invalid}");
    }
    assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.migrated.v1\n    attributes: [a]\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err());
    assert!(parse(&format!("{HEAD}triggers:\n  - type: manual\n    attributes: [a]\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err());
}

#[test]
fn event_trigger_filters_on_change_kinds() {
    let parsed = parse(&format!("{HEAD}triggers:\n  - event_type: relationship.changed.v1\n    attributes: [license]\n    change_kinds: [relationship_add]\nactions:\n  - type: system_tags_add\n    tags: [x]")).unwrap();
    let Trigger::Event { change_kinds, .. } = &parsed.triggers[0] else {
        panic!("expected an event trigger")
    };
    assert_eq!(change_kinds, &["relationship_add".to_owned()]);
    for invalid in [
        "change_kinds: []",
        "change_kinds: [set, set]",
        "change_kinds: [linked]",
    ] {
        assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\n    {invalid}\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err(), "{invalid}");
    }
    assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.migrated.v1\n    change_kinds: [set]\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err());
}

#[test]
fn event_trigger_filters_on_tag_changes() {
    let parsed = parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\n    tags_added: [approved]\n    tags_removed: [draft]\nactions:\n  - type: system_tags_add\n    tags: [x]")).unwrap();
    let Trigger::Event {
        tags_added,
        tags_removed,
        ..
    } = &parsed.triggers[0]
    else {
        panic!("expected an event trigger")
    };
    assert_eq!(tags_added, &["approved".to_owned()]);
    assert_eq!(tags_removed, &["draft".to_owned()]);
    assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.created.v1\n    tags_added: [approved]\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_ok());
    for (event_type, filter) in [
        ("record.created.v1", "tags_removed: [draft]"),
        ("relationship.changed.v1", "tags_added: [approved]"),
        ("record.updated.v1", "tags_added: []"),
        ("record.updated.v1", "tags_added: [a, a]"),
    ] {
        assert!(parse(&format!("{HEAD}triggers:\n  - event_type: '{event_type}'\n    {filter}\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err(), "{event_type} {filter}");
    }
}

#[test]
fn changed_facts_match_one_fact_on_both_filters() {
    let payload = json!({"facts":[
        {"attribute_code":"license","change_kind":"relationship_remove"},
        {"attribute_code":"owner","change_kind":"relationship_add"},
    ]});
    let codes = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
    assert!(changed_facts_match(&[], &[], &payload));
    assert!(changed_facts_match(
        &[],
        &codes(&["relationship_add"]),
        &payload
    ));
    assert!(changed_facts_match(
        &codes(&["license"]),
        &codes(&["relationship_remove"]),
        &payload
    ));
    assert!(!changed_facts_match(
        &codes(&["license"]),
        &codes(&["relationship_add"]),
        &payload
    ));
    assert!(!changed_facts_match(&[], &codes(&["set"]), &payload));
}

#[test]
fn changed_tags_match_the_named_payload_field() {
    let payload = json!({"tags_added":["approved"],"tags_removed":["draft"]});
    let tags = |values: &[&str]| values.iter().map(|v| (*v).to_owned()).collect::<Vec<_>>();
    assert!(changed_tags_match(&[], &json!({}), TAGS_ADDED_FIELD));
    assert!(changed_tags_match(
        &tags(&["x", "approved"]),
        &payload,
        TAGS_ADDED_FIELD
    ));
    assert!(!changed_tags_match(
        &tags(&["approved"]),
        &payload,
        TAGS_REMOVED_FIELD
    ));
    assert!(changed_tags_match(
        &tags(&["draft"]),
        &payload,
        TAGS_REMOVED_FIELD
    ));
    assert!(!changed_tags_match(
        &tags(&["approved"]),
        &json!({}),
        TAGS_ADDED_FIELD
    ));
}

#[test]
fn event_trigger_filters_on_blueprints() {
    let parsed = parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\n    blueprints: [product, service]\nactions:\n  - type: system_tags_add\n    tags: [x]")).unwrap();
    let Trigger::Event { blueprints, .. } = &parsed.triggers[0] else {
        panic!("expected an event trigger")
    };
    assert_eq!(blueprints, &["product".to_owned(), "service".to_owned()]);
    for invalid in [
        "blueprints: []",
        "blueprints: [a, a]",
        "blueprints: [Not A Code]",
    ] {
        assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\n    {invalid}\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err(), "{invalid}");
    }
    assert!(parse(&format!("{HEAD}triggers:\n  - type: manual\n    blueprints: [a]\nactions:\n  - type: system_tags_add\n    tags: [x]")).is_err());
}

#[test]
fn stored_plans_without_attribute_filters_still_deserialize() {
    let stored = serde_json::json!({"type":"event","event_type":"record.updated.v1","envelope":{},"facts":{}});
    let trigger: Trigger = serde_json::from_value(stored.clone()).unwrap();
    assert!(
        matches!(&trigger, Trigger::Event { attributes, blueprints, .. } if attributes.is_empty() && blueprints.is_empty())
    );
    assert_eq!(serde_json::to_value(&trigger).unwrap(), stored);
}

#[test]
fn changed_attribute_matching_reads_fact_codes() {
    let payload =
        serde_json::json!({"facts":[{"attribute_code":"title"},{"attribute_code":"license"}]});
    assert!(changed_facts_match(&[], &[], &payload));
    assert!(changed_facts_match(&["license".into()], &[], &payload));
    assert!(!changed_facts_match(&["body".into()], &[], &payload));
    assert!(!changed_facts_match(
        &["body".into()],
        &[],
        &serde_json::json!({"facts":[]})
    ));
    assert!(!changed_facts_match(
        &["body".into()],
        &[],
        &serde_json::json!({})
    ));
}

#[test]
fn referencing_update_is_bounded_and_fixed() {
    let ok = parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\nactions:\n  - type: referencing_records_update\n    relationship_attribute: license\n    max_targets: 25\n    actions:\n      - type: attribute_write\n        attribute_code: status\n        fixed: in_review\n      - type: system_tags_add\n        tags: [needs-review]")).unwrap();
    assert_eq!(
        ok.actions[0],
        Action::ReferencingRecordsUpdate {
            relationship_attribute: "license".into(),
            max_targets: 25,
            actions: vec![
                Action::AttributeWrite {
                    attribute_code: "status".into(),
                    value: ScalarSource::Fixed {
                        fixed: "in_review".into()
                    },
                },
                Action::SystemTagsAdd {
                    tags: vec!["needs-review".into()]
                },
            ],
        }
    );
    let default = parse(&format!("{HEAD}triggers:\n  - type: manual\nactions:\n  - type: referencing_records_update\n    relationship_attribute: license\n    actions:\n      - type: system_tags_add\n        tags: [x]")).unwrap();
    assert!(matches!(
        default.actions[0],
        Action::ReferencingRecordsUpdate {
            max_targets: DEFAULT_REFERENCING_TARGETS,
            ..
        }
    ));
    for invalid in [
        "max_targets: 0\n    actions:\n      - {type: system_tags_add, tags: [x]}",
        "max_targets: 501\n    actions:\n      - {type: system_tags_add, tags: [x]}",
        "actions: []",
        "actions:\n      - {type: attribute_write, attribute_code: status, event_field: facts.0.after_value}",
        "actions:\n      - type: referencing_records_update\n        relationship_attribute: x\n        actions:\n          - {type: system_tags_add, tags: [x]}",
        "unknown: 1\n    actions:\n      - {type: system_tags_add, tags: [x]}",
    ] {
        assert!(parse(&format!("{HEAD}triggers:\n  - event_type: record.updated.v1\nactions:\n  - type: referencing_records_update\n    relationship_attribute: license\n    {invalid}")).is_err(), "{invalid}");
    }
    let compiled = compile(&format!("{HEAD}triggers:\n  - type: manual\nactions:\n  - type: referencing_records_update\n    relationship_attribute: license\n    actions:\n      - type: system_tags_add\n        tags: [x]")).unwrap();
    let round_trip: CompiledWorkflow =
        serde_json::from_value(serde_json::to_value(&compiled).unwrap()).unwrap();
    assert_eq!(round_trip, compiled);
}

/// The JSON Schema for workflow definition YAML, published as
/// `contracts/workflow-definition-v1.schema.json` for the web editor.
fn definition_json_schema() -> serde_json::Value {
    schemars::generate::SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<Raw>()
        .to_value()
}

const CONTRACT: &str = "contracts/workflow-definition-v1.schema.json";
const UPDATE_CONTRACTS: &str = "UPDATE_CONTRACTS";

#[test]
fn definition_schema_contract_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(CONTRACT);
    let mut rendered = serde_json::to_string_pretty(&definition_json_schema()).unwrap();
    rendered.push('\n');
    if std::env::var_os(UPDATE_CONTRACTS).is_some() {
        std::fs::write(&path, rendered).unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == rendered,
        "{CONTRACT} is stale; run `just contracts`"
    );
}

const EVENT_WORKFLOW: &str = "format_version: 2\ncode: review-license\nname: Review license\ntriggers:\n  - event_type: attribute_value.changed.v1\n    attributes: [license]\n    envelope: {source_kind: api}\n    facts: {\"facts.0.attribute_code\": license}\nactions:\n  - type: attribute_write\n    attribute_code: status\n    event_field: facts.0.after_value\n  - type: referencing_records_update\n    relationship_attribute: license\n    max_targets: 25\n    actions:\n      - type: attribute_write\n        attribute_code: status\n        fixed: in_review\n      - type: system_tags_add\n        tags: [needs-review]\n  - type: system_metadata_merge\n    values: {\"review.state\": open}";
const SCHEDULE_WORKFLOW: &str = "format_version: 2\ncode: x\nname: x\ntriggers:\n  - type: schedule\n    cron: '0 */5 * * * *'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'\n  - type: extension_event\n    provider: example\n    event_type: plugin.example.changed.v1\n    contract_version: 1\nactions:\n  - type: system_tags_add\n    tags: [x]\n  - type: system_metadata_delete\n    keys: [review.state]";

#[test]
fn schema_matches_parser_for_representative_definitions() {
    let schema = definition_json_schema();
    let fixed_write = "type: attribute_write\n    attribute_code: status\n    fixed: done";
    for (definition, accepted) in [
        (EVENT_WORKFLOW.to_owned(), true),
        (SCHEDULE_WORKFLOW.to_owned(), true),
        (EVENT_WORKFLOW.replace("format_version: 2", "format_version: 1"), true),
        (EVENT_WORKFLOW.replace("format_version: 2", "format_version: 3"), false),
        (EVENT_WORKFLOW.replace("name: Review license\n", ""), false),
        (EVENT_WORKFLOW.replace("name: Review license", "name: ' '"), false),
        (format!("{EVENT_WORKFLOW}\nlabel: Review"), false),
        (
            EVENT_WORKFLOW.replace("attribute_value.changed.v1", "record.migrated.v1"),
            false,
        ),
        (
            EVENT_WORKFLOW.replace("attribute_value.changed.v1", "record.deleted.v1"),
            false,
        ),
        (EVENT_WORKFLOW.replace("\n    attributes: [license]", ""), true),
        (
            EVENT_WORKFLOW
                .replace("\n    attributes: [license]", "")
                .replace("attribute_value.changed.v1", "record.migrated.v1"),
            true,
        ),
        (
            EVENT_WORKFLOW.replace("\n    attributes: [license]", "\n    attributes: [license]\n    change_kinds: [set, replace]"),
            true,
        ),
        (
            EVENT_WORKFLOW.replace("\n    attributes: [license]", "\n    change_kinds: [linked]"),
            false,
        ),
        (
            EVENT_WORKFLOW
                .replace("\n    attributes: [license]", "\n    change_kinds: [set]")
                .replace("attribute_value.changed.v1", "record.migrated.v1"),
            false,
        ),
        (
            EVENT_WORKFLOW
                .replace("\n    attributes: [license]", "\n    tags_added: [a]\n    tags_removed: [b]")
                .replace("attribute_value.changed.v1", "record.updated.v1"),
            true,
        ),
        (
            EVENT_WORKFLOW
                .replace("\n    attributes: [license]", "\n    tags_added: [a]")
                .replace("attribute_value.changed.v1", "record.created.v1"),
            true,
        ),
        (
            EVENT_WORKFLOW
                .replace("\n    attributes: [license]", "\n    tags_removed: [a]")
                .replace("attribute_value.changed.v1", "record.created.v1"),
            false,
        ),
        (EVENT_WORKFLOW.replace("\n    attributes: [license]", "\n    tags_added: [a]"), false),
        (EVENT_WORKFLOW.replace("source_kind:", "origin:"), false),
        (EVENT_WORKFLOW.replace("\"facts.0.attribute_code\"", "\"facts.x.attribute_code\""), false),
        (EVENT_WORKFLOW.replace("max_targets: 25", "max_targets: 501"), false),
        (
            EVENT_WORKFLOW.replace("fixed: in_review", "event_field: facts.0.after_value"),
            false,
        ),
        (
            EVENT_WORKFLOW.replace("event_field: facts.0.after_value", "fixed: x\n    event_field: facts.0.after_value"),
            false,
        ),
        (EVENT_WORKFLOW.replace("type: system_tags_add", "type: system_tags_set"), false),
        (EVENT_WORKFLOW.replace("tags: [needs-review]", "tags: [a, a]"), false),
        (EVENT_WORKFLOW.replace("{\"review.state\": open}", "{}"), false),
        (SCHEDULE_WORKFLOW.replace("format_version: 2", "format_version: 1"), false),
        (SCHEDULE_WORKFLOW.replace("timezone: UTC", "timezone: Europe/Warsaw"), false),
        (SCHEDULE_WORKFLOW.replace("cron: '0 */5 * * * *'", "cron: '*/5 * * * *'"), false),
        (SCHEDULE_WORKFLOW.replace("00000000-0000-0000-0000-000000000001", "record-1"), false),
        (SCHEDULE_WORKFLOW.replace("plugin.example.changed.v1", "record.updated.v1"), false),
        (SCHEDULE_WORKFLOW.replace("contract_version: 1", "contract_version: 0"), false),
        (SCHEDULE_WORKFLOW.replace("keys: [review.state]", "keys: []"), false),
        (
            SCHEDULE_WORKFLOW.replace("type: system_tags_add\n    tags: [x]", fixed_write),
            true,
        ),
        (
            SCHEDULE_WORKFLOW.replace(
                "type: system_tags_add\n    tags: [x]",
                "type: attribute_write\n    attribute_code: status\n    event_field: facts.0.after_value",
            ),
            false,
        ),
        (
            SCHEDULE_WORKFLOW.replace("type: schedule\n    cron: '0 */5 * * * *'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'", "type: manual"),
            true,
        ),
        (
            SCHEDULE_WORKFLOW.replace("type: schedule\n    cron: '0 */5 * * * *'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'", "type: manual\n    attributes: [a]"),
            false,
        ),
    ] {
        assert_eq!(parse(&definition).is_ok(), accepted, "{definition}");
        let instance =
            attricat_yaml::from_str::<serde_json::Value>(&definition).unwrap();
        let violations = attricat_validation::validate_json_schema(&schema, &instance).unwrap();
        assert_eq!(
            violations.is_empty(),
            accepted,
            "{definition}: {violations:?}"
        );
    }
}

#[test]
fn tag_length_counts_bytes_and_the_schema_never_rejects_a_valid_tag() {
    let schema = definition_json_schema();
    let with_tag = |tag: String| EVENT_WORKFLOW.replace("[needs-review]", &format!("['{tag}']"));
    let schema_accepts = |definition: &str| {
        let instance = attricat_yaml::from_str::<serde_json::Value>(definition).unwrap();
        attricat_validation::validate_json_schema(&schema, &instance)
            .unwrap()
            .is_empty()
    };
    for (tag, accepted) in [
        ("a".repeat(MAX_TAG_LENGTH), true),
        ("a".repeat(MAX_TAG_LENGTH + 1), false),
        ("é".repeat(MAX_TAG_LENGTH / 2), true),
    ] {
        let definition = with_tag(tag);
        assert_eq!(parse(&definition).is_ok(), accepted, "{definition}");
        assert_eq!(schema_accepts(&definition), accepted, "{definition}");
    }
    // Within the character bound but over the byte limit: only the parser
    // can tell.
    let definition = with_tag("é".repeat(MAX_TAG_LENGTH / 2 + 1));
    assert!(parse(&definition).is_err());
    assert!(schema_accepts(&definition));
}

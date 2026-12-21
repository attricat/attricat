//! Versioned status metadata attached to a string attribute's JSON Schema.
use crate::predicate::{Check, MAX_TRANSITION_CONDITIONS, Usage, validate_checks};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

pub const STATUS_KEY: &str = "x-attricat-status";
pub const COLOR_KEY: &str = "color";
pub const LEGACY_TONE_KEY: &str = "tone";
const STATUS_TONES: &[&str] = &["default", "success", "warning", "error", "info"];
/// Attribute selectors in lock and approval lists: a blueprint attribute code
/// or a qualified `namespace:code` reusable attribute.
const ATTRIBUTE_SELECTOR_PATTERN: &str = "^[A-Za-z0-9_-]+(:[A-Za-z0-9_-]+)?$";
/// About one hundred years.
pub const MAX_RETENTION_DAYS: i64 = 36_600;

/// Attributes made read-only by a status, or covered by an approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusCoverage {
    /// Every attribute, relationship and file of the record except the status
    /// attribute that declares the coverage.
    All,
    Attributes(Vec<String>),
}

impl StatusCoverage {
    pub fn parse(value: &Value) -> Option<Self> {
        match value {
            Value::String(all) if all == "all" => Some(Self::All),
            Value::Array(codes) => Some(Self::Attributes(
                codes
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            )),
            _ => None,
        }
    }

    /// Whether `code` is covered. `status_code` is the declaring attribute,
    /// which `All` never covers: its changes are governed by transitions.
    pub fn covers(&self, code: &str, status_code: &str) -> bool {
        match self {
            Self::All => code != status_code,
            Self::Attributes(codes) => codes.iter().any(|item| item == code),
        }
    }
}

/// The approval declared by a status option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusApproval {
    pub covers: StatusCoverage,
    pub void_to: String,
}

/// Restrictions declared on one transition edge.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransitionRequirements {
    pub code: Option<String>,
    pub permission: Option<String>,
    pub roles: Vec<String>,
    pub separate_from: Vec<String>,
}

impl TransitionRequirements {
    pub fn is_restricted(&self) -> bool {
        self.permission.is_some() || !self.roles.is_empty() || !self.separate_from.is_empty()
    }
}

/// The options a status annotation declares.
fn status_options(schema: &Value) -> Option<&Vec<Value>> {
    schema.get(STATUS_KEY)?.get("options")?.as_array()
}

/// The transition edges a status annotation declares, as written; `None`
/// when transitions are unrestricted.
fn declared_transitions(schema: &Value) -> Option<&Vec<Value>> {
    schema.get(STATUS_KEY)?.get("transitions")?.as_array()
}

fn status_option<'a>(schema: &'a Value, code: &Value) -> Option<&'a Value> {
    status_options(schema)?
        .iter()
        .find(|option| &option["code"] == code)
}

/// The lock declared by the option `code`; absent and unknown codes lock nothing.
pub fn status_lock(schema: &Value, code: &Value) -> Option<StatusCoverage> {
    StatusCoverage::parse(status_option(schema, code)?.get("lock")?)
}

pub fn status_approval(schema: &Value, code: &Value) -> Option<StatusApproval> {
    let approval = status_option(schema, code)?.get("approval")?;
    Some(StatusApproval {
        covers: StatusCoverage::parse(&approval["covers"])?,
        void_to: approval["void_to"].as_str()?.to_owned(),
    })
}

pub fn status_retention_days(schema: &Value, code: &Value) -> Option<i64> {
    status_option(schema, code)?.get("retention_days")?.as_i64()
}

/// Whether any option declares a lock, an approval or a retention period.
pub fn has_record_controls(schema: &Value) -> bool {
    status_options(schema).is_some_and(|options| {
        options.iter().any(|option| {
            option.get("lock").is_some()
                || option.get("approval").is_some()
                || option.get("retention_days").is_some()
        })
    })
}

/// The restrictions of the declared edge for a change. Unchanged values,
/// undeclared edges and unrestricted graphs have none.
pub fn transition_requirements(
    schema: &Value,
    before: &Value,
    after: &Value,
) -> TransitionRequirements {
    find_edge(schema, before, after)
        .map(|edge| edge.requirements())
        .unwrap_or_default()
}

pub(crate) fn status_configuration_schema() -> Value {
    let mut colors = STATUS_TONES.to_vec();
    colors.extend(
        attricat_domain::tag_colors::TagColor::ALL
            .iter()
            .map(|color| color.as_str()),
    );
    let code = serde_json::json!({"type": "string", "minLength": 1, "maxLength": 128, "pattern": super::CODE_PATTERN});
    let coverage = |description: &str| {
        serde_json::json!({"description": description, "oneOf": [
            {"const": "all"},
            {"type": "array", "minItems": 1, "maxItems": 500, "uniqueItems": true, "items": {
                "type": "string", "minLength": 1, "maxLength": 257, "pattern": ATTRIBUTE_SELECTOR_PATTERN
            }}
        ]})
    };
    let described = |schema: &Value, description: &str| {
        let mut schema = schema.clone();
        schema["description"] = Value::from(description);
        schema
    };
    let conditions = serde_json::json!({"type": "array", "maxItems": MAX_TRANSITION_CONDITIONS,
        "description": "Checks that must hold for the record before the change is allowed, with the predicate shape of record checks. Synchronous-safe predicates only.",
        "items": {
        "type": "object", "additionalProperties": false, "required": ["code", "predicate"],
        "properties": {
            "code": described(&code, "Names the condition in errors."),
            "message": {"type": "string", "minLength": 1, "maxLength": crate::predicate::MAX_MESSAGE_LENGTH,
                "description": "Shown when the condition is not met, instead of the default message."},
            "predicate": {"type": "object", "required": ["type"], "properties": {"type": {"type": "string"}},
                "description": "What must hold for the record."}
        }
    }});
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Attricat status control v1",
        "type": "object", "additionalProperties": false,
        "required": ["version", "options"],
        "properties": {
            "version": {"const": 1, "description": "Version of the status annotation; always 1."},
            "options": {"type": "array", "minItems": 1, "maxItems": 100,
                "description": "One option per `enum` code, in display order.",
                "items": {
                "type": "object", "additionalProperties": false, "required": ["code", "label"],
                "not": {"required": [COLOR_KEY, LEGACY_TONE_KEY]},
                "properties": {
                    "code": described(&code, "The `enum` value this option describes."),
                    "label": {"type": "string", "minLength": 1, "maxLength": 200,
                        "description": "Name shown for the status. May use `{{key}}` lexicon references."},
                    COLOR_KEY: {"enum": colors, "description": "Color of the status chip."},
                    LEGACY_TONE_KEY: {"enum": STATUS_TONES, "deprecated": true,
                        "description": "Legacy spelling of color. Do not specify both."},
                    "lock": coverage("Makes the covered attributes read-only in this status and blocks deleting the record: `\"all\"` or attribute codes (`namespace:code` for reusable attributes). Requires `transitions`."),
                    "approval": {
                        "type": "object", "additionalProperties": false, "required": ["covers", "void_to"],
                        "description": "Records an approval bound to the covered content; changing that content moves the record to `void_to`.",
                        "properties": {
                            "covers": coverage("The attributes the approval covers: `\"all\"` or attribute codes."),
                            "void_to": described(&code, "The option a change to covered content moves the record to.")
                        }
                    },
                    "retention_days": {"type": "integer", "minimum": 1, "maximum": MAX_RETENTION_DAYS,
                        "description": "Days the locked attributes' files are held. Requires `lock`."}
                }
            }},
            "transitions": {"type": "array", "maxItems": 10000, "uniqueItems": true,
                "description": "The allowed changes. Omit to allow any change; an empty list allows none. Keeping the same value is always allowed.",
                "items": {
                "type": "object", "additionalProperties": false, "required": ["from", "to"],
                "properties": {
                    "from": {"type": ["string", "null"], "description": "Option code before the change, or `null` when the value is first set."},
                    "to": {"type": ["string", "null"], "description": "Option code after the change, or `null` when the value is cleared."},
                    "code": described(&code, "Names the transition, for `separate_from` and the audit trail."),
                    "permission": {"type": "string", "maxLength": 128, "pattern": "^[a-z_]+\\.[a-z_]+$",
                        "description": "Permission (`area.action`) the user needs to make this change."},
                    "roles": {"type": "array", "minItems": 1, "maxItems": 20, "uniqueItems": true, "items": {
                        "type": "string", "minLength": 1, "maxLength": 64, "pattern": "^[a-z][a-z0-9_-]*$"
                    }, "description": "Roles, held through a workspace, blueprint-family or record grant, that may make this change."},
                    "separate_from": {"type": "array", "minItems": 1, "maxItems": 20, "uniqueItems": true, "items": code,
                        "description": "Transition codes whose most recent actor on this record and context may not make this change."},
                    "conditions": conditions
                }
            }}
        }
    })
}

/// The parts of a status configuration that need checks beyond its JSON
/// Schema. Deserialized only after the configuration matched that schema.
#[derive(Deserialize)]
struct StatusConfig {
    options: Vec<StatusOptionConfig>,
    transitions: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct StatusOptionConfig {
    code: String,
    label: String,
    lock: Option<Value>,
    approval: Option<ApprovalConfig>,
    retention_days: Option<i64>,
}

#[derive(Deserialize)]
struct ApprovalConfig {
    void_to: String,
}

pub(crate) fn validate_status_definition(schema: &Value) -> Result<(), String> {
    let Some(config) = schema.get(STATUS_KEY) else {
        return Ok(());
    };
    if !super::validate_json_schema(&status_configuration_schema(), config)?.is_empty() {
        return Err("invalid x-attricat-status configuration".into());
    }
    if schema.get("type").and_then(Value::as_str) != Some("string") {
        return Err("status requires a string schema".into());
    }
    let config = StatusConfig::deserialize(config)
        .map_err(|_| "invalid x-attricat-status configuration".to_owned())?;
    let options = &config.options;
    let codes: HashSet<_> = options.iter().map(|option| option.code.as_str()).collect();
    let enumeration = schema
        .get("enum")
        .and_then(Value::as_array)
        .ok_or("status requires an enum matching its options")?;
    if codes.len() != options.len()
        || enumeration.len() != codes.len()
        || enumeration
            .iter()
            .any(|value| value.as_str().is_none_or(|code| !codes.contains(code)))
    {
        return Err("status enum and unique option codes must match".into());
    }
    for option in options {
        if option.label.trim().is_empty()
            || !super::validate_json_schema(schema, &Value::from(option.code.as_str()))?.is_empty()
        {
            return Err(
                "status labels must not be blank and all options must satisfy the schema".into(),
            );
        }
    }
    if let Some(edges) = &config.transitions {
        validate_edges(edges, &codes)?;
    }
    for option in options {
        let code = option.code.as_str();
        // Leaving a locked status must always be an explicit, governable edge.
        if option.lock.is_some() && config.transitions.is_none() {
            return Err(format!(
                "status option '{code}' declares a lock, so transitions must be declared"
            ));
        }
        if option.retention_days.is_some() && option.lock.is_none() {
            return Err(format!(
                "status option '{code}' declares retention_days without a lock"
            ));
        }
        if let Some(approval) = &option.approval
            && (approval.void_to == code || !codes.contains(approval.void_to.as_str()))
        {
            return Err(format!(
                "approval void_to of status option '{code}' must name another option"
            ));
        }
    }
    Ok(())
}

fn validate_edges(edges: &[Value], codes: &HashSet<&str>) -> Result<(), String> {
    let mut pairs = HashSet::new();
    for edge in edges {
        for endpoint in [&edge["from"], &edge["to"]] {
            if !endpoint.is_null() && endpoint.as_str().is_none_or(|code| !codes.contains(code)) {
                return Err("status transition references an unknown option".into());
            }
        }
        if !pairs.insert((edge["from"].to_string(), edge["to"].to_string())) {
            return Err("status transitions must declare each from/to pair once".into());
        }
        edge_conditions(edge)?;
    }
    let edge_codes: HashSet<_> = edges
        .iter()
        .filter_map(|edge| edge.get("code").and_then(Value::as_str))
        .collect();
    if edges
        .iter()
        .filter_map(|edge| edge.get("separate_from").and_then(Value::as_array))
        .flatten()
        .any(|code| code.as_str().is_none_or(|code| !edge_codes.contains(code)))
    {
        return Err("separate_from must name the code of a declared transition".into());
    }
    Ok(())
}

/// One declared transition edge.
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionEdge {
    pub from: Option<String>,
    pub to: Option<String>,
    pub code: Option<String>,
    pub permission: Option<String>,
    pub roles: Vec<String>,
    pub separate_from: Vec<String>,
    /// The edge's conditions, or why they are malformed. Callers that enforce
    /// conditions must fail closed on `Err`.
    pub conditions: Result<Vec<Check>, String>,
}

impl TransitionEdge {
    fn parse(edge: &Value) -> Self {
        let strings = |key: &str| {
            edge.get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let string = |key: &str| edge.get(key).and_then(Value::as_str).map(str::to_owned);
        Self {
            from: string("from"),
            to: string("to"),
            code: string("code"),
            permission: string("permission"),
            roles: strings("roles"),
            separate_from: strings("separate_from"),
            conditions: edge_conditions(edge),
        }
    }

    pub fn requirements(&self) -> TransitionRequirements {
        TransitionRequirements {
            code: self.code.clone(),
            permission: self.permission.clone(),
            roles: self.roles.clone(),
            separate_from: self.separate_from.clone(),
        }
    }

    fn connects(&self, before: &Value, after: &Value) -> bool {
        self.from.as_deref() == before.as_str()
            && self.to.as_deref() == after.as_str()
            && (before.is_null() || before.is_string())
            && (after.is_null() || after.is_string())
    }
}

fn edge_conditions(edge: &Value) -> Result<Vec<Check>, String> {
    let Some(conditions) = edge.get("conditions") else {
        return Ok(Vec::new());
    };
    let conditions: Vec<Check> = serde::Deserialize::deserialize(conditions)
        .map_err(|error| format!("invalid status transition conditions: {error}"))?;
    validate_checks(
        &conditions,
        None,
        Usage::Enforced,
        MAX_TRANSITION_CONDITIONS,
    )
    .map_err(|message| format!("invalid status transition conditions: {message}"))?;
    Ok(conditions)
}

/// Declared transition edges, or `None` when transitions are unrestricted.
pub fn transition_edges(schema: &Value) -> Option<Vec<TransitionEdge>> {
    let edges = declared_transitions(schema)?;
    Some(edges.iter().map(TransitionEdge::parse).collect())
}

/// The declared edge from `before` to `after`. Unchanged values, undeclared
/// edges and unrestricted graphs have none.
pub(crate) fn find_edge(schema: &Value, before: &Value, after: &Value) -> Option<TransitionEdge> {
    if before == after {
        return None;
    }
    declared_transitions(schema)?
        .iter()
        .find(|edge| &edge["from"] == before && &edge["to"] == after)
        .map(TransitionEdge::parse)
        .filter(|edge| edge.connects(before, after))
}

/// Conditions of the edge taken from `before` to `after`; none for unchanged
/// values, undeclared edges and unrestricted graphs. Malformed conditions are
/// an error, so enforcement fails closed.
pub fn transition_conditions(
    schema: &Value,
    before: &Value,
    after: &Value,
) -> Result<Vec<Check>, String> {
    find_edge(schema, before, after).map_or(Ok(Vec::new()), |edge| edge.conditions)
}

/// The `(code, label)` pairs of a status annotation, in option order. Labels
/// may reference the workspace lexicon (`{{key}}`), like other catalog labels.
/// Malformed configurations, which definition validation rejects, yield none.
pub fn status_option_labels(schema: &Value) -> Vec<(&str, &str)> {
    status_options(schema)
        .into_iter()
        .flatten()
        .filter_map(|option| {
            Some((
                option.get("code")?.as_str()?,
                option.get("label")?.as_str()?,
            ))
        })
        .collect()
}

/// Missing values are represented by null; clearing requires an explicit edge.
/// Compare the transaction's original and final effective values, never its
/// intermediate writes, so a batch cannot traverse several edges in one save.
pub fn validate_status_transition(
    schema: &Value,
    before: &Value,
    after: &Value,
) -> Result<(), String> {
    validate_status_definition(schema)?;
    if schema.get(STATUS_KEY).is_none() {
        return Ok(());
    }
    if !after.is_null()
        && !schema["enum"]
            .as_array()
            .is_some_and(|options| options.contains(after))
    {
        return Err("unknown status option".into());
    }
    if before == after {
        return Ok(());
    }
    if declared_transitions(schema).is_some() {
        if find_edge(schema, before, after).is_some() {
            return Ok(());
        }
        return Err("status transition is not allowed".into());
    }
    if after.is_null() {
        return Err("clearing status requires an explicit transition".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn status_contract_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contracts/status-control-v1.schema.json");
        let generated = format!(
            "{}\n",
            serde_json::to_string_pretty(&status_configuration_schema()).unwrap()
        );
        if std::env::var_os("UPDATE_CONTRACTS").is_some() {
            std::fs::write(&path, &generated).unwrap();
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), generated);
    }
    fn schema() -> Value {
        json!({"type":"string", "enum":["draft","live","done"], STATUS_KEY: {
            "version":1, "options":[{"code":"draft","label":"Draft"},{"code":"live","label":"Live"},{"code":"done","label":"Done"}],
            "transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"live"},{"from":"live","to":"done"}]
        }})
    }
    #[test]
    fn color_accepts_presets_and_legacy_tones_but_not_both_keys() {
        let mut s = schema();
        for color in ["purple", "success"] {
            s[STATUS_KEY]["options"][0][COLOR_KEY] = json!(color);
            validate_status_definition(&s).unwrap();
        }
        s[STATUS_KEY]["options"][0][LEGACY_TONE_KEY] = json!("success");
        assert!(validate_status_definition(&s).is_err());
        s[STATUS_KEY]["options"][0]
            .as_object_mut()
            .unwrap()
            .remove(COLOR_KEY);
        validate_status_definition(&s).unwrap();
    }
    #[test]
    fn validates_edges_initial_terminal_and_unchanged_states() {
        let s = schema();
        assert!(validate_status_transition(&s, &Value::Null, &json!("draft")).is_ok());
        assert!(validate_status_transition(&s, &json!("draft"), &json!("live")).is_ok());
        assert!(validate_status_transition(&s, &json!("draft"), &json!("done")).is_err());
        assert!(validate_status_transition(&s, &json!("done"), &json!("done")).is_ok());
        assert!(validate_status_transition(&s, &json!("done"), &json!("draft")).is_err());
        assert!(validate_status_transition(&s, &json!("live"), &Value::Null).is_err());
        assert!(validate_status_transition(&s, &json!("live"), &json!("unknown")).is_err());
    }
    #[test]
    fn unrestricted_does_not_allow_implicit_clearing() {
        let mut s = schema();
        s[STATUS_KEY].as_object_mut().unwrap().remove("transitions");
        assert!(validate_status_transition(&s, &Value::Null, &json!("done")).is_ok());
        assert!(validate_status_transition(&s, &json!("done"), &json!("draft")).is_ok());
        assert!(validate_status_transition(&s, &json!("done"), &Value::Null).is_err());
    }
    fn controlled() -> Value {
        let mut s = schema();
        s[STATUS_KEY]["options"][1]["approval"] = json!({"covers":"all","void_to":"draft"});
        s[STATUS_KEY]["options"][2]["lock"] = json!(["title", "acme:weight"]);
        s[STATUS_KEY]["options"][2]["retention_days"] = json!(3650);
        s[STATUS_KEY]["transitions"] = json!([
            {"from":null,"to":"draft"},
            {"from":"draft","to":"live","code":"submit"},
            {"from":"live","to":"done","code":"release","permission":"records.publish","roles":["reviewer"],"separate_from":["submit"]},
            {"from":"done","to":"draft","code":"correct","roles":["owner"]}
        ]);
        s
    }

    #[test]
    fn reads_record_controls_and_edge_requirements() {
        let s = controlled();
        assert!(validate_status_definition(&s).is_ok());
        assert!(has_record_controls(&s));
        assert!(!has_record_controls(&schema()));
        assert_eq!(
            status_lock(&s, &json!("done")),
            Some(StatusCoverage::Attributes(vec![
                "title".into(),
                "acme:weight".into()
            ]))
        );
        assert_eq!(status_lock(&s, &json!("draft")), None);
        assert_eq!(status_lock(&s, &Value::Null), None);
        assert_eq!(status_retention_days(&s, &json!("done")), Some(3650));
        let approval = status_approval(&s, &json!("live")).unwrap();
        assert_eq!(approval.void_to, "draft");
        assert!(approval.covers.covers("title", "status"));
        assert!(!approval.covers.covers("status", "status"));
        let release = transition_requirements(&s, &json!("live"), &json!("done"));
        assert_eq!(release.code.as_deref(), Some("release"));
        assert_eq!(release.permission.as_deref(), Some("records.publish"));
        assert_eq!(release.roles, ["reviewer"]);
        assert_eq!(release.separate_from, ["submit"]);
        assert!(release.is_restricted());
        assert!(!transition_requirements(&s, &json!("draft"), &json!("live")).is_restricted());
        assert_eq!(
            transition_requirements(&s, &json!("done"), &json!("done")),
            TransitionRequirements::default()
        );
    }

    #[test]
    fn rejects_inconsistent_record_controls() {
        let mut unrestricted = controlled();
        unrestricted[STATUS_KEY]
            .as_object_mut()
            .unwrap()
            .remove("transitions");
        let mut retention = controlled();
        retention[STATUS_KEY]["options"][1]["retention_days"] = json!(1);
        let mut void_self = controlled();
        void_self[STATUS_KEY]["options"][1]["approval"]["void_to"] = json!("live");
        let mut void_unknown = controlled();
        void_unknown[STATUS_KEY]["options"][1]["approval"]["void_to"] = json!("gone");
        let mut separation = controlled();
        separation[STATUS_KEY]["transitions"][2]["separate_from"] = json!(["review"]);
        let mut duplicate = controlled();
        duplicate[STATUS_KEY]["transitions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from":"draft","to":"live","code":"other"}));
        let mut permission = controlled();
        permission[STATUS_KEY]["transitions"][2]["permission"] = json!("Records publish");
        let mut lock = controlled();
        lock[STATUS_KEY]["options"][2]["lock"] = json!("everything");
        for (name, s) in [
            ("unrestricted", unrestricted),
            ("retention", retention),
            ("void_self", void_self),
            ("void_unknown", void_unknown),
            ("separation", separation),
            ("duplicate", duplicate),
            ("permission", permission),
            ("lock", lock),
        ] {
            assert!(validate_status_definition(&s).is_err(), "{name}");
        }
    }

    #[test]
    fn edges_carry_strict_conditions() {
        let mut s = schema();
        s[STATUS_KEY]["transitions"][2]["conditions"] = json!([
            {"code": "has-owner", "message": "Assign an owner", "predicate": {"type": "required", "attribute_code": "owner"}}
        ]);
        assert!(validate_status_definition(&s).is_ok());
        assert_eq!(
            transition_conditions(&s, &json!("live"), &json!("done")).unwrap()[0].code,
            "has-owner"
        );
        assert!(
            transition_conditions(&s, &json!("draft"), &json!("live"))
                .unwrap()
                .is_empty()
        );
        assert!(
            transition_conditions(&s, &json!("done"), &json!("done"))
                .unwrap()
                .is_empty()
        );
        for invalid in [
            json!([{"code": "x", "predicate": {"type": "unique", "attribute_codes": ["a"]}}]),
            json!([{"code": "x", "predicate": {"type": "required"}}]),
            json!([{"code": "x", "when": 1, "predicate": {"type": "required", "attribute_code": "a"}}]),
        ] {
            s[STATUS_KEY]["transitions"][2]["conditions"] = invalid.clone();
            assert!(validate_status_definition(&s).is_err(), "{invalid}");
            // A stored definition that slipped past validation fails closed.
            assert!(
                transition_conditions(&s, &json!("live"), &json!("done")).is_err(),
                "{invalid}"
            );
            let edge = find_edge(&s, &json!("live"), &json!("done")).unwrap();
            assert!(edge.conditions.is_err());
        }
        let mut duplicate = schema();
        duplicate[STATUS_KEY]["transitions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from": "live", "to": "done", "conditions": []}));
        assert!(validate_status_definition(&duplicate).is_err());
    }

    #[test]
    fn lists_option_labels() {
        assert_eq!(
            status_option_labels(&schema()),
            [("draft", "Draft"), ("live", "Live"), ("done", "Done")]
        );
        assert!(status_option_labels(&json!({"type":"string"})).is_empty());
    }
    #[test]
    fn rejects_invalid_configuration() {
        for (pointer, value) in [
            ("/type", json!("number")),
            ("/enum", json!(["draft"])),
            ("/x-attricat-status/version", json!(2)),
            ("/x-attricat-status/options/0/tone", json!("#ffffff")),
            ("/x-attricat-status/options/0/code", json!("live")),
            ("/x-attricat-status/options/0/label", json!(" ")),
            ("/x-attricat-status/transitions/0/to", json!("missing")),
        ] {
            let mut s = schema();
            if pointer.ends_with("/tone") {
                s[STATUS_KEY]["options"][0]["tone"] = value;
            } else {
                *s.pointer_mut(pointer).unwrap() = value;
            }
            assert!(validate_status_definition(&s).is_err(), "{pointer}");
        }
    }
}

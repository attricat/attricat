//! The one declarative predicate engine shared by rules, record-schema checks,
//! status transition conditions and publication gates.
//!
//! Predicates are inert data. Validation is strict and type-aware when the
//! attribute types are known. Evaluation is pure: the host loads a bounded
//! [`Related`] snapshot described by [`Requirements`], then [`evaluate`] decides.
use attricat_domain::value_type::ValueType;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};

mod evaluation;
mod validation;

pub use evaluation::{
    CycleState, Evaluation, Failure, RecordSet, Related, Requirements, ResolvedRecord,
    describe_predicate, evaluate,
};
use evaluation::{parse_date, parse_datetime};
pub use validation::{validate_checks, validate_predicate};

/// Record-schema keyword holding the blueprint's declarative checks.
pub const CHECKS_KEY: &str = "x-attricat-checks";
pub const MAX_RECORD_CHECKS: usize = 32;
pub const MAX_TRANSITION_CONDITIONS: usize = 16;
pub(crate) const MAX_DEPTH: usize = 4;
pub(crate) const MAX_NODES: usize = 32;
pub(crate) const MAX_BRANCHES: usize = 16;
/// Linked records loaded per relationship for one subject and context.
pub const MAX_LINKED_RECORDS: usize = 200;
/// Referencing records loaded per `referenced_by` predicate.
pub const MAX_REFERENCING_RECORDS: usize = 1_000;
/// Records visited while following a relationship for `acyclic`.
pub const MAX_CYCLE_VISITS: usize = 1_000;
pub(crate) const MAX_ONE_OF_VALUES: usize = 100;
pub(crate) const MAX_UNIQUE_ATTRIBUTES: usize = 4;
pub(crate) const MAX_OFFSET_DAYS: i64 = 36_500;
pub(crate) const MAX_MESSAGE_LENGTH: usize = 500;
/// Longest system tag, in bytes.
pub const MAX_TAG_LENGTH: usize = 128;
/// System tags one record may carry.
pub const MAX_SYSTEM_TAGS: usize = 100;
/// Longest check code, in bytes.
pub(crate) const MAX_CHECK_CODE_LENGTH: usize = 128;
/// Longest `stale` age: one year.
pub(crate) const MAX_STALE_AGE_SECONDS: u64 = 31_536_000;

/// Comparison operator. `lt`–`gte` order numbers, dates and datetimes;
/// `eq`/`ne` compare any scalar or relationship target set; `disjoint`
/// requires two relationship target sets without a common target.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    Disjoint,
}

impl CompareOp {
    /// The serialized operator name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Lte => "lte",
            Self::Gt => "gt",
            Self::Gte => "gte",
            Self::Disjoint => "disjoint",
        }
    }

    fn is_ordering(self) -> bool {
        matches!(self, Self::Lt | Self::Lte | Self::Gt | Self::Gte)
    }

    fn phrase(self) -> &'static str {
        match self {
            Self::Eq => "equal to",
            Self::Ne => "different from",
            Self::Lt => "less than",
            Self::Lte => "at most",
            Self::Gt => "greater than",
            Self::Gte => "at least",
            Self::Disjoint => "without common targets with",
        }
    }
}

/// How many linked records must satisfy a `linked` predicate.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quantifier {
    /// Every linked record satisfies the predicate. Holds with no links.
    #[default]
    All,
    /// At least one linked record satisfies the predicate.
    Any,
    /// No linked record satisfies the predicate.
    None,
}

/// A requirement on one record. A predicate *holds* when the data is
/// acceptable; a rule reports a finding, a check rejects a save and a
/// transition condition blocks a transition when it does not hold.
///
/// Comparisons with a missing operand hold: combine them with `required`
/// when a value must exist.
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Predicate {
    /// The attribute has a value. Relationships need at least one target.
    Required {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        attribute_code: String,
    },
    /// The attribute's current value changed within the age limit. Rules only.
    Stale {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        attribute_code: String,
        /// Maximum value age in seconds, from 1 to 31536000 (one year).
        #[schemars(range(min = 1, max = MAX_STALE_AGE_SECONDS))]
        max_age_seconds: u64,
    },
    /// The record has the system tag.
    HasTag {
        /// System tag. The parser limits it to `maxLength` UTF-8 bytes, which
        /// JSON Schema can only bound in characters.
        #[schemars(length(min = 1, max = MAX_TAG_LENGTH))]
        tag: String,
    },
    /// The record does not have the system tag.
    MissingTag {
        /// System tag. The parser limits it to `maxLength` UTF-8 bytes, which
        /// JSON Schema can only bound in characters.
        #[schemars(length(min = 1, max = MAX_TAG_LENGTH))]
        tag: String,
    },
    /// Compares an attribute with another attribute or a literal value. Set
    /// exactly one of `other_attribute_code`, `subject_attribute_code`
    /// (inside `linked` or `referenced_by` only) and `value`.
    Compare {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        attribute_code: String,
        op: CompareOp,
        /// Another attribute of the same record.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex(pattern = crate::CODE_PATTERN))]
        other_attribute_code: Option<String>,
        /// An attribute of the record being checked, when comparing from a linked record.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex(pattern = crate::CODE_PATTERN))]
        subject_attribute_code: Option<String>,
        /// A literal string, number or boolean. Write dates as `"2026-01-31"` strings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<Value>,
    },
    /// The attribute's value is one of the listed values, such as status codes.
    OneOf {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        attribute_code: String,
        #[schemars(length(min = 1, max = MAX_ONE_OF_VALUES))]
        values: Vec<Value>,
    },
    /// Compares a date or datetime attribute with now plus `offset_days`.
    RelativeDate {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        attribute_code: String,
        /// One of `lt`, `lte`, `gt`, `gte`.
        op: CompareOp,
        /// Days added to the current time; negative values look back.
        #[serde(default)]
        #[schemars(range(min = -MAX_OFFSET_DAYS, max = MAX_OFFSET_DAYS))]
        offset_days: i64,
    },
    /// No other live record of the blueprint revision has the same values. Rules only.
    Unique {
        #[schemars(length(min = 1, max = MAX_UNIQUE_ATTRIBUTES))]
        attribute_codes: Vec<String>,
    },
    /// Checks the records linked through a relationship attribute (one hop).
    Linked {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        relationship_code: String,
        #[serde(default)]
        quantifier: Quantifier,
        /// Evaluated on each linked record. Cannot follow further links.
        predicate: Box<Predicate>,
    },
    /// Counts records of another blueprint whose relationship targets this
    /// record and that match the optional predicate. Set `min`, `max` or both.
    ReferencedBy {
        #[schemars(regex(pattern = crate::CODE_PATTERN))]
        blueprint_code: String,
        #[schemars(regex(pattern = crate::CODE_PATTERN))]
        relationship_code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        predicate: Option<Box<Predicate>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(max = MAX_REFERENCING_RECORDS))]
        min: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(range(max = MAX_REFERENCING_RECORDS))]
        max: Option<u32>,
    },
    /// Following the relationship from this record never returns to it. Rules only.
    Acyclic {
        #[schemars(regex(pattern = crate::CODE_PATTERN), extend("x-attricat-reference" = "attribute"))]
        relationship_code: String,
    },
    /// Every nested predicate holds.
    AllOf {
        #[schemars(length(min = 1, max = MAX_BRANCHES))]
        predicates: Vec<Predicate>,
    },
    /// At least one nested predicate holds.
    AnyOf {
        #[schemars(length(min = 1, max = MAX_BRANCHES))]
        predicates: Vec<Predicate>,
    },
}

/// Why a predicate is not valid for its usage and attribute types.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PredicateError {
    /// The predicate names an attribute the record does not declare.
    #[error("unknown attribute '{0}'")]
    UnknownAttribute(String),
    #[error("{0}")]
    Invalid(String),
}

impl From<String> for PredicateError {
    fn from(message: String) -> Self {
        Self::Invalid(message)
    }
}

impl From<&str> for PredicateError {
    fn from(message: &str) -> Self {
        Self::Invalid(message.to_owned())
    }
}

/// A named predicate in a record schema (`x-attricat-checks`) or on a status
/// transition edge (`conditions`).
#[derive(Clone, Debug, Deserialize, JsonSchema, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Stable identifier reported in errors.
    #[schemars(regex(pattern = crate::CODE_PATTERN))]
    pub code: String,
    /// Message shown when the check fails. Defaults to a generated message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = MAX_MESSAGE_LENGTH))]
    pub message: Option<String>,
    pub predicate: Predicate,
}

/// Where a predicate is used. Enforced predicates run synchronously inside a
/// write transaction, so they must be bounded to the record and one hop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usage {
    Finding,
    Enforced,
}

/// Attribute type lookup for static validation.
pub trait AttributeTypes {
    /// `None` when the attribute is not declared; `Some(None)` when it is
    /// declared but its value type is not known yet.
    fn attribute_type(&self, code: &str) -> Option<Option<ValueType>>;
}

impl AttributeTypes for HashMap<String, Option<ValueType>> {
    fn attribute_type(&self, code: &str) -> Option<Option<ValueType>> {
        self.get(code).copied()
    }
}

impl AttributeTypes for HashMap<String, ValueType> {
    fn attribute_type(&self, code: &str) -> Option<Option<ValueType>> {
        self.get(code).copied().map(Some)
    }
}

/// Reads and syntactically validates a record schema's `x-attricat-checks`.
pub fn record_checks(schema: &Value) -> Result<Vec<Check>, String> {
    let Some(value) = schema.get(CHECKS_KEY) else {
        return Ok(Vec::new());
    };
    let checks: Vec<Check> = serde::Deserialize::deserialize(value)
        .map_err(|error| format!("invalid {CHECKS_KEY}: {error}"))?;
    validate_checks(&checks, None, Usage::Enforced, MAX_RECORD_CHECKS)
        .map_err(|message| format!("invalid {CHECKS_KEY}: {message}"))?;
    Ok(checks)
}

impl Predicate {
    /// Whether the predicate is bounded to the record and one relationship hop
    /// and so can run inside a write transaction.
    pub fn is_sync_safe(&self) -> bool {
        match self {
            Self::Stale { .. } | Self::Unique { .. } | Self::Acyclic { .. } => false,
            Self::Linked { predicate, .. } => predicate.is_sync_safe(),
            Self::ReferencedBy { predicate, .. } => predicate
                .as_ref()
                .is_none_or(|predicate| predicate.is_sync_safe()),
            Self::AllOf { predicates } | Self::AnyOf { predicates } => {
                predicates.iter().all(Self::is_sync_safe)
            }
            _ => true,
        }
    }

    /// Whether the predicate reads the checked record's own system tags. Tags
    /// read inside `linked` or `referenced_by` belong to other records.
    pub fn reads_subject_tags(&self) -> bool {
        match self {
            Self::HasTag { .. } | Self::MissingTag { .. } => true,
            Self::AllOf { predicates } | Self::AnyOf { predicates } => {
                predicates.iter().any(Self::reads_subject_tags)
            }
            _ => false,
        }
    }

    /// Records the related data the host must load before evaluation.
    pub fn collect_requirements(&self, requirements: &mut Requirements) {
        match self {
            Self::Stale { attribute_code, .. } => {
                requirements.change_times.insert(attribute_code.clone());
            }
            Self::Unique { attribute_codes } => {
                requirements.unique.insert(attribute_codes.clone());
            }
            Self::Acyclic { relationship_code } => {
                requirements.acyclic.insert(relationship_code.clone());
            }
            Self::Linked {
                relationship_code, ..
            } => {
                requirements.linked.insert(relationship_code.clone());
            }
            Self::ReferencedBy {
                blueprint_code,
                relationship_code,
                ..
            } => {
                requirements
                    .referenced_by
                    .insert((blueprint_code.clone(), relationship_code.clone()));
            }
            Self::AllOf { predicates } | Self::AnyOf { predicates } => {
                for predicate in predicates {
                    predicate.collect_requirements(requirements);
                }
            }
            _ => {}
        }
    }

    /// Attributes of the checked record that the predicate reads, in
    /// declaration order. Forms highlight these fields on a violation.
    pub fn subject_attributes(&self) -> Vec<String> {
        let mut attributes = Vec::new();
        self.collect_subject_attributes(false, &mut attributes);
        attributes
    }

    fn collect_subject_attributes(&self, nested: bool, attributes: &mut Vec<String>) {
        let mut push = |code: &String| {
            if !attributes.contains(code) {
                attributes.push(code.clone());
            }
        };
        match self {
            Self::Required { attribute_code }
            | Self::Stale { attribute_code, .. }
            | Self::OneOf { attribute_code, .. }
            | Self::RelativeDate { attribute_code, .. }
                if !nested =>
            {
                push(attribute_code)
            }
            Self::Compare {
                attribute_code,
                other_attribute_code,
                subject_attribute_code,
                ..
            } => {
                if !nested {
                    push(attribute_code);
                    if let Some(code) = other_attribute_code {
                        push(code);
                    }
                } else if let Some(code) = subject_attribute_code {
                    push(code);
                }
            }
            Self::Unique { attribute_codes } => attribute_codes.iter().for_each(push),
            Self::Acyclic { relationship_code } => push(relationship_code),
            Self::Linked {
                relationship_code,
                predicate,
                ..
            } => {
                push(relationship_code);
                predicate.collect_subject_attributes(true, attributes);
            }
            Self::ReferencedBy {
                predicate: Some(predicate),
                ..
            } => predicate.collect_subject_attributes(true, attributes),
            Self::AllOf { predicates } | Self::AnyOf { predicates } => {
                for predicate in predicates {
                    predicate.collect_subject_attributes(nested, attributes);
                }
            }
            _ => {}
        }
    }

    /// Blueprint codes the predicate names, such as the source blueprint of
    /// `referenced_by`. Installers use this to resolve and rewrite them.
    pub fn blueprint_codes_mut(&mut self) -> Vec<&mut String> {
        let mut codes = Vec::new();
        self.collect_blueprint_codes(&mut codes);
        codes
    }

    fn collect_blueprint_codes<'a>(&'a mut self, codes: &mut Vec<&'a mut String>) {
        match self {
            Self::ReferencedBy {
                blueprint_code,
                predicate,
                ..
            } => {
                codes.push(blueprint_code);
                if let Some(predicate) = predicate {
                    predicate.collect_blueprint_codes(codes);
                }
            }
            Self::Linked { predicate, .. } => predicate.collect_blueprint_codes(codes),
            Self::AllOf { predicates } | Self::AnyOf { predicates } => {
                for predicate in predicates {
                    predicate.collect_blueprint_codes(codes);
                }
            }
            _ => {}
        }
    }
}

/// Visits every blueprint code named by a serialized predicate, in the same
/// places as [`Predicate::blueprint_codes_mut`]. Use it to rewrite stored or
/// authored definitions without re-serializing them.
pub fn visit_predicate_blueprint_codes<E>(
    predicate: &mut Value,
    visit: &mut dyn FnMut(&mut String) -> Result<(), E>,
) -> Result<(), E> {
    let Some(object) = predicate.as_object_mut() else {
        return Ok(());
    };
    if object.get("type").and_then(Value::as_str) == Some("referenced_by")
        && let Some(Value::String(code)) = object.get_mut("blueprint_code")
    {
        visit(code)?;
    }
    if let Some(nested) = object.get_mut("predicate") {
        visit_predicate_blueprint_codes(nested, visit)?;
    }
    if let Some(Value::Array(nested)) = object.get_mut("predicates") {
        for predicate in nested {
            visit_predicate_blueprint_codes(predicate, visit)?;
        }
    }
    Ok(())
}

/// Visits every blueprint code named by the predicates of a JSON schema: its
/// record checks (`x-attricat-checks`) and status transition conditions.
pub fn visit_schema_blueprint_codes<E>(
    schema: &mut Value,
    visit: &mut dyn FnMut(&mut String) -> Result<(), E>,
) -> Result<(), E> {
    let Some(schema) = schema.as_object_mut() else {
        return Ok(());
    };
    if let Some(Value::Array(checks)) = schema.get_mut(CHECKS_KEY) {
        for check in checks {
            if let Some(predicate) = check.get_mut("predicate") {
                visit_predicate_blueprint_codes(predicate, visit)?;
            }
        }
    }
    if let Some(Value::Array(edges)) = schema
        .get_mut(crate::status::STATUS_KEY)
        .and_then(|status| status.get_mut("transitions"))
    {
        for edge in edges {
            if let Some(Value::Array(conditions)) = edge.get_mut("conditions") {
                for condition in conditions {
                    if let Some(predicate) = condition.get_mut("predicate") {
                        visit_predicate_blueprint_codes(predicate, visit)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::evaluation::same_value;
    use super::*;

    fn types() -> HashMap<String, ValueType> {
        [
            ("valid_from", ValueType::Date),
            ("valid_until", ValueType::Date),
            ("lower", ValueType::Number),
            ("upper", ValueType::Integer),
            ("title", ValueType::String),
            ("source", ValueType::Relationship),
            ("target", ValueType::Relationship),
            ("facility", ValueType::Relationship),
            ("supplier", ValueType::Relationship),
            ("status", ValueType::String),
            ("expires_at", ValueType::Datetime),
            ("photo", ValueType::File),
        ]
        .into_iter()
        .map(|(code, kind)| (code.to_owned(), kind))
        .collect()
    }

    fn predicate(source: Value) -> Predicate {
        serde_json::from_value(source).unwrap()
    }

    #[test]
    fn only_own_tag_predicates_read_subject_tags() {
        let reads = |source: Value| predicate(source).reads_subject_tags();
        assert!(reads(json!({"type": "has_tag", "tag": "x"})));
        assert!(reads(json!({"type": "any_of", "predicates": [
            {"type": "required", "attribute_code": "title"},
            {"type": "missing_tag", "tag": "x"}
        ]})));
        assert!(!reads(
            json!({"type": "required", "attribute_code": "title"})
        ));
        assert!(!reads(
            json!({"type": "linked", "relationship_code": "supplier",
            "predicate": {"type": "has_tag", "tag": "x"}})
        ));
    }

    #[test]
    fn the_most_negative_offset_is_out_of_range() {
        let source = json!({
            "type": "relative_date",
            "attribute_code": "expires_at",
            "op": "lt",
            "offset_days": i64::MIN,
        });
        assert!(validate(source, Usage::Enforced).is_err());
    }

    #[test]
    fn numbers_are_the_same_value_however_they_are_written() {
        assert!(same_value(&json!(1), &json!(1.0)));
        assert!(!same_value(&json!(1), &json!(1.5)));
        // Integers beyond what a float can hold stay distinct.
        assert!(!same_value(
            &json!(9_007_199_254_740_993_i64),
            &json!(9_007_199_254_740_992_i64)
        ));
        assert!(same_value(&json!("a"), &json!("a")));
        assert!(!same_value(&json!("1"), &json!(1)));
    }

    fn validate(source: Value, usage: Usage) -> Result<(), PredicateError> {
        let types = types();
        validate_predicate(&predicate(source), Some(&types), usage)
    }

    fn record(values: Value) -> ResolvedRecord {
        ResolvedRecord {
            id: "subject".into(),
            values: values.as_object().unwrap().clone(),
            ..ResolvedRecord::default()
        }
    }

    fn now() -> DateTime<Utc> {
        "2026-10-03T12:00:00Z".parse().unwrap()
    }

    fn holds(source: Value, subject: &ResolvedRecord, related: &Related) -> Result<(), Failure> {
        evaluate(
            &predicate(source),
            &Evaluation {
                subject,
                related,
                now: now(),
            },
        )
    }

    #[test]
    fn existing_rule_predicates_keep_their_serialized_form() {
        let stored = json!({"type": "required", "attribute_code": "title"});
        let parsed = predicate(stored.clone());
        assert_eq!(serde_json::to_value(&parsed).unwrap(), stored);
        let yaml: Predicate =
            attricat_yaml::from_str("type: stale\nattribute_code: title\nmax_age_seconds: 60")
                .unwrap();
        assert!(matches!(yaml, Predicate::Stale { .. }));
    }

    #[test]
    fn rejects_unknown_fields_and_types() {
        assert!(
            serde_json::from_value::<Predicate>(
                json!({"type":"required","attribute_code":"a","x":1})
            )
            .is_err()
        );
        assert!(serde_json::from_value::<Predicate>(json!({"type":"sql","query":"x"})).is_err());
    }

    #[test]
    fn validates_comparisons_against_attribute_types() {
        let enforced = Usage::Enforced;
        assert!(validate(json!({"type":"compare","attribute_code":"valid_from","op":"lte","other_attribute_code":"valid_until"}), enforced).is_ok());
        assert!(validate(json!({"type":"compare","attribute_code":"lower","op":"lte","other_attribute_code":"upper"}), enforced).is_ok());
        assert!(validate(json!({"type":"compare","attribute_code":"source","op":"disjoint","other_attribute_code":"target"}), enforced).is_ok());
        assert!(
            validate(
                json!({"type":"compare","attribute_code":"title","op":"eq","value":"x"}),
                enforced
            )
            .is_ok()
        );
        for invalid in [
            json!({"type":"compare","attribute_code":"title","op":"lt","value":"x"}),
            json!({"type":"compare","attribute_code":"valid_from","op":"lt","other_attribute_code":"lower"}),
            json!({"type":"compare","attribute_code":"valid_from","op":"lt","other_attribute_code":"missing"}),
            json!({"type":"compare","attribute_code":"valid_from","op":"lt","value":"tomorrow"}),
            json!({"type":"compare","attribute_code":"valid_from","op":"lt"}),
            json!({"type":"compare","attribute_code":"valid_from","op":"lt","value":"2026-01-01","other_attribute_code":"valid_until"}),
            json!({"type":"compare","attribute_code":"title","op":"disjoint","other_attribute_code":"status"}),
            json!({"type":"compare","attribute_code":"title","op":"eq","subject_attribute_code":"status"}),
            json!({"type":"compare","attribute_code":"photo","op":"eq","value":"x"}),
            json!({"type":"compare","attribute_code":"source","op":"eq","value":"x"}),
        ] {
            assert!(validate(invalid.clone(), enforced).is_err(), "{invalid}");
        }
    }

    #[test]
    fn enforced_usage_rejects_unbounded_predicates() {
        for source in [
            json!({"type":"unique","attribute_codes":["title"]}),
            json!({"type":"acyclic","relationship_code":"source"}),
            json!({"type":"stale","attribute_code":"title","max_age_seconds":5}),
            json!({"type":"all_of","predicates":[{"type":"unique","attribute_codes":["title"]}]}),
        ] {
            assert!(validate(source.clone(), Usage::Finding).is_ok(), "{source}");
            assert!(
                validate(source.clone(), Usage::Enforced).is_err(),
                "{source}"
            );
            assert!(!predicate(source).is_sync_safe());
        }
    }

    #[test]
    fn linked_predicates_are_one_hop_and_bounded() {
        assert!(validate(json!({"type":"linked","relationship_code":"facility","predicate":{"type":"compare","attribute_code":"supplier","op":"eq","subject_attribute_code":"supplier"}}), Usage::Enforced).is_ok());
        assert!(validate(json!({"type":"linked","relationship_code":"title","predicate":{"type":"required","attribute_code":"x"}}), Usage::Enforced).is_err());
        assert!(validate(json!({"type":"linked","relationship_code":"facility","predicate":{"type":"linked","relationship_code":"x","predicate":{"type":"required","attribute_code":"x"}}}), Usage::Enforced).is_err());
        assert!(validate(json!({"type":"linked","relationship_code":"facility","predicate":{"type":"compare","attribute_code":"supplier","op":"eq","subject_attribute_code":"missing"}}), Usage::Enforced).is_err());
        assert!(
            validate(
                json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc"}),
                Usage::Enforced
            )
            .is_err()
        );
        assert!(validate(json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","min":3,"max":1}), Usage::Enforced).is_err());
        assert!(validate(json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","max":0,"predicate":{"type":"one_of","attribute_code":"status","values":["open"]}}), Usage::Enforced).is_ok());
        let deep = json!({"type":"all_of","predicates":[{"type":"all_of","predicates":[{"type":"all_of","predicates":[{"type":"all_of","predicates":[{"type":"required","attribute_code":"title"}]}]}]}]});
        assert!(validate(deep, Usage::Enforced).is_err());
    }

    #[test]
    fn compares_numbers_dates_strings_and_sets() {
        let related = Related::default();
        let subject = record(json!({
            "valid_from": "2026-01-02", "valid_until": "2026-01-01",
            "lower": 5, "upper": 10, "title": "A",
            "source": ["a", "b"], "target": ["b"], "other": ["c"]
        }));
        let range = json!({"type":"compare","attribute_code":"valid_from","op":"lte","other_attribute_code":"valid_until"});
        let failure = holds(range, &subject, &related).unwrap_err();
        assert_eq!(failure.attributes, vec!["valid_from", "valid_until"]);
        assert!(holds(json!({"type":"compare","attribute_code":"lower","op":"lt","other_attribute_code":"upper"}), &subject, &related).is_ok());
        assert!(
            holds(
                json!({"type":"compare","attribute_code":"title","op":"eq","value":"A"}),
                &subject,
                &related
            )
            .is_ok()
        );
        assert!(holds(json!({"type":"compare","attribute_code":"source","op":"disjoint","other_attribute_code":"target"}), &subject, &related).is_err());
        assert!(holds(json!({"type":"compare","attribute_code":"source","op":"disjoint","other_attribute_code":"other"}), &subject, &related).is_ok());
        assert!(holds(json!({"type":"compare","attribute_code":"source","op":"ne","other_attribute_code":"target"}), &subject, &related).is_ok());
        // Missing operands hold; requiredness is a separate predicate.
        assert!(holds(json!({"type":"compare","attribute_code":"missing","op":"lt","other_attribute_code":"upper"}), &subject, &related).is_ok());
        assert!(
            holds(
                json!({"type":"compare","attribute_code":"title","op":"lt","value":3}),
                &subject,
                &related
            )
            .is_err()
        );
    }

    #[test]
    fn integers_a_float_cannot_hold_compare_exactly() {
        let related = Related::default();
        let subject = record(json!({
            "lower": 9_007_199_254_740_992_i64, "upper": 9_007_199_254_740_993_i64
        }));
        let compare = |op: &str| {
            holds(
                json!({"type":"compare","attribute_code":"lower","op":op,"other_attribute_code":"upper"}),
                &subject,
                &related,
            )
        };
        assert!(compare("lt").is_ok());
        assert!(compare("ne").is_ok());
        assert!(compare("eq").is_err());
        assert!(compare("gte").is_err());
    }

    #[test]
    fn relative_dates_support_expiry() {
        let related = Related::default();
        let subject =
            record(json!({"valid_until": "2026-10-20", "expires_at": "2026-10-01T00:00:00Z"}));
        let within_30_days = json!({"type":"relative_date","attribute_code":"valid_until","op":"gte","offset_days":30});
        assert!(holds(within_30_days, &subject, &related).is_err());
        assert!(holds(json!({"type":"relative_date","attribute_code":"valid_until","op":"gte","offset_days":7}), &subject, &related).is_ok());
        assert!(
            holds(
                json!({"type":"relative_date","attribute_code":"expires_at","op":"gt"}),
                &subject,
                &related
            )
            .is_err()
        );
    }

    #[test]
    fn evaluates_linked_and_referencing_records() {
        let subject = record(json!({"supplier": ["s1"], "facility": ["f1", "f2"]}));
        let linked = |supplier: &str, id: &str| ResolvedRecord {
            id: id.into(),
            values: json!({"supplier": [supplier], "status": "released"})
                .as_object()
                .unwrap()
                .clone(),
            ..ResolvedRecord::default()
        };
        let mut related = Related::default();
        related.linked.insert(
            "facility".into(),
            RecordSet {
                records: vec![linked("s1", "f1"), linked("s2", "f2")],
                truncated: false,
            },
        );
        let same_supplier = json!({"type":"linked","relationship_code":"facility","predicate":{"type":"compare","attribute_code":"supplier","op":"eq","subject_attribute_code":"supplier"}});
        let failure = holds(same_supplier, &subject, &related).unwrap_err();
        assert_eq!(failure.attributes, vec!["facility", "supplier"]);
        assert_eq!(failure.evidence["failing_record_ids"], json!(["f2"]));
        assert!(holds(json!({"type":"linked","relationship_code":"facility","quantifier":"any","predicate":{"type":"compare","attribute_code":"supplier","op":"eq","subject_attribute_code":"supplier"}}), &subject, &related).is_ok());
        assert!(holds(json!({"type":"linked","relationship_code":"facility","predicate":{"type":"one_of","attribute_code":"status","values":["released"]}}), &subject, &related).is_ok());
        related.linked.get_mut("facility").unwrap().truncated = true;
        assert!(holds(json!({"type":"linked","relationship_code":"facility","predicate":{"type":"one_of","attribute_code":"status","values":["released"]}}), &subject, &related).is_err());

        let open = |id: &str, status: &str| ResolvedRecord {
            id: id.into(),
            values: json!({"status": status}).as_object().unwrap().clone(),
            ..ResolvedRecord::default()
        };
        related.referenced_by.insert(
            ("action".into(), "nc".into()),
            RecordSet {
                records: vec![open("a1", "closed"), open("a2", "open")],
                truncated: false,
            },
        );
        let no_open = json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","max":0,"predicate":{"type":"one_of","attribute_code":"status","values":["open"]}});
        let failure = holds(no_open, &subject, &related).unwrap_err();
        assert_eq!(failure.evidence["count"], json!(1));
        assert!(holds(json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","min":2}), &subject, &related).is_ok());
        assert!(holds(json!({"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","min":3}), &subject, &related).is_err());
    }

    #[test]
    fn reports_duplicates_cycles_and_alternatives() {
        let subject = record(json!({"title": "A"}));
        let mut related = Related::default();
        related
            .duplicates
            .insert(vec!["title".into()], vec!["other".into()]);
        related
            .cycles
            .insert("parent".into(), CycleState::Cycle(vec!["subject".into()]));
        assert!(
            holds(
                json!({"type":"unique","attribute_codes":["title"]}),
                &subject,
                &related
            )
            .is_err()
        );
        assert!(
            holds(
                json!({"type":"acyclic","relationship_code":"parent"}),
                &subject,
                &related
            )
            .is_err()
        );
        assert!(holds(json!({"type":"any_of","predicates":[{"type":"required","attribute_code":"missing"},{"type":"required","attribute_code":"title"}]}), &subject, &related).is_ok());
        let failure = holds(json!({"type":"any_of","predicates":[{"type":"required","attribute_code":"a"},{"type":"required","attribute_code":"b"}]}), &subject, &related).unwrap_err();
        assert!(
            failure
                .message
                .contains("'a' is required; or 'b' is required")
        );
    }

    #[test]
    fn requirements_name_related_data() {
        let requirements = Requirements::for_predicates([&predicate(
            json!({"type":"all_of","predicates":[
                {"type":"linked","relationship_code":"facility","predicate":{"type":"required","attribute_code":"x"}},
                {"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","max":0}
            ]}),
        )]);
        assert!(requirements.linked.contains("facility"));
        assert!(
            requirements
                .referenced_by
                .contains(&("action".into(), "nc".into()))
        );
    }

    #[test]
    fn record_checks_are_strict() {
        let schema = json!({"type":"object", CHECKS_KEY: [{"code":"range","message":"Bad range","predicate":{"type":"compare","attribute_code":"a","op":"lte","other_attribute_code":"b"}}]});
        assert_eq!(record_checks(&schema).unwrap().len(), 1);
        let duplicate = json!({CHECKS_KEY: [
            {"code":"x","predicate":{"type":"required","attribute_code":"a"}},
            {"code":"x","predicate":{"type":"required","attribute_code":"b"}}
        ]});
        assert!(record_checks(&duplicate).is_err());
        let unsafe_check = json!({CHECKS_KEY: [{"code":"x","predicate":{"type":"unique","attribute_codes":["a"]}}]});
        assert!(record_checks(&unsafe_check).is_err());
        let unknown = json!({CHECKS_KEY: [{"code":"x","when":1,"predicate":{"type":"required","attribute_code":"a"}}]});
        assert!(record_checks(&unknown).is_err());
    }

    #[test]
    fn blueprint_code_visitors_find_referencing_sources() {
        let raw = json!({"type":"all_of","predicates":[
            {"type":"required","attribute_code":"x"},
            {"type":"referenced_by","blueprint_code":"action","relationship_code":"nc","max":0}
        ]});
        let mut typed = predicate(raw.clone());
        assert_eq!(
            typed
                .blueprint_codes_mut()
                .into_iter()
                .map(|code| code.clone())
                .collect::<Vec<_>>(),
            ["action"]
        );
        let mut schema = json!({
            CHECKS_KEY: [{"code":"c","predicate":raw}],
            "x-attricat-status": {"transitions":[{"from":"a","to":"b","conditions":[
                {"code":"d","predicate":{"type":"referenced_by","blueprint_code":"task","relationship_code":"r","min":1}}
            ]}]}
        });
        visit_schema_blueprint_codes::<()>(&mut schema, &mut |code| {
            *code = format!("p_{code}");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            schema[CHECKS_KEY][0]["predicate"]["predicates"][1]["blueprint_code"],
            "p_action"
        );
        assert_eq!(
            schema["x-attricat-status"]["transitions"][0]["conditions"][0]["predicate"]["blueprint_code"],
            "p_task"
        );
    }
}

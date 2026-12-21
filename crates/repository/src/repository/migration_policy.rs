//! Which blueprint revision changes existing records follow automatically.
//!
//! A change that does not affect stored data, or that widens what the target
//! revision accepts, never blocks migration and carries stored values over
//! unchanged. A narrowing change may reject stored values, so the batch gate
//! refuses it and the per-record preview reports it. See
//! `docs/backend-architecture.md#blueprint-migration-policy`.

use crate::model::{
    Attribute, BlueprintMigrationBlocker, BlueprintMigrationBlockerKind, BlueprintWithAttributes,
};
use attricat_blueprint::FilePolicy;
use attricat_domain::attribute_options::{Cardinality, ContextEditable};
use attricat_validation::predicate::CHECKS_KEY;
use attricat_validation::status::{COLOR_KEY, LEGACY_TONE_KEY, STATUS_KEY};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Keywords that describe a schema without constraining values.
const ANNOTATION_KEYWORDS: &[&str] = &[
    "$comment",
    "$id",
    "$schema",
    "default",
    "deprecated",
    "description",
    "examples",
    "readOnly",
    "title",
    "writeOnly",
    attricat_validation::choices::ENUM_LABELS_KEY,
    attricat_validation::choices::ENUM_OPTIONS_KEY,
    "x-attricat-pattern-hint",
];
/// Keywords that act together: removing one alone can change what another
/// means, so the group must stay unchanged.
const CONDITIONAL_KEYWORDS: &[&str] = &["if", "then", "else"];
/// Keywords that constrain the properties `properties` and
/// `patternProperties` do not describe, so dropping a described property
/// moves it under them.
const ADDITIONAL_PROPERTIES_KEYWORDS: &[&str] = &["additionalProperties", "unevaluatedProperties"];
/// Keywords that describe properties by name or pattern.
const DESCRIBED_PROPERTIES_KEYWORDS: &[&str] = &["properties", "patternProperties"];
/// Array keywords that act together; any change to one of them counts as
/// narrowing while another is present.
const POSITIONAL_ITEMS_KEYWORDS: &[&str] = &["prefixItems", "additionalItems", "unevaluatedItems"];
/// Bounds a target widens by lowering.
const LOWER_BOUND_KEYWORDS: &[&str] = &[
    "minimum",
    "exclusiveMinimum",
    "minLength",
    "minItems",
    "minProperties",
];
/// Bounds a target widens by raising.
const UPPER_BOUND_KEYWORDS: &[&str] = &[
    "maximum",
    "exclusiveMaximum",
    "maxLength",
    "maxItems",
    "maxProperties",
];
const ENUM_KEYWORD: &str = "enum";
const TYPE_KEYWORD: &str = "type";
const REQUIRED_KEYWORD: &str = "required";
const PROPERTIES_KEYWORD: &str = "properties";
const ITEMS_KEYWORD: &str = "items";
const DEPENDENT_REQUIRED_KEYWORD: &str = "dependentRequired";
const INTEGER_TYPE: &str = "integer";
const NUMBER_TYPE: &str = "number";

/// What migrating from one published revision to another involves.
#[derive(Debug, Default)]
pub(super) struct MigrationCompatibility {
    /// Source attributes the target revision no longer has.
    pub removed_attribute_codes: Vec<String>,
    pub blockers: Vec<BlueprintMigrationBlocker>,
}

/// Compares two revisions for the automatic migration batch. Blueprint
/// options that only change later writes are not compared: views,
/// publication, connector jobs and `duplicate` (whether and how records are
/// copied, which never changes a stored value).
pub(super) fn migration_compatibility(
    source: &BlueprintWithAttributes,
    target: &BlueprintWithAttributes,
) -> MigrationCompatibility {
    let target_attributes: HashMap<_, _> = target
        .attributes
        .iter()
        .map(|attribute| (attribute.code.as_str(), attribute))
        .collect();
    let mut compatibility = MigrationCompatibility::default();
    let existing: HashSet<_> = source
        .attributes
        .iter()
        .map(|attribute| attribute.code.as_str())
        .collect();
    let kept: HashSet<_> = target_attributes
        .keys()
        .copied()
        .filter(|code| existing.contains(code))
        .collect();
    let generated: HashSet<_> = target
        .attributes
        .iter()
        .filter(|attribute| attribute.generated.is_some())
        .map(|attribute| attribute.code.as_str())
        .collect();
    if !record_schema_widens(
        source.blueprint.record_schema.as_ref(),
        target.blueprint.record_schema.as_ref(),
        &kept,
        &generated,
    ) {
        compatibility.blockers.push(BlueprintMigrationBlocker {
            kind: BlueprintMigrationBlockerKind::RecordSchemaNarrowed,
            attribute_code: None,
        });
    }
    for source_attribute in &source.attributes {
        match target_attributes.get(source_attribute.code.as_str()) {
            None => compatibility
                .removed_attribute_codes
                .push(source_attribute.code.clone()),
            Some(target_attribute) => compatibility.blockers.extend(
                attribute_blockers(source_attribute, target_attribute)
                    .into_iter()
                    .map(|kind| BlueprintMigrationBlocker {
                        kind,
                        attribute_code: Some(source_attribute.code.clone()),
                    }),
            ),
        }
    }
    compatibility
}

/// Why records cannot carry a kept attribute's values over automatically.
/// Options that only affect presentation, reads or later writes are not
/// compared: `readonly`, `lock_when_referenced`, an `owned_records` attribute's
/// `blueprint` and `back_link` (it holds no values), `context_fallback`,
/// `default_value` and `default_from` (applied when a value is written),
/// `target_scope` and `picker_filter` (checked when a link is chosen;
/// publishing warns about relationships they no longer fit), labels and
/// tags.
fn attribute_blockers(
    source: &Attribute,
    target: &Attribute,
) -> Vec<BlueprintMigrationBlockerKind> {
    use BlueprintMigrationBlockerKind as Kind;
    let mut blockers = Vec::new();
    if source.value_type != target.value_type {
        blockers.push(Kind::ValueTypeChanged);
    }
    if !schema_widens(source.value_schema.as_ref(), target.value_schema.as_ref()) {
        blockers.push(Kind::ValueSchemaNarrowed);
    }
    if !file_policy_widens(source.file_policy.as_ref(), target.file_policy.as_ref()) {
        blockers.push(Kind::FilePolicyNarrowed);
    }
    if !relationship_targets_widen(
        &source.target_blueprint_codes,
        &target.target_blueprint_codes,
    ) {
        blockers.push(Kind::RelationshipTargetsNarrowed);
    }
    if !cardinality_widens(source.cardinality, target.cardinality) {
        blockers.push(Kind::CardinalityNarrowed);
    }
    if !cardinality_widens(source.target_cardinality, target.target_cardinality) {
        blockers.push(Kind::TargetCardinalityNarrowed);
    }
    if !context_editable_widens(source.context_editable, target.context_editable) {
        blockers.push(Kind::ContextEditableNarrowed);
    }
    // Removing a generator keeps the numbers already assigned.
    if target.generated.is_some() && source.generated != target.generated {
        blockers.push(Kind::GeneratedChanged);
    }
    // Stored links may not form the tree a new hierarchy requires.
    if target.hierarchy.is_some() && source.hierarchy != target.hierarchy {
        blockers.push(Kind::HierarchyChanged);
    }
    // A balance is derived from movements under its own policy.
    if target.balance.is_some() && source.balance != target.balance {
        blockers.push(Kind::BalanceChanged);
    }
    // Stored values follow the extension type's own format.
    if target.extension_type.is_some() && source.extension_type != target.extension_type {
        blockers.push(Kind::ExtensionTypeChanged);
    }
    blockers
}

/// Whether a relationship's stored links fit the target revision: every
/// blueprint the source allowed is still allowed, and neither direction
/// allows fewer links.
pub(super) fn relationship_contract_widens(source: &Attribute, target: &Attribute) -> bool {
    relationship_targets_widen(
        &source.target_blueprint_codes,
        &target.target_blueprint_codes,
    ) && relationship_cardinality_widens(source, target)
}

/// Whether every blueprint `source` allows is still allowed by `target`. An
/// empty list allows any record blueprint, so it widens only to another empty
/// list.
pub(super) fn relationship_targets_widen(source: &[String], target: &[String]) -> bool {
    target.is_empty() || (!source.is_empty() && source.iter().all(|code| target.contains(code)))
}

pub(super) fn relationship_cardinality_widens(source: &Attribute, target: &Attribute) -> bool {
    cardinality_widens(source.cardinality, target.cardinality)
        && cardinality_widens(source.target_cardinality, target.target_cardinality)
}

/// Whether stored files fit the target revision's file contract.
pub(super) fn file_contract_widens(source: &Attribute, target: &Attribute) -> bool {
    file_policy_widens(source.file_policy.as_ref(), target.file_policy.as_ref())
        && cardinality_widens(source.cardinality, target.cardinality)
}

/// An unset cardinality is `many`.
fn cardinality_widens(source: Option<Cardinality>, target: Option<Cardinality>) -> bool {
    let source = source.unwrap_or(Cardinality::Many);
    let target = target.unwrap_or(Cardinality::Many);
    source == target || (source == Cardinality::One && target == Cardinality::Many)
}

fn context_editable_widens(source: ContextEditable, target: ContextEditable) -> bool {
    source == target || (source == ContextEditable::Default && target == ContextEditable::All)
}

/// Whether every file the source policy accepts is accepted by the target.
/// An empty allow-list accepts any type; `ordered` and `purposes` do not
/// restrict which files are stored.
fn file_policy_widens(source: Option<&Value>, target: Option<&Value>) -> bool {
    if source == target {
        return true;
    }
    let (Some(source), Some(target)) = (source, target) else {
        return false;
    };
    let (Ok(source), Ok(target)) = (
        serde_json::from_value::<FilePolicy>(source.clone()),
        serde_json::from_value::<FilePolicy>(target.clone()),
    ) else {
        return false;
    };
    let allow_list_widens = |source: &[String], target: &[String]| {
        target.is_empty() || (!source.is_empty() && source.iter().all(|item| target.contains(item)))
    };
    cardinality_widens(Some(source.cardinality), Some(target.cardinality))
        && allow_list_widens(&source.allowed_mime_groups, &target.allowed_mime_groups)
        && allow_list_widens(&source.allowed_extensions, &target.allowed_extensions)
        && match (source.max_bytes, target.max_bytes) {
            (_, None) => true,
            (Some(source), Some(target)) => target >= source,
            (None, Some(_)) => false,
        }
        && (source.image_only || !target.image_only)
}

/// Whether the target record schema accepts every record the source schema
/// accepted, once migrated. Only `kept` attributes (in both revisions) hold
/// values after migration: new attributes have none yet and removed ones are
/// archived, so property constraints on them alone never block. A generated
/// attribute is numbered as each record migrates, so requiring it never
/// needs input.
fn record_schema_widens(
    source: Option<&Value>,
    target: Option<&Value>,
    kept: &HashSet<&str>,
    generated: &HashSet<&str>,
) -> bool {
    let Some(target) = target else {
        return true;
    };
    let empty = Value::Object(Map::new());
    let source = source.unwrap_or(&empty);
    let (Value::Object(source), Value::Object(target)) = (source, target) else {
        return subschema_widens(source, target);
    };
    let mut source = source.clone();
    let mut target = target.clone();
    if let Some(Value::Array(required)) = target.get_mut(REQUIRED_KEYWORD) {
        required.retain(|name| name.as_str().is_none_or(|name| !generated.contains(name)));
    }
    for schema in [&mut source, &mut target] {
        if let Some(Value::Object(properties)) = schema.get_mut(PROPERTIES_KEYWORD) {
            properties.retain(|name, _| kept.contains(name.as_str()));
        }
    }
    let dependent_required = dependent_required_widens(
        source.remove(DEPENDENT_REQUIRED_KEYWORD),
        target.remove(DEPENDENT_REQUIRED_KEYWORD),
        kept,
        generated,
    );
    let checks = list_widens(source.remove(CHECKS_KEY), target.remove(CHECKS_KEY));
    dependent_required && checks && subschema_widens(&Value::Object(source), &Value::Object(target))
}

/// Every dependency the target adds for a kept attribute was already
/// required, or is generated.
fn dependent_required_widens(
    source: Option<Value>,
    target: Option<Value>,
    kept: &HashSet<&str>,
    generated: &HashSet<&str>,
) -> bool {
    let Some(target) = target else {
        return true;
    };
    let source = source.unwrap_or_else(|| Value::Object(Map::new()));
    let (Value::Object(source), Value::Object(target)) = (&source, &target) else {
        return source == target;
    };
    target.iter().all(|(attribute, dependencies)| {
        if !kept.contains(attribute.as_str()) {
            return true;
        }
        let Value::Array(dependencies) = dependencies else {
            return source.get(attribute) == Some(dependencies);
        };
        let before = source
            .get(attribute)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        dependencies.iter().all(|dependency| {
            before.contains(dependency)
                || dependency
                    .as_str()
                    .is_some_and(|code| generated.contains(code))
        })
    })
}

/// Every entry of a target list (such as record checks) was already in the
/// source list.
fn list_widens(source: Option<Value>, target: Option<Value>) -> bool {
    let Some(target) = target else {
        return true;
    };
    let source = source.unwrap_or_else(|| Value::Array(Vec::new()));
    match (&source, &target) {
        (Value::Array(source), Value::Array(target)) => {
            target.iter().all(|entry| source.contains(entry))
        }
        _ => source == target,
    }
}

/// Whether the target JSON Schema accepts every value the source accepts. An
/// absent schema accepts everything. The comparison is conservative: a
/// change it does not recognise as widening counts as narrowing.
pub(super) fn schema_widens(source: Option<&Value>, target: Option<&Value>) -> bool {
    let Some(target) = target else {
        return true;
    };
    let empty = Value::Object(Map::new());
    subschema_widens(source.unwrap_or(&empty), target)
}

/// Compare every status rule, ignoring only the presentation of each option.
fn without_status_colors(status: &Value) -> Value {
    let mut status = status.clone();
    if let Some(options) = status.get_mut("options").and_then(Value::as_array_mut) {
        for option in options.iter_mut().filter_map(Value::as_object_mut) {
            option.remove(COLOR_KEY);
            option.remove(LEGACY_TONE_KEY);
        }
    }
    status
}

fn subschema_widens(source: &Value, target: &Value) -> bool {
    if source == target {
        return true;
    }
    let empty = Map::new();
    let target = match target {
        Value::Bool(true) => return true,
        Value::Object(target) => target,
        _ => return false,
    };
    let source = match source {
        Value::Bool(false) => return true,
        Value::Bool(true) => &empty,
        Value::Object(source) => source,
        _ => return false,
    };
    if CONDITIONAL_KEYWORDS
        .iter()
        .any(|keyword| source.get(*keyword) != target.get(*keyword))
        || !described_properties_kept(source, target)
        || !positional_items_unchanged(source, target)
    {
        return false;
    }
    // A keyword only the source has is a constraint the target dropped.
    target.iter().all(|(keyword, target_value)| {
        let keyword = keyword.as_str();
        if ANNOTATION_KEYWORDS.contains(&keyword) || source.get(keyword) == Some(target_value) {
            return true;
        }
        let source_value = source.get(keyword);
        if LOWER_BOUND_KEYWORDS.contains(&keyword) {
            return source_value.is_some_and(|source| number_at_most(target_value, source));
        }
        if UPPER_BOUND_KEYWORDS.contains(&keyword) {
            return source_value.is_some_and(|source| number_at_most(source, target_value));
        }
        match keyword {
            STATUS_KEY => source_value
                .is_some_and(|s| without_status_colors(s) == without_status_colors(target_value)),
            ENUM_KEYWORD => {
                source_value.is_some_and(|source| array_contains_all(target_value, source))
            }
            TYPE_KEYWORD => source_value.is_some_and(|source| types_widen(source, target_value)),
            REQUIRED_KEYWORD => match source_value {
                Some(source) => array_contains_all(source, target_value),
                None => target_value.as_array().is_some_and(Vec::is_empty),
            },
            PROPERTIES_KEYWORD => properties_widen(source_value, target_value),
            ITEMS_KEYWORD => {
                subschema_widens(source_value.unwrap_or(&Value::Bool(true)), target_value)
            }
            _ => false,
        }
    })
}

/// While the target constrains additional properties, every property the
/// source described stays described, with a schema that widens it; otherwise a
/// dropped description would put stored properties under the stricter
/// additional-properties schema.
fn described_properties_kept(source: &Map<String, Value>, target: &Map<String, Value>) -> bool {
    // Only the target's own keywords constrain what it no longer describes.
    let constrained = ADDITIONAL_PROPERTIES_KEYWORDS
        .iter()
        .any(|keyword| target.contains_key(*keyword));
    !constrained
        || DESCRIBED_PROPERTIES_KEYWORDS.iter().all(|keyword| {
            match (source.get(*keyword), target.get(*keyword)) {
                (None, _) => true,
                (Some(Value::Object(source)), Some(Value::Object(target))) => {
                    source.iter().all(|(name, source)| {
                        target
                            .get(name)
                            .is_some_and(|target| subschema_widens(source, target))
                    })
                }
                (source, target) => source == target,
            }
        })
}

/// While positional array keywords are present, `items` and all of them stay
/// as they are.
fn positional_items_unchanged(source: &Map<String, Value>, target: &Map<String, Value>) -> bool {
    let positional = POSITIONAL_ITEMS_KEYWORDS
        .iter()
        .any(|keyword| source.contains_key(*keyword) || target.contains_key(*keyword));
    !positional
        || POSITIONAL_ITEMS_KEYWORDS
            .iter()
            .chain([&ITEMS_KEYWORD])
            .all(|keyword| source.get(*keyword) == target.get(*keyword))
}

fn number_at_most(lower: &Value, upper: &Value) -> bool {
    matches!((lower.as_f64(), upper.as_f64()), (Some(lower), Some(upper)) if lower <= upper)
}

fn array_contains_all(container: &Value, contained: &Value) -> bool {
    matches!((container, contained), (Value::Array(container), Value::Array(contained))
        if contained.iter().all(|value| container.contains(value)))
}

/// Every source type is still allowed; `number` covers `integer`.
fn types_widen(source: &Value, target: &Value) -> bool {
    let names = |value: &Value| -> Option<BTreeSet<String>> {
        match value {
            Value::String(name) => Some(BTreeSet::from([name.clone()])),
            Value::Array(names) => names
                .iter()
                .map(|name| name.as_str().map(str::to_owned))
                .collect(),
            _ => None,
        }
    };
    let (Some(source), Some(target)) = (names(source), names(target)) else {
        return false;
    };
    source
        .iter()
        .all(|name| target.contains(name) || (name == INTEGER_TYPE && target.contains(NUMBER_TYPE)))
}

/// Each target property schema widens its source counterpart; a property the
/// source did not describe was unconstrained.
fn properties_widen(source: Option<&Value>, target: &Value) -> bool {
    let empty = Map::new();
    let source = match source {
        None => &empty,
        Some(Value::Object(source)) => source,
        Some(_) => return false,
    };
    let Value::Object(target) = target else {
        return false;
    };
    target.iter().all(|(name, target)| {
        subschema_widens(source.get(name).unwrap_or(&Value::Bool(true)), target)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn widens(source: Value, target: Value) -> bool {
        schema_widens(Some(&source), Some(&target))
    }

    #[test]
    fn option_colors_do_not_block_carry_over() {
        let plain = json!({"enum":["a"]});
        let colored = json!({"enum":["a"], attricat_validation::choices::ENUM_OPTIONS_KEY: [{"code":"a","color":"purple"}]});
        assert!(widens(plain.clone(), colored.clone()) && widens(colored, plain));
        let base = json!({STATUS_KEY:{"version":1,"options":[{"code":"a","label":"A"}]}});
        let mut old = base.clone();
        old[STATUS_KEY]["options"][0][LEGACY_TONE_KEY] = json!("warning");
        let mut new = base.clone();
        new[STATUS_KEY]["options"][0][COLOR_KEY] = json!("blue");
        assert!(widens(base.clone(), new.clone()));
        assert!(widens(old.clone(), new.clone()));
        assert!(widens(new.clone(), base));
        new[STATUS_KEY]["options"][0]["lock"] = json!("all");
        assert!(!widens(old, new));
    }

    #[test]
    fn value_schema_widening_is_recognised() {
        assert!(schema_widens(Some(&json!({"maxLength": 5})), None));
        assert!(widens(json!({"maxLength": 5}), json!({"maxLength": 10})));
        assert!(widens(json!({"minimum": 1}), json!({"minimum": 0})));
        assert!(widens(json!({"enum": ["a"]}), json!({"enum": ["a", "b"]})));
        assert!(widens(
            json!({"type": "integer"}),
            json!({"type": "number"})
        ));
        assert!(widens(
            json!({"type": "string", "pattern": "^a"}),
            json!({"type": "string"})
        ));
        assert!(widens(
            json!({"type": "string"}),
            json!({"type": "string", "title": "Name", "x-attricat-pattern-hint": "hint"})
        ));
        assert!(widens(
            json!({"type": "object", "required": ["a", "b"], "properties": {"a": {"maxLength": 1}}}),
            json!({"type": "object", "required": ["a"], "properties": {"a": {"maxLength": 2}}})
        ));
    }

    #[test]
    fn value_schema_narrowing_is_rejected() {
        assert!(!schema_widens(None, Some(&json!({"maxLength": 5}))));
        assert!(!widens(json!({"maxLength": 10}), json!({"maxLength": 5})));
        assert!(!widens(json!({}), json!({"minimum": 0})));
        assert!(!widens(json!({"enum": ["a", "b"]}), json!({"enum": ["a"]})));
        assert!(!widens(
            json!({"type": "number"}),
            json!({"type": "integer"})
        ));
        assert!(!widens(
            json!({"type": "string"}),
            json!({"type": "string", "format": "email"})
        ));
        assert!(!widens(
            json!({"if": {"const": 1}, "then": {"maximum": 1}}),
            json!({"then": {"maximum": 1}})
        ));
    }

    #[test]
    fn dropping_a_described_property_under_additional_properties_narrows() {
        let source = json!({
            "type": "object",
            "properties": {"a": {"type": "string"}},
            "additionalProperties": false
        });
        assert!(!widens(
            source.clone(),
            json!({"type": "object", "additionalProperties": false})
        ));
        assert!(!widens(
            source.clone(),
            json!({"type": "object", "properties": {"a": {"type": "string", "maxLength": 1}}, "additionalProperties": false})
        ));
        assert!(widens(
            source.clone(),
            json!({"type": "object", "properties": {"a": {"type": "string"}, "b": true}, "additionalProperties": false})
        ));
        assert!(widens(source, json!({"type": "object"})));
        assert!(!widens(
            json!({"prefixItems": [{"type": "string"}], "items": false}),
            json!({"items": false})
        ));
    }

    #[test]
    fn record_schema_ignores_properties_of_removed_and_new_attributes() {
        let kept = HashSet::from(["title"]);
        let generated = HashSet::new();
        let source = json!({
            "properties": {"title": {"maxLength": 5}, "legacy": {}},
            "additionalProperties": false
        });
        let target = json!({
            "properties": {"title": {"maxLength": 5}, "notes": {"maxLength": 9}},
            "additionalProperties": false
        });
        assert!(record_schema_widens(
            Some(&source),
            Some(&target),
            &kept,
            &generated
        ));
        let dropped = json!({"properties": {}, "additionalProperties": false});
        assert!(!record_schema_widens(
            Some(&source),
            Some(&dropped),
            &kept,
            &generated
        ));
    }

    #[test]
    fn record_schema_allows_new_optional_attributes_and_dropped_requirements() {
        let existing = HashSet::from(["title", "sku"]);
        let generated = HashSet::from(["number"]);
        let source = json!({"required": ["title", "sku"]});
        let target = json!({
            "required": ["title", "number"],
            "properties": {"notes": {"maxLength": 100}},
            "dependentRequired": {"notes": ["title"]}
        });
        assert!(record_schema_widens(
            Some(&source),
            Some(&target),
            &existing,
            &generated
        ));
    }

    #[test]
    fn record_schema_rejects_new_requirements() {
        let existing = HashSet::from(["title", "sku"]);
        let generated = HashSet::new();
        let source = json!({"required": ["title"]});
        for target in [
            json!({"required": ["title", "notes"]}),
            json!({"required": ["title"], "properties": {"sku": {"maxLength": 3}}}),
            json!({"required": ["title"], "dependentRequired": {"sku": ["title"]}}),
            json!({"required": ["title"], CHECKS_KEY: [{"code": "positive"}]}),
        ] {
            assert!(
                !record_schema_widens(Some(&source), Some(&target), &existing, &generated),
                "{target}"
            );
        }
    }

    fn file_policy(value: Value) -> Value {
        let mut policy = json!({
            "cardinality": "one",
            "allowed_mime_groups": ["image"],
            "allowed_extensions": [],
            "max_bytes": 1000,
            "image_only": true
        });
        policy
            .as_object_mut()
            .unwrap()
            .extend(value.as_object().unwrap().clone());
        policy
    }

    #[test]
    fn file_policy_widens_only_when_every_stored_file_still_fits() {
        let source = file_policy(json!({}));
        for target in [
            json!({"cardinality": "many"}),
            json!({"allowed_mime_groups": ["image", "document"], "image_only": false}),
            json!({"allowed_mime_groups": [], "image_only": false}),
            json!({"max_bytes": 2000}),
            json!({"max_bytes": null}),
            json!({"ordered": true, "purposes": ["gallery"]}),
        ] {
            assert!(
                file_policy_widens(Some(&source), Some(&file_policy(target.clone()))),
                "{target}"
            );
        }
        for target in [
            json!({"max_bytes": 500}),
            json!({"allowed_extensions": ["png"]}),
        ] {
            assert!(
                !file_policy_widens(Some(&source), Some(&file_policy(target.clone()))),
                "{target}"
            );
        }
        assert!(!file_policy_widens(
            Some(&file_policy(json!({"cardinality": "many"}))),
            Some(&source)
        ));
    }

    #[test]
    fn cardinality_and_context_only_widen_one_way() {
        assert!(cardinality_widens(Some(Cardinality::One), None));
        assert!(!cardinality_widens(None, Some(Cardinality::One)));
        assert!(context_editable_widens(
            ContextEditable::Default,
            ContextEditable::All
        ));
        assert!(!context_editable_widens(
            ContextEditable::All,
            ContextEditable::Default
        ));
        assert!(relationship_targets_widen(
            &["a".to_owned()],
            &["a".to_owned(), "b".to_owned()]
        ));
        assert!(!relationship_targets_widen(
            &["a".to_owned(), "b".to_owned()],
            &["a".to_owned()]
        ));
        // An empty list allows any record blueprint.
        assert!(relationship_targets_widen(&[], &[]));
        assert!(relationship_targets_widen(&["a".to_owned()], &[]));
        assert!(!relationship_targets_widen(&[], &["a".to_owned()]));
    }
}

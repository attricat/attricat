use std::collections::{HashMap, HashSet};

use attricat_domain::attribute_options::{Cardinality, ContextEditable};
use attricat_domain::value_type::ValueType;
use sha2::{Digest, Sha256};

use crate::{
    AttributeDeclaration, BlueprintDefinition, BlueprintError, BlueprintKind, CompiledBlueprint,
    EffectiveAttribute, ResolvedInclude, UniqueKeyDefinition,
};

pub fn compile(
    definition: BlueprintDefinition,
    resolved_includes: &[ResolvedInclude],
    source: &str,
) -> Result<CompiledBlueprint, BlueprintError> {
    let resolved_by_alias: HashMap<_, _> = resolved_includes
        .iter()
        .map(|include| (include.alias.as_str(), include))
        .collect();

    for include in &definition.includes {
        let resolved = resolved_by_alias
            .get(include.alias.as_str())
            .ok_or_else(|| BlueprintError::InvalidResolvedInclude(include.alias.clone()))?;
        if resolved.code != include.code || resolved.version != include.version {
            return Err(BlueprintError::InvalidResolvedInclude(
                include.alias.clone(),
            ));
        }
    }
    if resolved_by_alias.len() != definition.includes.len() {
        return Err(BlueprintError::InvalidResolvedInclude(
            "unexpected include".to_owned(),
        ));
    }

    let mut attributes = Vec::with_capacity(definition.attributes.len());
    for (position, declaration) in definition.attributes.iter().enumerate() {
        let (
            code,
            name,
            value_type,
            value_schema,
            extension_type,
            default_value,
            default_from,
            file_policy,
            target_blueprint,
            target_blueprints,
            cardinality,
            target_cardinality,
            hierarchy,
            tags,
            context_fallback,
            context_editable,
            readonly,
            lock_when_referenced,
            owned_by_target,
            duplicate_value,
            generated,
            balance,
            target_scope,
            picker_filter,
        ) = match declaration {
            AttributeDeclaration::Local(local) => (
                local.code.clone(),
                local.name.clone(),
                local.value_type,
                local.value_schema.clone(),
                local.extension_type.as_ref().map(|reference| {
                    serde_json::json!({
                        "reference": reference,
                        "configuration": local.extension_configuration,
                    })
                }),
                local.default_value.clone(),
                local.default_from.clone(),
                local.file_policy.clone(),
                local.target_blueprint.clone(),
                local.target_blueprints.clone(),
                local.cardinality,
                local.target_cardinality,
                local.hierarchy.clone(),
                local.tags.clone(),
                local.context_fallback,
                local.context_editable,
                local.readonly,
                local.lock_when_referenced,
                local.owned_by_target,
                local.duplicate_value.clone(),
                local.generated.clone(),
                local.balance.clone(),
                local.target_scope.clone(),
                local.picker_filter.clone(),
            ),
            AttributeDeclaration::Selection {
                code,
                include_alias,
                attribute_code,
                lock_when_referenced,
            } => {
                let include = resolved_by_alias
                    .get(include_alias.as_str())
                    .ok_or_else(|| BlueprintError::UnknownIncludeAlias(include_alias.clone()))?;
                let attribute = include
                    .attributes
                    .iter()
                    .find(|attribute| attribute.code == *attribute_code)
                    .ok_or_else(|| BlueprintError::UnknownIncludedAttribute {
                        alias: include_alias.clone(),
                        attribute: attribute_code.clone(),
                    })?;
                (
                    code.clone(),
                    attribute.name.clone(),
                    attribute.value_type,
                    attribute.value_schema.clone(),
                    attribute.extension_type.clone(),
                    attribute.default_value.clone(),
                    None,
                    attribute.file_policy.clone(),
                    attribute.target_blueprint.clone(),
                    attribute.target_blueprints.clone(),
                    attribute.cardinality,
                    attribute.target_cardinality,
                    attribute.hierarchy.clone(),
                    attribute.tags.clone(),
                    attribute.context_fallback,
                    attribute.context_editable,
                    attribute.readonly,
                    attribute.lock_when_referenced || *lock_when_referenced,
                    attribute.owned_by_target,
                    attribute.duplicate_value.clone(),
                    None,
                    None,
                    attribute.target_scope.clone(),
                    attribute.picker_filter.clone(),
                )
            }
        };
        attributes.push(EffectiveAttribute {
            code,
            name,
            value_type,
            value_schema,
            extension_type,
            default_value,
            default_from,
            file_policy,
            target_blueprint,
            target_blueprints,
            cardinality,
            target_cardinality,
            hierarchy,
            tags,
            context_fallback,
            context_editable,
            readonly,
            lock_when_referenced,
            owned_by_target,
            duplicate_value,
            generated,
            balance,
            target_scope,
            picker_filter,
            position: position as i64,
        });
    }
    if definition.kind == BlueprintKind::Record
        && let Some(schema) = &definition.record_schema
    {
        validate_record_schema_attributes(schema, &attributes)?;
    }
    validate_default_from_first_hops(&attributes)?;
    validate_declarative_checks(&definition, &attributes)?;
    validate_unique_key_attributes(&definition.unique_keys, &attributes)?;
    validate_selected_hierarchies(&definition.code, &definition.kind, &attributes)?;
    validate_owned_by_target(&definition, &attributes)?;
    crate::duplicate::validate_duplicate_policy(&definition, &attributes)?;
    validate_duplicate_values(&definition, &attributes)?;
    crate::movements::validate_target_scopes(&attributes)?;
    crate::picker_filter::validate_picker_filters(&attributes)?;
    crate::movements::validate_reserved_balances(&attributes)?;
    crate::movements::validate_movement_attributes(
        &definition.code,
        &definition.movements,
        &attributes,
    )?;
    crate::movements::protect_managed_attributes(&definition.movements, &mut attributes);
    if definition.kind == BlueprintKind::Record && !definition.views.contains_key("dropdown_option")
    {
        return Err(BlueprintError::MissingDropdownOptionView);
    }
    if definition.views.contains_key("edit") {
        return Err(BlueprintError::EditViewRemoved);
    }
    for (name, view) in &definition.views {
        crate::view_validation::validate_view(
            name,
            view,
            &attributes,
            &definition.code,
            &definition.kind,
        )?;
    }
    Ok(CompiledBlueprint {
        code: definition.code,
        name: definition.name,
        description: definition.description,
        kind: definition.kind,
        raw_definition_hash: raw_hash(source),
        includes: definition.includes,
        views: definition.views,
        record_schema: definition.record_schema,
        embedded_rules: definition.embedded_rules,
        unique_keys: definition.unique_keys,
        movements: definition.movements,
        duplicate: definition.duplicate,
        attributes,
    })
}

/// A `default_from` path starts at one of the blueprint's own relationships
/// with `cardinality: one`, so the source is a single record. Later hops are
/// resolved against the published target blueprints when the blueprint is
/// saved.
fn validate_default_from_first_hops(
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    for attribute in attributes {
        let Some(path) = &attribute.default_from else {
            continue;
        };
        let first = path.split('.').next().expect("a path has a first hop");
        let relationship = attributes.iter().find(|candidate| candidate.code == first);
        let message = match relationship {
            None => format!("'{first}' is not an attribute of this blueprint"),
            Some(relationship) if relationship.value_type != ValueType::Relationship => {
                format!("'{first}' must be a relationship")
            }
            Some(relationship) if relationship.cardinality != Some(Cardinality::One) => {
                format!("relationship '{first}' must have cardinality: one")
            }
            Some(_) => continue,
        };
        return Err(BlueprintError::InvalidDefaultFrom {
            code: attribute.code.clone(),
            message,
        });
    }
    Ok(())
}

/// Type-checks record-schema checks and status transition conditions against
/// the effective attributes. They share one predicate engine.
fn validate_declarative_checks(
    definition: &BlueprintDefinition,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    use attricat_validation::predicate::{
        MAX_RECORD_CHECKS, MAX_TRANSITION_CONDITIONS, Usage, record_checks, validate_checks,
    };
    use attricat_validation::status::transition_edges;
    let types: HashMap<String, ValueType> = attributes
        .iter()
        .map(|attribute| (attribute.code.clone(), attribute.value_type))
        .collect();
    if let Some(schema) = &definition.record_schema {
        let invalid = |message: String| BlueprintError::InvalidJsonSchema {
            field: "record_schema".to_owned(),
            message,
        };
        let checks = record_checks(schema).map_err(invalid)?;
        validate_checks(&checks, Some(&types), Usage::Enforced, MAX_RECORD_CHECKS)
            .map_err(|message| invalid(format!("invalid x-attricat-checks: {message}")))?;
    }
    for attribute in attributes {
        let Some(edges) = attribute.value_schema.as_ref().and_then(transition_edges) else {
            continue;
        };
        for edge in edges {
            let invalid = |message: String| BlueprintError::InvalidJsonSchema {
                field: format!("attributes.{}.value_schema", attribute.code),
                message,
            };
            let conditions = edge.conditions.map_err(invalid)?;
            validate_checks(
                &conditions,
                Some(&types),
                Usage::Enforced,
                MAX_TRANSITION_CONDITIONS,
            )
            .map_err(|message| {
                invalid(format!("invalid status transition conditions: {message}"))
            })?;
        }
    }
    Ok(())
}

/// Key attributes must have one comparable value per context: scalars other
/// than JSON, or relationships limited to one target.
fn validate_unique_key_attributes(
    keys: &[UniqueKeyDefinition],
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    for key in keys {
        for code in &key.attributes {
            let attribute = attributes
                .iter()
                .find(|attribute| attribute.code == *code)
                .ok_or_else(|| BlueprintError::InvalidUniqueKey {
                    key: key.code.clone(),
                    message: format!("unknown attribute '{code}'"),
                })?;
            let supported = match attribute.value_type {
                ValueType::Json | ValueType::File => false,
                ValueType::Relationship => attribute.cardinality == Some(Cardinality::One),
                ValueType::String
                | ValueType::Number
                | ValueType::Integer
                | ValueType::Boolean
                | ValueType::Date
                | ValueType::Datetime
                | ValueType::Time => true,
            };
            if !supported {
                return Err(BlueprintError::InvalidUniqueKey {
                    key: key.code.clone(),
                    message: format!(
                        "attribute '{code}' must be a scalar other than json, or a relationship with cardinality: one"
                    ),
                });
            }
        }
    }
    Ok(())
}

/// An `owned_by_target` relationship names the one record a record is part
/// of: a single link that only the default context holds, required on every
/// record, and not one a movement manages. A blueprint is part of at most one
/// kind of record through at most one attribute. Ownership cycles between
/// blueprints are allowed and bounded when a duplicate copies them.
fn validate_owned_by_target(
    definition: &BlueprintDefinition,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    let mut owning = attributes
        .iter()
        .filter(|attribute| attribute.owned_by_target);
    let Some(attribute) = owning.next() else {
        return Ok(());
    };
    let invalid = |message: String| BlueprintError::InvalidOwnedByTarget {
        code: attribute.code.clone(),
        message,
    };
    if let Some(other) = owning.next() {
        return Err(invalid(format!(
            "only one attribute may be owned_by_target; '{}' is too",
            other.code
        )));
    }
    if attribute.value_type != ValueType::Relationship {
        return Err(invalid(
            "only relationship attributes can be owned_by_target".into(),
        ));
    }
    if attribute.cardinality != Some(Cardinality::One) {
        return Err(invalid(
            "an owned_by_target relationship requires cardinality: one".into(),
        ));
    }
    if attribute.context_editable != ContextEditable::Default {
        return Err(invalid(
            "an owned_by_target relationship requires context_editable: default".into(),
        ));
    }
    if definition
        .movements
        .iter()
        .any(|movement| movement.target.relationship == attribute.code && !movement.target.editable)
    {
        return Err(invalid(
            "a relationship a movement manages cannot be owned_by_target".into(),
        ));
    }
    if definition.kind == BlueprintKind::Record {
        let required = definition
            .record_schema
            .as_ref()
            .and_then(|schema| schema.get("required"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|required| {
                required
                    .iter()
                    .any(|code| code.as_str() == Some(attribute.code.as_str()))
            });
        if !required {
            return Err(invalid(
                "an owned_by_target relationship must be listed in record_schema.required".into(),
            ));
        }
    }
    Ok(())
}

/// A `duplicate_value` gives every copy the same value, so it cannot be part
/// of a unique key, and cannot replace a value a movement sets.
fn validate_duplicate_values(
    definition: &BlueprintDefinition,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    for attribute in attributes
        .iter()
        .filter(|attribute| attribute.duplicate_value.is_some())
    {
        let invalid = |message: &str| BlueprintError::InvalidDuplicateValue {
            code: attribute.code.clone(),
            message: message.into(),
        };
        if definition
            .unique_keys
            .iter()
            .any(|key| key.attributes.contains(&attribute.code))
        {
            return Err(invalid(
                "a unique key attribute cannot have a duplicate_value",
            ));
        }
        if definition
            .movements
            .iter()
            .any(|movement| movement.result.as_deref() == Some(attribute.code.as_str()))
        {
            return Err(invalid(
                "a value a movement sets cannot have a duplicate_value",
            ));
        }
    }
    Ok(())
}

/// A hierarchy selected from a mixin must still be able to target the
/// consuming blueprint.
fn validate_selected_hierarchies(
    blueprint_code: &str,
    kind: &BlueprintKind,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    if *kind != BlueprintKind::Record {
        return Ok(());
    }
    if let Some(attribute) = attributes.iter().find(|attribute| {
        attribute.hierarchy.is_some()
            && !attribute.target_blueprints.is_empty()
            && !attribute
                .target_blueprints
                .iter()
                .any(|target| target == blueprint_code)
    }) {
        return Err(BlueprintError::InvalidRelationshipHierarchy {
            code: attribute.code.clone(),
            message: format!(
                "a hierarchy must be able to target its own blueprint '{blueprint_code}'"
            ),
        });
    }
    Ok(())
}

fn validate_record_schema_attributes(
    schema: &serde_json::Value,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    let Some(schema) = schema.as_object() else {
        return Ok(());
    };
    let attribute_codes: HashSet<_> = attributes
        .iter()
        .map(|attribute| attribute.code.as_str())
        .collect();
    let validate_attribute = |keyword: &'static str, attribute: &str| {
        if attribute_codes.contains(attribute) {
            Ok(())
        } else {
            Err(BlueprintError::RecordSchemaUnknownAttribute {
                keyword,
                attribute: attribute.to_owned(),
            })
        }
    };

    if let Some(required) = schema.get("required").and_then(serde_json::Value::as_array) {
        for attribute in required.iter().filter_map(serde_json::Value::as_str) {
            validate_attribute("required", attribute)?;
        }
    }
    if let Some(properties) = schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
    {
        for attribute in properties.keys() {
            validate_attribute("properties", attribute)?;
        }
    }
    if let Some(dependent_required) = schema
        .get("dependentRequired")
        .and_then(serde_json::Value::as_object)
    {
        for (attribute, dependencies) in dependent_required {
            validate_attribute("dependentRequired", attribute)?;
            for dependency in dependencies
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
            {
                validate_attribute("dependentRequired", dependency)?;
            }
        }
    }
    if let Some(dependent_schemas) = schema
        .get("dependentSchemas")
        .and_then(serde_json::Value::as_object)
    {
        for attribute in dependent_schemas.keys() {
            validate_attribute("dependentSchemas", attribute)?;
        }
    }
    Ok(())
}

pub fn raw_hash(source: &str) -> String {
    let hash = Sha256::digest(source.as_bytes());
    hex::encode(hash)
}

/// Digest of what a definition says rather than how it is written: comments,
/// key order, quoting and the formatting of embedded JSON schemas do not
/// change it. `None` when the source is not YAML.
pub fn canonical_definition_hash(source: &str) -> Option<String> {
    fn parsed_json(schema: Option<&mut serde_json::Value>) {
        if let Some(schema) = schema
            && let Some(parsed) = schema
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
        {
            *schema = parsed;
        }
    }
    let mut value: serde_json::Value = attricat_yaml::from_str(source).ok()?;
    parsed_json(value.get_mut("record_schema"));
    if let Some(attributes) = value
        .get_mut("attributes")
        .and_then(serde_json::Value::as_array_mut)
    {
        for attribute in attributes {
            parsed_json(attribute.get_mut("value_schema"));
        }
    }
    attricat_domain::canonical_json::canonical_json_sha256(&value).ok()
}

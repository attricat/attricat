//! `duplicate`: how a record blueprint's records are copied.

use std::collections::BTreeMap;

use attricat_domain::value_type::ValueType;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{BlueprintDefinition, BlueprintError, BlueprintKind, EffectiveAttribute};

/// How a record blueprint's records are copied by a duplicate. Its
/// `owned_records` attributes are always copied with it.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicatePolicy {
    /// Values a copy starts with instead of the source's, by attribute
    /// code, such as `status: draft`. Each replaces the default-context
    /// value; the attribute's values in other contexts are not copied. They
    /// apply to every copy of the blueprint's records, including copies made
    /// because the record is part of a duplicated record. Scalar attributes
    /// only; not generated values, balances, values a movement sets or
    /// unique key attributes. A status value must be allowed on a new
    /// record.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, serde_json::Value>,
}

/// Checks `duplicate` against the effective attributes. The value's type and
/// schema are checked when the blueprint is saved, like a `default_value`.
pub(crate) fn validate_duplicate_policy(
    definition: &BlueprintDefinition,
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    let Some(policy) = &definition.duplicate else {
        return Ok(());
    };
    let invalid = |message: String| Err(BlueprintError::InvalidDuplicatePolicy(message));
    if definition.kind != BlueprintKind::Record {
        return invalid("only record blueprints can declare duplicate".into());
    }
    for (code, value) in &policy.values {
        let Some(attribute) = attributes.iter().find(|attribute| attribute.code == *code) else {
            return invalid(format!("values names unknown attribute '{code}'"));
        };
        let reason = if matches!(
            attribute.value_type,
            ValueType::Relationship | ValueType::File | ValueType::OwnedRecords
        ) {
            Some("is not a scalar attribute")
        } else if attribute.generated.is_some() || attribute.balance.is_some() {
            Some("is a generated value or a balance")
        } else if definition
            .unique_keys
            .iter()
            .any(|key| key.attributes.contains(code))
        {
            Some("is part of a unique key, which every copy would share")
        } else if definition
            .movements
            .iter()
            .any(|movement| movement.result.as_deref() == Some(code.as_str()))
        {
            Some("is set by a movement")
        } else {
            None
        };
        if let Some(reason) = reason {
            return invalid(format!("values: attribute '{code}' {reason}"));
        }
        // A copy starts with it as a new record starts with its default, so
        // a status graph must allow it initially.
        if let Some(schema) = &attribute.value_schema {
            attricat_validation::status::validate_status_transition(
                schema,
                &serde_json::Value::Null,
                value,
            )
            .map_err(|message| {
                BlueprintError::InvalidDuplicatePolicy(format!("values.{code}: {message}"))
            })?;
        }
    }
    Ok(())
}

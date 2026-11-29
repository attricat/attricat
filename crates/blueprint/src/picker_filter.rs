//! `picker_filter` on a relationship attribute: conditions on the target
//! records that the web app's record picker applies, such as stock above
//! zero. They shape what the picker offers; the server does not check saved
//! links against them.

use attricat_validation::saved_search::{
    FILTER_OPERATORS, MAX_FILTERS, filter_condition_shape_valid,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{BlueprintError, EffectiveAttribute};

/// One condition of a `picker_filter`, written like a record search filter.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PickerFilter {
    /// Attribute of the target blueprint.
    #[schemars(regex(pattern = attricat_validation::CODE_PATTERN))]
    pub field: String,
    /// Comparison, as in record search filters.
    #[schemars(extend("enum" = FILTER_OPERATORS))]
    pub operator: String,
    /// Value compared with, of the field's type; a boolean for `is_set`.
    pub value: serde_json::Value,
}

/// Checks the conditions without the target blueprint: a relationship with
/// exactly one target blueprint, at most [`MAX_FILTERS`] conditions, each on
/// an attribute code with a known operator and a scalar value. Publication
/// checks the fields and values against the target.
pub(crate) fn validate_picker_filters(
    attributes: &[EffectiveAttribute],
) -> Result<(), BlueprintError> {
    for attribute in attributes {
        if attribute.picker_filter.is_empty() {
            continue;
        }
        let invalid = |message: String| BlueprintError::InvalidPickerFilter {
            code: attribute.code.clone(),
            message,
        };
        if attribute.value_type != attricat_domain::value_type::ValueType::Relationship
            || attribute.target_blueprints.len() != 1
        {
            return Err(invalid(
                "only a relationship with exactly one target blueprint can filter its picker"
                    .into(),
            ));
        }
        if attribute.picker_filter.len() > MAX_FILTERS {
            return Err(invalid(format!("at most {MAX_FILTERS} conditions")));
        }
        for condition in &attribute.picker_filter {
            if !attricat_validation::is_valid_code(&condition.field) {
                return Err(invalid(format!(
                    "field '{}' is not an attribute code",
                    condition.field
                )));
            }
            if !filter_condition_shape_valid(&condition.operator, &condition.value) {
                return Err(invalid(format!(
                    "condition on '{}' needs one of the operators {} and a scalar value (a boolean for is_set)",
                    condition.field,
                    FILTER_OPERATORS.join(", ")
                )));
            }
        }
    }
    Ok(())
}

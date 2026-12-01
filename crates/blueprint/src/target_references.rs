//! Checks of a relationship's `picker_filter` and `target_scope` against the
//! target blueprint's attributes. Publication, solution-pack planning and the
//! warnings a target's new revision raises all apply these, so they agree on
//! what a valid reference is and say so in the same words.

use attricat_domain::{
    attribute_options::{Cardinality, ContextEditable},
    value_type::ValueType,
};
use attricat_validation::saved_search::{FilterConditionError, filter_condition_value};

use crate::{CompiledBlueprint, EffectiveAttribute, OwnedRecords, PickerFilter, TargetScope};

/// What a check needs to know of one attribute of the target blueprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetAttributeShape {
    pub value_type: ValueType,
    pub cardinality: Option<Cardinality>,
}

impl From<&EffectiveAttribute> for TargetAttributeShape {
    fn from(attribute: &EffectiveAttribute) -> Self {
        Self {
            value_type: attribute.value_type,
            cardinality: attribute.cardinality,
        }
    }
}

/// The blueprint a `picker_filter` is checked against: the relationship's
/// only target, which the compiler requires.
pub fn picker_filter_target(attribute: &EffectiveAttribute) -> Option<&str> {
    attribute.target_blueprints.first().map(String::as_str)
}

/// The blueprint a `target_scope` is checked against.
pub fn target_scope_target(attribute: &EffectiveAttribute) -> Option<&str> {
    attribute.target_blueprint.as_deref()
}

/// Why `conditions` on relationship `attribute_code` do not fit
/// `target_code`, whose attributes `target` looks up by code: a field the
/// target lacks, or an operator or value that does not suit its type.
pub fn picker_filter_problem(
    attribute_code: &str,
    conditions: &[PickerFilter],
    target_code: &str,
    target: impl Fn(&str) -> Option<TargetAttributeShape>,
) -> Option<String> {
    conditions.iter().find_map(|condition| {
        let problem = match target(&condition.field) {
            None => format!(
                "'{}' is not an attribute of '{target_code}'",
                condition.field
            ),
            Some(shape) => {
                let value_type = shape.value_type;
                match filter_condition_value(value_type, &condition.operator, &condition.value) {
                    Ok(_) => return None,
                    Err(FilterConditionError::Operator) => format!(
                        "operator '{}' does not apply to {value_type} attribute '{}'",
                        condition.operator, condition.field
                    ),
                    Err(FilterConditionError::Value) => {
                        format!("value of '{}' is not a valid {value_type}", condition.field)
                    }
                }
            }
        };
        Some(format!(
            "relationship attribute '{attribute_code}' has an invalid picker_filter: {problem}"
        ))
    })
}

/// Why `scope` on relationship `attribute_code` does not fit `target_code`:
/// the scope's attribute is not a single-target relationship of the target.
pub fn target_scope_problem(
    attribute_code: &str,
    scope: &TargetScope,
    target_code: &str,
    target: impl Fn(&str) -> Option<TargetAttributeShape>,
) -> Option<String> {
    let single_relationship = target(&scope.attribute).is_some_and(|shape| {
        shape.value_type == ValueType::Relationship && shape.cardinality == Some(Cardinality::One)
    });
    (!single_relationship).then(|| {
        format!(
            "relationship attribute '{attribute_code}' has an invalid target_scope: '{}' is not a relationship of '{target_code}' with cardinality: one",
            scope.attribute
        )
    })
}

/// What an `owned_records` attribute needs to know of its `back_link` on
/// the owned blueprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackLinkShape {
    pub value_type: ValueType,
    pub cardinality: Option<Cardinality>,
    pub context_editable: ContextEditable,
    /// The blueprints it declares as targets; empty for any blueprint.
    pub target_codes: Vec<String>,
    /// Listed in the owned blueprint's `record_schema.required`.
    pub required: bool,
    /// Set by one of the owned blueprint's movements, not by clients.
    pub movement_managed: bool,
}

impl BackLinkShape {
    /// The shape of attribute `code` of a compiled revision, if it has one.
    pub fn of(blueprint: &CompiledBlueprint, code: &str) -> Option<Self> {
        let attribute = blueprint
            .attributes
            .iter()
            .find(|attribute| attribute.code == code)?;
        Some(Self {
            value_type: attribute.value_type,
            cardinality: attribute.cardinality,
            context_editable: attribute.context_editable,
            target_codes: match &attribute.target_blueprint {
                Some(target) => vec![target.clone()],
                None => attribute.target_blueprints.clone(),
            },
            required: blueprint
                .record_schema
                .as_ref()
                .and_then(|schema| schema.get("required"))
                .and_then(serde_json::Value::as_array)
                .is_some_and(|required| required.iter().any(|value| value.as_str() == Some(code))),
            movement_managed: blueprint
                .movements
                .iter()
                .any(|movement| movement.target.relationship == code && !movement.target.editable),
        })
    }
}

/// Why `back_link`, the shape of the owned blueprint's attribute that
/// `owned` names, cannot make its records part of records of `owner_code`:
/// it must be a single-target relationship to the owner that only the
/// default context holds, required on every record, and not set by a
/// movement, so each owned record has exactly one owner.
pub fn back_link_problem(
    attribute_code: &str,
    owned: &OwnedRecords,
    owner_code: &str,
    back_link: Option<&BackLinkShape>,
) -> Option<String> {
    let problem = match back_link {
        None => format!(
            "'{}' is not an attribute of '{}'",
            owned.back_link, owned.blueprint
        ),
        Some(shape) if shape.value_type != ValueType::Relationship => {
            format!(
                "'{}' of '{}' is not a relationship",
                owned.back_link, owned.blueprint
            )
        }
        Some(shape) if !shape.target_codes.iter().any(|code| code == owner_code) => format!(
            "relationship '{}' of '{}' must target '{owner_code}'",
            owned.back_link, owned.blueprint
        ),
        Some(shape) if shape.cardinality != Some(Cardinality::One) => format!(
            "relationship '{}' of '{}' must have cardinality: one",
            owned.back_link, owned.blueprint
        ),
        Some(shape) if shape.context_editable != ContextEditable::Default => format!(
            "relationship '{}' of '{}' must have context_editable: default",
            owned.back_link, owned.blueprint
        ),
        Some(shape) if !shape.required => format!(
            "relationship '{}' must be listed in the record_schema.required of '{}'",
            owned.back_link, owned.blueprint
        ),
        Some(shape) if shape.movement_managed => format!(
            "relationship '{}' of '{}' is set by a movement",
            owned.back_link, owned.blueprint
        ),
        Some(_) => return None,
    };
    Some(format!(
        "owned_records attribute '{attribute_code}' has an invalid back_link: {problem}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn product(code: &str) -> Option<TargetAttributeShape> {
        match code {
            "stock" => Some(TargetAttributeShape {
                value_type: ValueType::Integer,
                cardinality: None,
            }),
            "warehouse" => Some(TargetAttributeShape {
                value_type: ValueType::Relationship,
                cardinality: Some(Cardinality::One),
            }),
            _ => None,
        }
    }

    fn condition(field: &str, operator: &str, value: serde_json::Value) -> PickerFilter {
        PickerFilter {
            field: field.into(),
            operator: operator.into(),
            value,
        }
    }

    #[test]
    fn picker_filters_name_target_attributes_with_fitting_operators_and_values() {
        assert_eq!(
            picker_filter_problem(
                "product",
                &[condition("stock", "gt", json!(0))],
                "product",
                product
            ),
            None
        );
        assert_eq!(
            picker_filter_problem(
                "product",
                &[condition("stok", "gt", json!(0))],
                "product",
                product
            )
            .as_deref(),
            Some(
                "relationship attribute 'product' has an invalid picker_filter: 'stok' is not an attribute of 'product'"
            )
        );
        assert!(
            picker_filter_problem(
                "product",
                &[condition("stock", "gt", json!("x"))],
                "product",
                product
            )
            .is_some_and(|problem| problem.contains("is not a valid integer"))
        );
    }

    #[test]
    fn target_scopes_name_single_target_relationships() {
        let scope = |attribute: &str| TargetScope {
            attribute: attribute.into(),
            equals: "warehouse".into(),
        };
        assert_eq!(
            target_scope_problem("location", &scope("warehouse"), "product", product),
            None
        );
        assert_eq!(
            target_scope_problem("location", &scope("stock"), "product", product).as_deref(),
            Some(
                "relationship attribute 'location' has an invalid target_scope: 'stock' is not a relationship of 'product' with cardinality: one"
            )
        );
    }
}

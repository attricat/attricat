//! Labels that name values of linked records, and conditions on the targets a
//! relationship picker offers.

use attricat_blueprint::{BlueprintError, PickerFilter, ViewDefinition, compile, parse};

/// A stock item labelled by `fields`, with `extra` attribute options on its
/// product link.
fn stock_item(fields: &str, extra: &str) -> String {
    format!(
        r#"
format_version: 1
code: stock_item
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: {fields}
attributes:
  - code: number
    value_type: string
  - code: quantity
    value_type: number
  - code: product
    value_type: relationship
    target_blueprint: product
    cardinality: one
{extra}"#
    )
}

fn compiled(source: &str) -> Result<attricat_blueprint::CompiledBlueprint, BlueprintError> {
    compile(parse(source)?, &[], source)
}

#[test]
fn labels_may_name_values_of_linked_records() {
    let compiled = compiled(&stock_item("[number, product.name, product.code]", "")).unwrap();
    let Some(ViewDefinition::DropdownOption { fields, .. }) = compiled.views.get("dropdown_option")
    else {
        panic!("a dropdown_option view");
    };
    assert_eq!(fields, &["number", "product.name", "product.code"]);
    // Three hops and a leaf; later hops are checked when the blueprint is saved.
    compiled_ok(&stock_item("[product.family.group.name]", ""));
}

fn compiled_ok(source: &str) {
    compiled(source).unwrap();
}

#[test]
fn label_paths_start_with_a_single_valued_relationship() {
    for fields in [
        "[number.name]",
        "[product.a.b.c.name]",
        "[product.]",
        "['product.name!']",
    ] {
        assert!(
            matches!(
                compiled(&stock_item(fields, "")),
                Err(BlueprintError::InvalidDropdownOptionPath(_))
            ),
            "{fields}"
        );
    }
    assert!(matches!(
        compiled(&stock_item("[supplier.name]", "")),
        Err(BlueprintError::UnknownViewField { .. })
    ));
    let many = stock_item("[product.name]", "").replace(
        "    target_blueprint: product\n    cardinality: one\n",
        "    target_blueprint: product\n    cardinality: many\n",
    );
    assert!(matches!(
        compiled(&many),
        Err(BlueprintError::InvalidDropdownOptionPath(_))
    ));
}

#[test]
fn picker_filters_are_search_conditions_on_one_target_blueprint() {
    let source = stock_item(
        "[number]",
        "    picker_filter:\n      - {field: weight, operator: gt, value: 0}\n      - {field: active, operator: eq, value: true}\n",
    );
    let blueprint = compiled(&source).unwrap();
    let product = blueprint
        .attributes
        .iter()
        .find(|attribute| attribute.code == "product")
        .unwrap();
    assert_eq!(
        product.picker_filter,
        [
            PickerFilter {
                field: "weight".into(),
                operator: "gt".into(),
                value: serde_json::json!(0),
            },
            PickerFilter {
                field: "active".into(),
                operator: "eq".into(),
                value: serde_json::json!(true),
            },
        ]
    );

    let message = |extra: &str, source: Option<String>| {
        let source = source.unwrap_or_else(|| stock_item("[number]", extra));
        match compiled(&source) {
            Err(BlueprintError::InvalidPickerFilter { message, .. }) => message,
            other => panic!("expected an invalid picker filter for {extra}, got {other:?}"),
        }
    };
    assert!(
        message(
            "    picker_filter: [{field: weight, operator: near, value: 1}]\n",
            None
        )
        .contains("needs one of the operators")
    );
    assert!(
        message(
            "    picker_filter: [{field: weight, operator: is_set, value: 1}]\n",
            None
        )
        .contains("a boolean for is_set")
    );
    assert!(
        message(
            "    picker_filter: [{field: 'a b', operator: eq, value: 1}]\n",
            None
        )
        .contains("not an attribute code")
    );
    let several = stock_item(
        "[number]",
        "    picker_filter: [{field: weight, operator: gt, value: 0}]\n",
    )
    .replace(
        "    target_blueprint: product\n",
        "    target_blueprints: [product, service]\n",
    );
    assert!(message("", Some(several)).contains("exactly one target blueprint"));
    let scalar = stock_item("[number]", "").replace(
        "  - code: quantity\n    value_type: number\n",
        "  - code: quantity\n    value_type: number\n    picker_filter: [{field: weight, operator: gt, value: 0}]\n",
    );
    assert!(message("", Some(scalar)).contains("only relationship attributes"));
    // A condition is an object of exactly field, operator and value.
    assert!(
        compiled(&stock_item(
            "[number]",
            "    picker_filter: [{field: weight, operator: gt, value: 0, extra: 1}]\n"
        ))
        .is_err()
    );
}

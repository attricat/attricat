use attricat_blueprint::{
    BackLinkShape, BlueprintError, CompiledBlueprint, OwnedRecords, back_link_problem, compile,
    parse,
};
use attricat_domain::value_type::ValueType;

/// An order with `lines` appended to its attributes and `extra` appended
/// after them (for views, movements or a record schema).
fn order(lines: &str, extra: &str) -> String {
    format!(
        r#"
format_version: 1
code: order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
{lines}
{extra}
"#
    )
}

const LINES: &str = "  - code: lines
    value_type: owned_records
    blueprint: order_line
    back_link: order";

/// An order line whose `order` relationship is shaped by `order` and
/// whose `record_schema.required` is `required`.
fn order_line(order: &str, required: &str) -> String {
    format!(
        r#"
format_version: 1
code: order_line
name: Order line
kind: record
record_schema: '{{"type": "object", "required": {required}}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
attributes:
  - code: note
    value_type: string
  - code: order
    value_type: relationship
{order}
"#
    )
}

const ORDER_LINK: &str = "    target_blueprint: order
    cardinality: one
    context_editable: default";

fn compile_source(source: &str) -> Result<CompiledBlueprint, BlueprintError> {
    compile(parse(source)?, &[], source)
}

fn owned_rejection(source: &str) -> String {
    match compile_source(source) {
        Err(BlueprintError::InvalidOwnedRecords { message, .. }) => message,
        other => panic!("expected invalid owned_records, got {other:?}"),
    }
}

#[test]
fn compiles_an_owned_records_attribute() {
    let compiled = compile_source(&order(LINES, "")).unwrap();
    let lines = compiled
        .attributes
        .iter()
        .find(|attribute| attribute.code == "lines")
        .unwrap();
    assert_eq!(lines.value_type, ValueType::OwnedRecords);
    assert_eq!(
        lines.owned_records,
        Some(OwnedRecords {
            blueprint: "order_line".into(),
            back_link: "order".into(),
        })
    );
    // It holds no value, so clients never edit it.
    assert!(lines.readonly);
}

#[test]
fn requires_blueprint_and_back_link() {
    let message = owned_rejection(&order(
        "  - code: lines\n    value_type: owned_records\n    blueprint: order_line",
        "",
    ));
    assert!(
        message.contains("requires blueprint and back_link"),
        "{message}"
    );
}

#[test]
fn only_owned_records_declares_blueprint_and_back_link() {
    let message = owned_rejection(&order(
        "  - code: lines\n    value_type: string\n    back_link: order",
        "",
    ));
    assert!(message.contains("only owned_records"), "{message}");
}

#[test]
fn takes_no_value_options() {
    for option in [
        "default_value: x",
        "readonly: true",
        "lock_when_referenced: true",
        "cardinality: many",
    ] {
        let message = owned_rejection(&order(&format!("{LINES}\n    {option}"), ""));
        assert!(message.contains("holds no value"), "{option}: {message}");
    }
}

#[test]
fn mixins_cannot_own_records() {
    let source = format!(
        r#"
format_version: 1
code: lined
name: Lined
kind: mixin
attributes:
{LINES}
"#
    );
    let message = owned_rejection(&source);
    assert!(message.contains("record blueprints"), "{message}");
}

#[test]
fn a_blueprint_cannot_own_its_own_records_or_one_blueprint_twice() {
    let message = owned_rejection(&order(
        "  - code: parts\n    value_type: owned_records\n    blueprint: order\n    back_link: parent",
        "",
    ));
    assert!(message.contains("its own blueprint"), "{message}");

    let message = owned_rejection(&order(
        &format!(
            "{LINES}\n  - code: more_lines\n    value_type: owned_records\n    blueprint: order_line\n    back_link: order"
        ),
        "",
    ));
    assert!(message.contains("already owns"), "{message}");
}

#[test]
fn the_record_schema_cannot_require_owned_records() {
    let message = owned_rejection(&order(
        LINES,
        r#"record_schema: '{"type": "object", "required": ["lines"]}'"#,
    ));
    assert!(message.contains("record schema"), "{message}");
}

#[test]
fn owned_records_show_only_in_the_detail_view() {
    let with_view = |view: &str| order(LINES, "").replace("views:\n", &format!("views:\n{view}"));
    compile_source(&with_view(
        "  detail:\n    type: stack\n    children:\n      - type: field\n        field: lines\n",
    ))
    .unwrap();
    assert!(matches!(
        compile_source(&with_view(
            "  table:\n    type: table\n    columns:\n      - field: lines\n"
        )),
        Err(BlueprintError::OwnedRecordsOutsideDetail { .. })
    ));
}

#[test]
fn checks_the_back_link_on_the_owned_blueprint() {
    let owned = OwnedRecords {
        blueprint: "order_line".into(),
        back_link: "order".into(),
    };
    let problem = |order_link: &str, required: &str| {
        let line = compile_source(&order_line(order_link, required)).unwrap();
        back_link_problem(
            "lines",
            &owned,
            "order",
            BackLinkShape::of(&line, "order").as_ref(),
        )
    };
    assert_eq!(problem(ORDER_LINK, r#"["order"]"#), None);
    for (order_link, required, expected) in [
        (ORDER_LINK, "[]", "record_schema.required"),
        (
            "    target_blueprint: order\n    context_editable: default",
            r#"["order"]"#,
            "cardinality: one",
        ),
        (
            "    target_blueprint: order\n    cardinality: one",
            r#"["order"]"#,
            "context_editable: default",
        ),
        (
            "    target_blueprint: customer\n    cardinality: one\n    context_editable: default",
            r#"["order"]"#,
            "must target 'order'",
        ),
    ] {
        let message = problem(order_link, required).unwrap();
        assert!(message.contains(expected), "{expected}: {message}");
    }
    let line = compile_source(&order_line(ORDER_LINK, r#"["order"]"#)).unwrap();
    let missing = OwnedRecords {
        back_link: "parent".into(),
        ..owned.clone()
    };
    let message = back_link_problem(
        "lines",
        &missing,
        "order",
        BackLinkShape::of(&line, "parent").as_ref(),
    )
    .unwrap();
    assert!(
        message.contains("'parent' is not an attribute"),
        "{message}"
    );
}

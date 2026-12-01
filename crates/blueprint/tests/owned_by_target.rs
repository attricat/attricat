use attricat_blueprint::{BlueprintError, ResolvedInclude, compile, parse};

/// An order line, part of its order through `order`, with `extra` appended
/// to its attributes and `required` as its `record_schema.required`.
fn order_line(required: &str, extra: &str) -> String {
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
{extra}
"#
    )
}

const OWNED_ORDER: &str = "  - code: order
    value_type: relationship
    target_blueprint: order
    cardinality: one
    context_editable: default
    owned_by_target: true";

fn compile_source(source: &str) -> Result<attricat_blueprint::CompiledBlueprint, BlueprintError> {
    compile(parse(source)?, &[], source)
}

fn rejection(required: &str, extra: &str) -> String {
    match compile_source(&order_line(required, extra)) {
        Err(BlueprintError::InvalidOwnedByTarget { message, .. }) => message,
        other => panic!("expected an invalid owned_by_target, got {other:?}"),
    }
}

#[test]
fn compiles_a_required_single_default_context_relationship() {
    let compiled = compile_source(&order_line(r#"["order"]"#, OWNED_ORDER)).unwrap();
    let order = compiled
        .attributes
        .iter()
        .find(|attribute| attribute.code == "order")
        .unwrap();
    assert!(order.owned_by_target);
    assert!(
        compiled
            .attributes
            .iter()
            .filter(|attribute| attribute.code != "order")
            .all(|attribute| !attribute.owned_by_target)
    );
}

#[test]
fn allows_several_target_blueprints() {
    let extra = OWNED_ORDER.replace(
        "target_blueprint: order",
        "target_blueprints: [order, quote]",
    );
    assert!(compile_source(&order_line(r#"["order"]"#, &extra)).is_ok());
}

#[test]
fn allows_a_blueprint_to_be_part_of_its_own_kind() {
    // Nested components of a bill of materials: ownership is bounded when a
    // duplicate copies it, not rejected here.
    let extra = OWNED_ORDER.replace("target_blueprint: order", "target_blueprint: order_line");
    assert!(compile_source(&order_line(r#"["order"]"#, &extra)).is_ok());
}

#[test]
fn rejects_non_relationship_attributes() {
    let message = rejection(
        r#"["number"]"#,
        "  - code: number\n    value_type: string\n    owned_by_target: true",
    );
    assert!(message.contains("only relationship"), "{message}");
}

#[test]
fn rejects_many_valued_relationships() {
    let message = rejection(
        r#"["order"]"#,
        &OWNED_ORDER.replace("cardinality: one", "cardinality: many"),
    );
    assert!(message.contains("cardinality: one"), "{message}");
    let message = rejection(
        r#"["order"]"#,
        &OWNED_ORDER.replace("    cardinality: one\n", ""),
    );
    assert!(message.contains("cardinality: one"), "{message}");
}

#[test]
fn rejects_relationships_editable_in_every_context() {
    let message = rejection(
        r#"["order"]"#,
        &OWNED_ORDER.replace("context_editable: default", "context_editable: all"),
    );
    assert!(message.contains("context_editable: default"), "{message}");
}

#[test]
fn rejects_an_optional_owner() {
    let message = rejection(r#"["note"]"#, OWNED_ORDER);
    assert!(message.contains("record_schema.required"), "{message}");
    let source = order_line("[]", OWNED_ORDER).replace(
        "record_schema: '{\"type\": \"object\", \"required\": []}'\n",
        "",
    );
    assert!(matches!(
        compile_source(&source),
        Err(BlueprintError::InvalidOwnedByTarget { .. })
    ));
}

#[test]
fn rejects_a_second_owning_attribute() {
    let second = OWNED_ORDER
        .replace("code: order", "code: quote")
        .replace("target_blueprint: order", "target_blueprint: quote");
    let message = rejection(r#"["order", "quote"]"#, &format!("{OWNED_ORDER}\n{second}"));
    assert!(message.contains("only one"), "{message}");
}

#[test]
fn rejects_a_relationship_a_movement_manages() {
    let source = format!(
        r#"
format_version: 1
code: receipt_line
name: Receipt line
kind: record
record_schema: '{{"type": "object", "required": ["stock", "quantity"]}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
movements:
  - code: receive
    direction: in
    quantity: quantity
    target:
      relationship: stock
      blueprint: stock_item
      balance: on_hand
      key: item
      values: {{item: item}}
attributes:
  - code: item
    value_type: string
  - code: quantity
    value_type: number
{}
"#,
        OWNED_ORDER
            .replace("code: order", "code: stock")
            .replace("target_blueprint: order", "target_blueprint: stock_item")
    );
    match compile_source(&source) {
        Err(BlueprintError::InvalidOwnedByTarget { message, .. }) => {
            assert!(message.contains("movement"), "{message}")
        }
        other => panic!("expected an invalid owned_by_target, got {other:?}"),
    }
}

#[test]
fn selections_cannot_declare_ownership_but_carry_the_mixins() {
    let mixin_source = r#"
format_version: 1
code: document_line
name: Document line
kind: mixin
attributes:
  - code: document
    value_type: relationship
    target_blueprint: document
    cardinality: one
    context_editable: default
    owned_by_target: true
"#;
    let mixin = compile_source(mixin_source).unwrap();
    assert!(mixin.attributes[0].owned_by_target);
    let consumer = |required: &str, selection: &str| {
        format!(
            r#"
format_version: 1
code: invoice_line
name: Invoice line
kind: record
includes:
  - alias: line
    code: document_line
    version: 1
record_schema: '{{"type": "object", "required": {required}}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
attributes:
  - code: document
    from: line.document
{selection}
  - code: note
    value_type: string
"#
        )
    };
    let includes = [ResolvedInclude {
        alias: "line".to_owned(),
        code: "document_line".to_owned(),
        version: 1,
        attributes: mixin.attributes.clone(),
    }];
    let source = consumer(r#"["document"]"#, "");
    let compiled = compile(parse(&source).unwrap(), &includes, &source).unwrap();
    assert!(compiled.attributes[0].owned_by_target);
    // The record blueprint must still require the selected owner.
    let source = consumer("[]", "");
    assert!(matches!(
        compile(parse(&source).unwrap(), &includes, &source),
        Err(BlueprintError::InvalidOwnedByTarget { .. })
    ));
    // A selection cannot make an included relationship owning.
    let source = consumer(r#"["document"]"#, "    owned_by_target: true");
    assert!(matches!(
        parse(&source),
        Err(BlueprintError::InvalidAttributeDeclaration(_))
    ));
}

use attricat_blueprint::{BlueprintError, compile, parse};

const STATUS: &str = r#"{"type":"string","enum":["draft","posted"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"posted","label":"Posted"}],"transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"posted"}]}}"#;

/// An order with `duplicate` (YAML, possibly empty) and `kind`.
fn order(kind: &str, duplicate: &str) -> String {
    format!(
        r#"
format_version: 1
code: order
name: Order
kind: {kind}
{duplicate}
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
unique_keys:
  - code: number
    attributes: [number]
attributes:
  - code: title
    value_type: string
  - code: number
    value_type: string
  - code: sequence
    value_type: integer
    generated: {{start: 1}}
  - code: customer
    value_type: relationship
    cardinality: one
  - code: status
    value_type: string
    value_schema: '{STATUS}'
"#
    )
}

fn compile_order(
    kind: &str,
    duplicate: &str,
) -> Result<attricat_blueprint::CompiledBlueprint, BlueprintError> {
    let source = order(kind, duplicate);
    compile(parse(&source)?, &[], &source)
}

fn rejection(duplicate: &str) -> String {
    match compile_order("record", duplicate) {
        Err(BlueprintError::InvalidDuplicatePolicy(message)) => message,
        other => panic!("expected an invalid duplicate, got {other:?}"),
    }
}

#[test]
fn records_cannot_be_duplicated_without_a_policy() {
    assert_eq!(compile_order("record", "").unwrap().duplicate, None);
    let plain = compile_order("record", "duplicate: {}").unwrap();
    let policy = plain.duplicate.unwrap();
    assert!(policy.values.is_empty());
}

#[test]
fn compiles_values() {
    let compiled = compile_order(
        "record",
        "duplicate:\n  values: {status: draft, title: Copy}",
    )
    .unwrap();
    let policy = compiled.duplicate.unwrap();
    assert_eq!(policy.values["status"], "draft");
    assert_eq!(policy.values["title"], "Copy");
}

#[test]
fn owned_depth_is_gone() {
    // Owned records are always copied, so a depth is an unknown field.
    assert!(compile_order("record", "duplicate:\n  owned_depth: 1").is_err());
}

#[test]
fn a_status_value_must_be_allowed_on_a_new_record() {
    let message = rejection("duplicate:\n  values: {status: posted}");
    assert!(message.contains("values.status"), "{message}");
}

#[test]
fn rejects_values_a_copy_cannot_start_with() {
    for (code, value, expected) in [
        ("missing", "x", "unknown attribute"),
        ("customer", "x", "not a scalar"),
        ("sequence", "1", "generated"),
        ("number", "x", "unique key"),
    ] {
        let message = rejection(&format!("duplicate:\n  values: {{{code}: {value}}}"));
        assert!(message.contains(expected), "{code}: {message}");
    }
}

#[test]
fn only_record_blueprints_declare_it() {
    let source = order("mixin", "duplicate: {}").replace(
        "unique_keys:\n  - code: number\n    attributes: [number]\n",
        "",
    );
    let source = source.replace(
        "views:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n",
        "",
    );
    let source = source.replace("    generated: {start: 1}\n", "");
    let result = parse(&source).and_then(|definition| compile(definition, &[], &source));
    assert!(
        matches!(result, Err(BlueprintError::InvalidDuplicatePolicy(_))),
        "{result:?}"
    );
}

#[test]
fn rejects_unknown_keys() {
    assert!(parse(&order("record", "duplicate:\n  enabled: false")).is_err());
}

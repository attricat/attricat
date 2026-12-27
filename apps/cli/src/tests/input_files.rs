//! Converting value, relationship, context and JSON inputs to API shapes.

use super::*;

#[test]
fn converts_value_file_to_api_shape() {
    let source = r#"
values:
  - kind: scalar
    attribute_id: '00000000-0000-0000-0000-000000000001'
    value: Blue shirt
"#;
    let input: ValueFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        values_body(input, None).unwrap(),
        json!({
            "values": [{
                "kind": "scalar",
                "attribute_id": "00000000-0000-0000-0000-000000000001",
                "context_id": null,
                "value": "Blue shirt"
            }]
        })
    );
}

#[test]
fn converts_attribute_code_to_api_shape() {
    let source = r#"
values:
  - kind: relationship
    attribute_code: related_products
    target_record_id: '00000000-0000-0000-0000-000000000002'
"#;
    let input: ValueFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        values_body(input, None).unwrap(),
        json!({
            "values": [{
                "kind": "relationship",
                "attribute_code": "related_products",
                "context_id": null,
                "target_record_id": "00000000-0000-0000-0000-000000000002"
            }]
        })
    );
}

#[test]
fn keeps_unquoted_yaml_temporal_values_as_iso_strings() {
    let input: ValueFile = attricat_yaml::from_str(
        r#"
values:
  - kind: scalar
    attribute_code: available_on
    value: 2026-08-12
  - kind: scalar
    attribute_code: released_at
    value: 2026-08-12T14:30:00Z
"#,
    )
    .unwrap();
    assert_eq!(
        values_body(input, None).unwrap()["values"],
        json!([
            { "kind": "scalar", "attribute_code": "available_on", "context_id": null, "value": "2026-08-12" },
            { "kind": "scalar", "attribute_code": "released_at", "context_id": null, "value": "2026-08-12T14:30:00Z" }
        ])
    );
}

#[test]
fn converts_relationship_replacement_file_to_api_shape() {
    let source = r#"
relationships:
  - attribute_code: categories
    target_record_ids:
      - '00000000-0000-0000-0000-000000000002'
      - '00000000-0000-0000-0000-000000000003'
"#;
    let input: RelationshipFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        relationships_body(input, None).unwrap(),
        json!({
            "relationships": [{
                "attribute_code": "categories",
                "context_id": null,
                "target_record_ids": [
                    "00000000-0000-0000-0000-000000000002",
                    "00000000-0000-0000-0000-000000000003"
                ]
            }]
        })
    );
}

#[test]
fn combines_record_update_files_into_the_form_contract() {
    let values = tempfile::NamedTempFile::new().unwrap();
    fs::write(
        values.path(),
        "values:\n  - kind: scalar\n    attribute_code: title\n    value: Updated shirt\n",
    )
    .unwrap();
    let removals = tempfile::NamedTempFile::new().unwrap();
    fs::write(
        removals.path(),
        "remove_values:\n  - attribute_code: subtitle\n",
    )
    .unwrap();
    let context_id = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();

    assert_eq!(
        form_update_body(
            Some(&values.path().to_path_buf()),
            None,
            Some(&removals.path().to_path_buf()),
            Some(context_id),
        )
        .unwrap(),
        json!({
            "values": [{
                "kind": "scalar",
                "attribute_code": "title",
                "context_id": context_id,
                "value": "Updated shirt"
            }],
            "relationships": [],
            "remove_values": [{ "attribute_code": "subtitle", "context_id": context_id }]
        })
    );
}

#[test]
fn rejects_incompatible_value_fields_and_unknown_yaml_keys() {
    let relationship_with_value = r#"
values:
  - kind: relationship
    attribute_id: '00000000-0000-0000-0000-000000000001'
    target_record_id: '00000000-0000-0000-0000-000000000002'
    value: ignored before this validation
"#;
    let input: ValueFile = attricat_yaml::from_str(relationship_with_value).unwrap();
    assert!(matches!(values_body(input, None), Err(CliError::Input(_))));

    let conflicting_selectors = r#"
values:
  - kind: scalar
    attribute_id: '00000000-0000-0000-0000-000000000001'
    attribute_code: title
    value: Blue shirt
"#;
    let input: ValueFile = attricat_yaml::from_str(conflicting_selectors).unwrap();
    assert!(matches!(values_body(input, None), Err(CliError::Input(_))));
}

#[test]
fn json_input_errors_name_the_flag() {
    let error = json_object_input("[]", "--state").unwrap_err().to_string();
    assert_eq!(error, "--state must be a JSON object");
    let error = json_string_array_input("[1]", "--system-tags")
        .unwrap_err()
        .to_string();
    assert_eq!(error, "--system-tags must be a JSON array of strings");
}

#[test]
fn accepts_only_a_json_string_array_or_file_for_permissions() {
    assert_eq!(
        json_string_array_input("[\"records.read\"]", "--permissions").unwrap(),
        json!(["records.read"])
    );
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "[\"members.manage\"]").unwrap();
    assert_eq!(
        json_string_array_input(file.path().to_str().unwrap(), "--permissions").unwrap(),
        json!(["members.manage"])
    );
    assert!(json_string_array_input("not-json", "--permissions").is_err());
    assert!(
        json_string_array_input("{\"permission\": \"records.read\"}", "--permissions").is_err()
    );
    assert!(json_string_array_input("[\"records.read\", 1]", "--permissions").is_err());
}

#[test]
fn json_arguments_are_inline_json_of_any_length_or_a_file() {
    // Longer than a file name may be, which the file system reports
    // differently from a file that does not exist.
    let long = json!({ "description": "x".repeat(5_000) });
    for value in [json!({ "name": "Blue shirt" }), long] {
        assert_eq!(json_input(&value.to_string(), "--values").unwrap(), value);
    }

    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), r#"["a"]"#).unwrap();
    assert_eq!(
        json_input(file.path().to_str().unwrap(), "--values").unwrap(),
        json!(["a"])
    );
}

//! Extension requirements and configuration templates.

use super::*;

#[test]
fn configuration_templates_refer_to_the_packs_blueprints() {
    let template = br#"{"stock":{"$ref":"blueprints/product"},"lines":[{"$ref":"blueprints/category"}],"label":"x"}"#;
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_configuration_template(template))
        .unwrap();
    // Before a plan maps them, references read as the pack's own codes.
    let own = pack
        .configuration_template_with_pack_codes("extensions/shopify")
        .unwrap();
    let product = pack
        .blueprint("blueprints/product")
        .unwrap()
        .code()
        .to_owned();
    let category = pack
        .blueprint("blueprints/category")
        .unwrap()
        .code()
        .to_owned();
    assert_eq!(
        own,
        json!({"stock": product, "lines": [category], "label": "x"})
    );
    let mapped = resolve_configuration_template(
        pack.configuration_template("extensions/shopify").unwrap(),
        &|key| (key == "blueprints/product").then(|| "inv_product".to_owned()),
    );
    assert_eq!(
        mapped,
        json!({"stock": "inv_product", "lines": [{"$ref": "blueprints/category"}], "label": "x"})
    );

    for (template, message) in [
        (
            br#"{"stock":{"$ref":"blueprints/missing"}}"#.as_slice(),
            "not a blueprint of this pack",
        ),
        (
            br#"{"stock":{"$ref":"blueprints/product","x":1}}"#,
            "lone blueprint key",
        ),
        (br#"{"stock":{"$ref":7}}"#, "lone blueprint key"),
    ] {
        assert_invalid(&archive_with_configuration_template(template), message);
    }
}

#[test]
fn validates_bounded_non_secret_extension_configuration_templates() {
    const TEMPLATE: &[u8] = br#"{"endpoint":"https://example.test","features":{"sync":true}}"#;
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_configuration_template(TEMPLATE))
        .unwrap();
    assert_eq!(pack.manifest().extensions.len(), 1);
    assert_eq!(
        pack.configuration_template("extensions/shopify"),
        Some(&json!({"endpoint":"https://example.test","features":{"sync":true}}))
    );

    for template in [
        br#"[]"#.as_slice(),
        br#"{"api_token":"public-looking-but-forbidden"}"#,
        br#"{"nested":{"PASSWORD":"forbidden"}}"#,
        br#"{"unterminated":true"#,
    ] {
        assert!(
            ValidatedSolutionPack::from_tar_zst(&archive_with_configuration_template(template))
                .is_err()
        );
    }

    let exact_size = format!(
        "{{}}{}",
        " ".repeat(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_BYTES - 2)
    );
    ValidatedSolutionPack::from_tar_zst(&archive_with_configuration_template(
        exact_size.as_bytes(),
    ))
    .unwrap();
    assert_invalid(
        &archive_with_configuration_template(format!("{exact_size} ").as_bytes()),
        "size limit",
    );

    fn validate_value(value: &Value) -> Result<(), SolutionPackError> {
        let mut items = 0;
        validate_configuration_template_value(value, 1, &mut items, "extensions/test")
    }

    let mut maximum_depth = json!(true);
    for _ in 0..(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_DEPTH - 1) {
        maximum_depth = json!({"level": maximum_depth});
    }
    validate_value(&maximum_depth).unwrap();
    assert!(validate_value(&json!({"level": maximum_depth})).is_err());

    let maximum_items = Value::Object(
        (0..MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_ITEMS)
            .map(|index| (format!("field_{index}"), Value::Null))
            .collect(),
    );
    validate_value(&maximum_items).unwrap();
    let excessive_items = Value::Object(
        (0..=MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_ITEMS)
            .map(|index| (format!("field_{index}"), Value::Null))
            .collect(),
    );
    assert!(validate_value(&excessive_items).is_err());

    validate_value(&json!({
        "k".repeat(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_KEY_BYTES): true
    }))
    .unwrap();
    assert!(
        validate_value(&json!({
            "k".repeat(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_KEY_BYTES + 1): true
        }))
        .is_err()
    );
    validate_value(&json!({
        "value": "v".repeat(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_STRING_BYTES)
    }))
    .unwrap();
    assert!(
        validate_value(&json!({
            "value": "v".repeat(MAX_SOLUTION_PACK_CONFIGURATION_TEMPLATE_STRING_BYTES + 1)
        }))
        .is_err()
    );
}

#[test]
fn extension_requirement_evaluation_is_deterministic_and_does_not_require_enablement() {
    let requirement = SolutionPackExtensionRequirement {
        key: "extensions/shopify".into(),
        id: "acme.shopify".into(),
        version: ">=2.1.0 <3.0.0".into(),
        required: true,
        configuration_template: None,
    };
    let installed = InstalledExtensionSnapshot {
        installed_release_id: uuid::Uuid::nil(),
        version: "2.2.0".into(),
        state: ExtensionState::Disabled,
        configuration: json!({"endpoint":"https://example.test","unrelated_secret":"not exposed"}),
        policy_compatible: true,
        contributions: BTreeMap::new(),
        contribution_views: BTreeMap::new(),
        pending_install: false,
    };
    let template = json!({"endpoint":"https://example.test"});
    let satisfied = evaluate_extension_requirement(&requirement, Some(&template), Some(&installed));
    assert_eq!(satisfied.status, RequirementStatus::Satisfied);
    assert_eq!(satisfied.reason_code, "satisfied");

    let mismatch = evaluate_extension_requirement(
        &requirement,
        Some(&json!({"endpoint":"https://other.test"})),
        Some(&installed),
    );
    assert_eq!(mismatch.status, RequirementStatus::Blocked);
    assert_eq!(mismatch.reason_code, "configuration_mismatch");

    let incompatible = InstalledExtensionSnapshot {
        version: "3.0.0".into(),
        ..installed.clone()
    };
    let blocked = evaluate_extension_requirement(&requirement, None, Some(&incompatible));
    assert_eq!(blocked.status, RequirementStatus::Blocked);
    assert_eq!(blocked.reason_code, "incompatible_version");

    let mut optional = requirement.clone();
    optional.required = false;
    let missing = evaluate_extension_requirement(&optional, None, None);
    assert_eq!(missing.status, RequirementStatus::Skipped);
    assert_eq!(missing.reason_code, "missing");
    let incompatible = evaluate_extension_requirement(&optional, None, Some(&incompatible));
    assert_eq!(incompatible.status, RequirementStatus::Skipped);
    assert_eq!(incompatible.reason_code, "incompatible_version");
    let optional_mismatch = evaluate_extension_requirement(
        &optional,
        Some(&json!({"endpoint":"https://other.test"})),
        Some(&installed),
    );
    assert_eq!(optional_mismatch.status, RequirementStatus::Skipped);
    assert_eq!(optional_mismatch.reason_code, "configuration_mismatch");
    let optional_satisfied =
        evaluate_extension_requirement(&optional, Some(&template), Some(&installed));
    assert_eq!(optional_satisfied.status, RequirementStatus::Satisfied);

    let quarantined = InstalledExtensionSnapshot {
        state: ExtensionState::Quarantined,
        ..installed
    };
    let blocked = evaluate_extension_requirement(&requirement, None, Some(&quarantined));
    assert_eq!(blocked.reason_code, "quarantined");
    let skipped = evaluate_extension_requirement(&optional, None, Some(&quarantined));
    assert_eq!(skipped.status, RequirementStatus::Skipped);
    assert_eq!(skipped.reason_code, "quarantined");
}

#[test]
fn pending_official_release_is_planned_as_an_install_without_installed_state() {
    let requirement = SolutionPackExtensionRequirement {
        key: "extensions/shopify".into(),
        id: "acme.shopify".into(),
        version: "^2.1".into(),
        required: true,
        configuration_template: None,
    };
    let pending = InstalledExtensionSnapshot {
        installed_release_id: uuid::Uuid::from_u128(7),
        version: "2.3.0".into(),
        state: ExtensionState::Disabled,
        configuration: json!({}),
        policy_compatible: true,
        contributions: BTreeMap::new(),
        contribution_views: BTreeMap::new(),
        pending_install: true,
    };
    let planned = evaluate_extension_requirement(&requirement, None, Some(&pending));
    assert_eq!(planned.status, RequirementStatus::Install);
    assert_eq!(planned.reason_code, "install");
    assert_eq!(planned.installed_release_id, None);
    assert_eq!(planned.installed_version, None);
    assert_eq!(planned.installed_state, None);
    assert_eq!(planned.configuration_matches, None);

    let denied = InstalledExtensionSnapshot {
        policy_compatible: false,
        ..pending
    };
    let blocked = evaluate_extension_requirement(&requirement, None, Some(&denied));
    assert_eq!(blocked.status, RequirementStatus::Blocked);
    assert_eq!(blocked.reason_code, "policy_incompatible");
    assert_eq!(blocked.installed_release_id, None);
}

#[test]
fn configuration_matching_uses_recursive_object_containment_and_exact_arrays() {
    assert!(json_deep_contains(
        &json!({"nested":{"enabled":true,"extra":1},"list":[1,2],"extra":true}),
        &json!({"nested":{"enabled":true},"list":[1,2]})
    ));
    assert!(!json_deep_contains(
        &json!({"list":[1,2,3]}),
        &json!({"list":[1,2]})
    ));
    assert!(!json_deep_contains(
        &json!({"value":"1"}),
        &json!({"value":1})
    ));
}

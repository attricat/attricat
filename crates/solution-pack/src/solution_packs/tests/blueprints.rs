//! Blueprint content, linked create actions and portable includes.

use super::*;

#[test]
fn validates_blueprint_content_and_logical_reference_closure() {
    let mut files = valid_files();
    let invalid = br#"
format_version: 1
code: product
name: Product
kind: record
unknown: true
attributes:
  - code: name
    value_type: string
"#;
    files[0] = (files[0].0, invalid);
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(invalid));
    assert_invalid(
        &archive(&manifest, &files),
        "blueprint 'blueprints/product' is invalid",
    );

    let missing_target = CATEGORY_BLUEPRINT.replace_ascii(b"product", b"missing");
    let mut files = valid_files();
    files[1] = (files[1].0, &missing_target);
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&missing_target));
    assert_invalid(
        &archive(&manifest, &files),
        "undeclared relationship target",
    );
}

#[test]
fn rejects_blueprints_that_fail_ordinary_compiler_validation() {
    let missing_dropdown = br#"
format_version: 1
code: product
name: Product
kind: record
attributes:
  - code: name
    value_type: string
"#;
    assert_blueprint_error(missing_dropdown, "must define views.dropdown_option");

    let unknown_view_field =
        PRODUCT_BLUEPRINT.replace_ascii(b"fields: [name]", b"fields: [missing]");
    assert_blueprint_error(&unknown_view_field, "unknown attribute 'missing'");

    let malformed_component = with_additional_views(
        PRODUCT_BLUEPRINT,
        br#"
views:
  table:
    type: table
    columns:
      - {field: name}
    component: {id: INVALID, version: 1}
"#,
    );
    assert_blueprint_error(&malformed_component, "component id");

    let product = br#"
format_version: 1
code: product
name: Product
kind: record
includes:
  - alias: base
    key: blueprints/category
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    from: base.name
"#;
    let mixin = br#"
format_version: 1
code: category
name: Category fields
kind: mixin
attributes:
  - code: title
    value_type: string
"#;
    let files = vec![
        ("blueprints/product.yaml", product.as_slice()),
        ("blueprints/category.yaml", mixin.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(product));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(mixin));
    assert_invalid(&archive(&manifest, &files), "not exposed by include 'base'");
}

#[test]
fn rejects_manifests_that_exceed_resource_count_limits() {
    let mut manifest: SolutionPackManifest = serde_json::from_value(manifest_value()).unwrap();
    let blueprint = manifest.resources.blueprints[0].clone();
    manifest.resources.blueprints = vec![blueprint; MAX_SOLUTION_PACK_BLUEPRINTS + 1];
    assert!(
        validate_manifest(&manifest)
            .unwrap_err()
            .to_string()
            .contains("too many blueprints")
    );

    let mut manifest: SolutionPackManifest = serde_json::from_value(manifest_value()).unwrap();
    let requirement: SolutionPackExtensionRequirement = serde_json::from_value(json!({
        "key":"extensions/example",
        "id":"acme.example",
        "version":"^1.0",
        "required":false
    }))
    .unwrap();
    manifest.extensions = vec![requirement; MAX_SOLUTION_PACK_EXTENSION_REQUIREMENTS + 1];
    assert!(
        validate_manifest(&manifest)
            .unwrap_err()
            .to_string()
            .contains("too many extension requirements")
    );
}

#[test]
fn rejects_blueprints_that_exceed_structural_complexity_limits() {
    let includes = (0..=MAX_SOLUTION_PACK_BLUEPRINT_INCLUDES)
        .map(|index| format!("{{alias: m{index}, key: blueprints/category}}"))
        .collect::<Vec<_>>()
        .join(", ");
    let excessive_includes = format!(
        r#"format_version: 1
code: product
name: Product
kind: record
includes: [{includes}]
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#
    )
    .into_bytes();
    assert_blueprint_error(&excessive_includes, "exceeds the include limit");

    let mut excessive_attributes = br#"format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [field_0]
attributes:
"#
    .to_vec();
    for index in 0..=MAX_SOLUTION_PACK_BLUEPRINT_ATTRIBUTES {
        excessive_attributes.extend_from_slice(
            format!("  - code: field_{index}\n    value_type: string\n").as_bytes(),
        );
    }
    assert_blueprint_error(&excessive_attributes, "exceeds the attribute limit");

    let includes = (0..5)
        .map(|index| format!("{{alias: m{index}, key: blueprints/category}}"))
        .collect::<Vec<_>>()
        .join(", ");
    let product = format!(
        r#"format_version: 1
code: product
name: Product
kind: record
includes: [{includes}]
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#
    )
    .into_bytes();
    let mut mixin = br#"format_version: 1
code: category
name: Category fields
kind: mixin
attributes:
"#
    .to_vec();
    for index in 0..MAX_SOLUTION_PACK_BLUEPRINT_ATTRIBUTES {
        mixin.extend_from_slice(
            format!("  - code: field_{index}\n    value_type: string\n").as_bytes(),
        );
    }
    assert_blueprints_error(
        &product,
        &mixin,
        "exceeds the resolved include attribute limit",
    );

    let mut owned_files = Vec::new();
    let mut resources = Vec::new();
    for blueprint_index in 0..17 {
        let code = format!("mixin_{blueprint_index}");
        let path = format!("blueprints/{code}.yaml");
        let mut source = format!(
            "format_version: 1\ncode: {code}\nname: Mixin {blueprint_index}\nkind: mixin\nattributes:\n"
        )
        .into_bytes();
        for attribute_index in 0..MAX_SOLUTION_PACK_BLUEPRINT_ATTRIBUTES {
            source.extend_from_slice(
                format!("  - code: field_{attribute_index}\n    value_type: string\n").as_bytes(),
            );
        }
        resources.push(resource(&format!("blueprints/{code}"), &path, &source));
        owned_files.push((path, source));
    }
    let file_refs = owned_files
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_slice()))
        .collect::<Vec<_>>();
    let manifest = json!({
        "manifest_version": 1,
        "id": "attricat.complex",
        "name": "Complex",
        "version": "1.0.0",
        "description": "Complex pack",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": resources}
    });
    assert_invalid(
        &archive(&manifest, &file_refs),
        "complexity exceeds the total limit",
    );
}

#[test]
fn validates_incoming_relationship_selectors_across_blueprints() {
    let missing = CATEGORY_BLUEPRINT.replace_ascii(b"field: categories", b"field: missing");
    assert_blueprints_error(PRODUCT_BLUEPRINT, &missing, "has no field 'missing'");

    let scalar = CATEGORY_BLUEPRINT.replace_ascii(b"field: categories", b"field: name");
    assert_blueprints_error(
        PRODUCT_BLUEPRINT,
        &scalar,
        "field 'name' must be a relationship",
    );

    let wrong_target = PRODUCT_BLUEPRINT.replace_ascii(
        b"target_blueprint: blueprints/category",
        b"target_blueprint: blueprints/product",
    );
    assert_blueprints_error(
        &wrong_target,
        CATEGORY_BLUEPRINT,
        "field 'categories' must target 'category'",
    );
}

/// `category` with a `linked_create` view whose action is `action`.
pub(super) fn category_with_linked_create(action: &str) -> Vec<u8> {
    CATEGORY_BLUEPRINT.replace_ascii(
        b"attributes:\n",
        format!("  linked_create:\n    type: linked_create\n    actions:\n      - {action}\nattributes:\n")
            .as_bytes(),
    )
}

#[test]
fn validates_linked_create_actions_across_blueprints() {
    assert_blueprints_error(
        PRODUCT_BLUEPRINT,
        &category_with_linked_create("{source_blueprint: blueprints/order, field: categories}"),
        "references undeclared view source blueprint 'blueprints/order'",
    );
    assert_blueprints_error(
        PRODUCT_BLUEPRINT,
        &category_with_linked_create("{source_blueprint: blueprints/product, field: missing}"),
        "linked create action source 'blueprints/product' has no field 'missing'",
    );
    assert_blueprints_error(
        PRODUCT_BLUEPRINT,
        &category_with_linked_create("{source_blueprint: blueprints/product, field: name}"),
        "linked create action source 'blueprints/product' field 'name' must be a relationship",
    );
    let wrong_target = PRODUCT_BLUEPRINT.replace_ascii(
        b"  - code: categories\n",
        b"  - code: related\n    value_type: relationship\n    target_blueprint: blueprints/product\n  - code: categories\n",
    );
    assert_blueprints_error(
        &wrong_target,
        &category_with_linked_create("{source_blueprint: blueprints/product, field: related}"),
        "linked create action source 'blueprints/product' field 'related' must target 'category'",
    );
}

/// A `linked_create` action sets its field on the create form, so the
/// field must be one a new record takes.
#[test]
fn rejects_linked_create_actions_whose_field_cannot_be_given_on_create() {
    let readonly = PRODUCT_BLUEPRINT.replace_ascii(
        b"    target_blueprint: blueprints/category\n",
        b"    target_blueprint: blueprints/category\n    readonly: true\n",
    );
    let category =
        category_with_linked_create("{source_blueprint: blueprints/product, field: categories}");
    assert_blueprints_error(
        &readonly,
        &category,
        "linked create action source 'blueprints/product' field 'categories' is read-only",
    );

    // The record schema requires it, so a new record's form asks for it.
    let required = readonly.replace_ascii(
        b"attributes:\n",
        b"record_schema: '{\"type\":\"object\",\"required\":[\"categories\"]}'\nattributes:\n",
    );
    let files = vec![
        ("blueprints/product.yaml", required.as_slice()),
        ("blueprints/category.yaml", category.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&required));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&category));
    ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();

    // A movement sets the issue's stock item.
    let stock = INVENTORY_STOCK.replace_ascii(
        b"unique_keys:\n",
        b"  linked_create:\n    type: linked_create\n    actions:\n      - {source_blueprint: blueprints/a_issue, field: stock_item}\nunique_keys:\n",
    );
    let mut manifest = manifest_value();
    let blueprints = manifest["resources"]["blueprints"].as_array_mut().unwrap();
    blueprints.push(resource(
        "blueprints/a_issue",
        "blueprints/a_issue.yaml",
        INVENTORY_ISSUE,
    ));
    blueprints.push(resource(
        "blueprints/y_conversion",
        "blueprints/y_conversion.yaml",
        INVENTORY_CONVERSION,
    ));
    blueprints.push(resource(
        "blueprints/z_stock",
        "blueprints/z_stock.yaml",
        &stock,
    ));
    let mut files = valid_files();
    files.extend([
        ("blueprints/a_issue.yaml", INVENTORY_ISSUE),
        ("blueprints/y_conversion.yaml", INVENTORY_CONVERSION),
        ("blueprints/z_stock.yaml", stock.as_slice()),
    ]);
    assert_invalid(
        &archive(&manifest, &files),
        "linked create action source 'blueprints/a_issue' field 'stock_item' is set by a movement",
    );
}

#[test]
fn planner_rewrites_linked_create_source_blueprints() {
    let category =
        category_with_linked_create("{source_blueprint: blueprints/product, field: categories}");
    let files = vec![
        ("blueprints/product.yaml", PRODUCT_BLUEPRINT),
        ("blueprints/category.yaml", category.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&category));
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["default".to_owned()]),
            existing_blueprints: BTreeMap::new(),
            existing_presentation_assets: BTreeMap::new(),
            installed_extensions: BTreeMap::new(),
            explore_navigation: Vec::new(),
            explore_navigation_valid: true,
            extension_layout: serde_json::json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::new(),
            seed: Default::default(),
        },
    )
    .unwrap();
    assert!(plan.ready);
    let category_definition = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/category")
        .unwrap()
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap();
    assert!(
        category_definition.contains("{source_blueprint: ecom_product, field: categories}"),
        "{category_definition}"
    );
    assert!(!category_definition.contains("blueprints/product, field"));
}

pub(super) fn assert_blueprints_error(product: &[u8], category: &[u8], expected: &str) {
    let files = vec![
        ("blueprints/product.yaml", product),
        ("blueprints/category.yaml", category),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(product));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(category));
    assert_invalid(&archive(&manifest, &files), expected);
}

pub(super) fn assert_blueprint_error(blueprint: &[u8], expected: &str) {
    let mut files = valid_files();
    files[0] = (files[0].0, blueprint);
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(blueprint));
    assert_invalid(&archive(&manifest, &files), expected);
}

#[test]
fn requires_portable_include_keys_instead_of_native_revisions() {
    let native_include = PRODUCT_BLUEPRINT.replace_ascii(
        b"kind: record",
        b"kind: record\nincludes:\n  - alias: base\n    code: category\n    version: 1",
    );
    assert_blueprint_error(&native_include, "native code or revision fields");

    let mixed_include = PRODUCT_BLUEPRINT.replace_ascii(
        b"kind: record",
        b"kind: record\nincludes:\n  - alias: base\n    key: blueprints/category\n    version: 1",
    );
    assert_blueprint_error(&mixed_include, "native code or revision fields");

    let portable = blueprint_with_include("product", "category");
    let mixin = blueprint_with_include_without_dependencies("category");
    let files = vec![
        ("blueprints/product.yaml", portable.as_slice()),
        ("blueprints/category.yaml", mixin.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&portable));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&mixin));
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let include = &pack.blueprint("blueprints/product").unwrap().includes()[0];
    assert_eq!(include.alias(), "base");
    assert_eq!(include.key(), "blueprints/category");
}

#[test]
fn rejects_blueprint_include_cycles_and_extension_metadata() {
    let first = blueprint_with_include("product", "category");
    let second = blueprint_with_include("category", "product");
    let files = vec![
        ("blueprints/product.yaml", first.as_slice()),
        ("blueprints/category.yaml", second.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&first));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&second));
    assert_invalid(
        &archive(&manifest, &files),
        "include references contain a cycle",
    );

    let extension_metadata = PRODUCT_BLUEPRINT
        .iter()
        .copied()
        .chain(
            b"\nextensions:\n  \"acme.test\":\n    enabled: true\n"
                .iter()
                .copied(),
        )
        .collect::<Vec<_>>();
    let mut files = valid_files();
    files[0] = (files[0].0, &extension_metadata);
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&extension_metadata));
    assert_invalid(
        &archive(&manifest, &files),
        "cannot contain extension metadata",
    );
}

pub(super) fn blueprint_with_include(code: &str, include: &str) -> Vec<u8> {
    format!(
        r#"format_version: 1
code: '{code}'
name: '{code}'
kind: mixin
includes:
  - alias: base
    key: 'blueprints/{include}'
attributes:
  - code: name
    value_type: string
"#
    )
    .into_bytes()
}

pub(super) fn blueprint_with_include_without_dependencies(code: &str) -> Vec<u8> {
    format!(
        r#"format_version: 1
code: '{code}'
name: '{code}'
kind: mixin
attributes:
  - code: name
    value_type: string
"#
    )
    .into_bytes()
}

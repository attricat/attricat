//! Movement targets, default_from, suffixes and picker filters ordering and checks.

use super::*;

pub(super) const INVENTORY_ISSUE: &[u8] = br#"
format_version: 1
code: a_issue
name: Goods issue
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: blueprints/product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: conversion
    value_type: relationship
    target_blueprint: blueprints/y_conversion
    cardinality: one
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: blueprints/z_stock
    cardinality: one
movements:
  - code: stock
    direction: out
    quantity: quantity
    factor: {relationship: conversion, attribute: factor}
    target:
      relationship: stock_item
      blueprint: blueprints/z_stock
      balance: quantity
      key: product
      values: {product: product}
"#;

pub(super) const INVENTORY_CONVERSION: &[u8] = br#"
format_version: 1
code: y_conversion
name: Unit conversion
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [unit]
attributes:
  - code: unit
    value_type: string
  - code: factor
    value_type: number
"#;

pub(super) const INVENTORY_STOCK: &[u8] = br#"
format_version: 1
code: z_stock
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [label]
unique_keys:
  - code: product
    attributes: [product]
attributes:
  - code: label
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: blueprints/product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    balance: {min: 0}
"#;

#[test]
fn planner_publishes_movement_targets_first_and_rewrites_them() {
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
        INVENTORY_STOCK,
    ));
    let mut files = valid_files();
    files.extend([
        ("blueprints/a_issue.yaml", INVENTORY_ISSUE),
        ("blueprints/y_conversion.yaml", INVENTORY_CONVERSION),
        ("blueprints/z_stock.yaml", INVENTORY_STOCK),
    ]);
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "inv",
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
    let order: Vec<&str> = plan
        .actions
        .iter()
        .map(|action| action.logical_key.as_str())
        .collect();
    let position = |key: &str| order.iter().position(|item| *item == key).unwrap();
    // Publishing the issue checks its target and factor blueprints.
    assert!(
        position("blueprints/z_stock") < position("blueprints/a_issue"),
        "{order:?}"
    );
    assert!(
        position("blueprints/y_conversion") < position("blueprints/a_issue"),
        "{order:?}"
    );
    let issue = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/a_issue")
        .unwrap();
    let definition = issue.normalized_payload.as_ref().unwrap()["definition"]
        .as_str()
        .unwrap();
    assert!(
        definition.contains("blueprint: inv_z_stock"),
        "{definition}"
    );
}

pub(super) fn default_from_pack(
    blueprints: &[(&str, &str)],
) -> Result<ValidatedSolutionPack, SolutionPackError> {
    let paths = blueprints
        .iter()
        .map(|(key, source)| (format!("{key}.yaml"), source.as_bytes()))
        .collect::<Vec<_>>();
    let manifest = json!({
        "manifest_version": 1,
        "id": "attricat.defaults",
        "name": "Default from",
        "version": "1.0.0",
        "description": "default_from paths",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": blueprints
            .iter()
            .zip(&paths)
            .map(|((key, _), (path, bytes))| resource(key, path, bytes))
            .collect::<Vec<_>>()}
    });
    let files = paths
        .iter()
        .map(|(path, bytes)| (path.as_str(), *bytes))
        .collect::<Vec<_>>();
    ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files))
}

pub(super) fn default_from_workspace() -> PlanningWorkspaceSnapshot {
    PlanningWorkspaceSnapshot {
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
    }
}

pub(super) fn simple_blueprint(code: &str, attributes: &str) -> String {
    format!(
        "format_version: 1\ncode: {code}\nname: {code}\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [name]\nattributes:\n  - code: name\n    value_type: string\n{attributes}"
    )
}

pub(super) fn order_line(unit_price_type: &str, path: &str) -> String {
    simple_blueprint(
        "order_line",
        &format!(
            "  - code: item\n    value_type: relationship\n    target_blueprints: [blueprints/product, blueprints/service]\n    cardinality: one\n  - code: unit_price_net\n    value_type: {unit_price_type}\n    default_from: {path}\n"
        ),
    )
}

pub(super) fn product() -> String {
    simple_blueprint(
        "product",
        "  - code: sale_price_net\n    value_type: number\n",
    )
}

pub(super) fn service() -> String {
    simple_blueprint("service", "")
}

#[test]
fn planner_orders_default_from_targets_before_their_owner() {
    // `service` does not declare the leaf: a multi-target hop needs only one
    // target that does.
    let order_line = order_line("number", "item.sale_price_net");
    let pack = default_from_pack(&[
        ("blueprints/order_line", &order_line),
        ("blueprints/product", &product()),
        ("blueprints/service", &service()),
    ])
    .unwrap();
    assert_eq!(
        pack.blueprints["blueprints/order_line"].default_from_dependencies(),
        &BTreeSet::from([
            "blueprints/product".to_owned(),
            "blueprints/service".to_owned()
        ])
    );
    let workspace = default_from_workspace();

    let publish =
        build_solution_pack_plan(&pack, "df", BlueprintPublication::Publish, &workspace).unwrap();
    assert!(publish.ready);
    let order = publish
        .actions
        .iter()
        .map(|action| action.logical_key.as_str())
        .collect::<Vec<_>>();
    let position = |key| {
        order
            .iter()
            .position(|candidate| *candidate == key)
            .unwrap()
    };
    assert!(position("blueprints/product") < position("blueprints/order_line"));
    assert!(position("blueprints/service") < position("blueprints/order_line"));

    let draft =
        build_solution_pack_plan(&pack, "df", BlueprintPublication::Draft, &workspace).unwrap();
    let action = draft
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/order_line")
        .unwrap();
    assert_eq!(
        (action.action, action.reason_code),
        (
            PlanActionKind::Blocked,
            "draft_default_from_target_unpublished"
        )
    );
    assert!(!draft.ready);
}

#[test]
fn an_integer_leaf_fills_a_number_default_from() {
    let product = simple_blueprint(
        "product",
        "  - code: sale_price_net\n    value_type: integer\n",
    );
    default_from_pack(&[
        (
            "blueprints/order_line",
            &order_line("number", "item.sale_price_net"),
        ),
        ("blueprints/product", &product),
        ("blueprints/service", &service()),
    ])
    .unwrap();
}

#[test]
fn a_default_from_leaf_of_the_wrong_type_is_a_pack_error() {
    let error = default_from_pack(&[
        (
            "blueprints/order_line",
            &order_line("string", "item.sale_price_net"),
        ),
        ("blueprints/product", &product()),
        ("blueprints/service", &service()),
    ])
    .unwrap_err()
    .to_string();
    assert!(
        error.contains(
            "attribute 'unit_price_net' default_from 'item.sale_price_net' ends on a number attribute, which cannot fill a string attribute"
        ),
        "{error}"
    );

    let error = default_from_pack(&[
        (
            "blueprints/order_line",
            &order_line("number", "item.list_price"),
        ),
        ("blueprints/product", &product()),
        ("blueprints/service", &service()),
    ])
    .unwrap_err()
    .to_string();
    assert!(error.contains("default_from 'item.list_price'"), "{error}");
}

#[test]
fn a_default_from_target_outside_the_pack_is_a_pack_error() {
    let error = default_from_pack(&[(
        "blueprints/order_line",
        &order_line("number", "item.sale_price_net"),
    )])
    .unwrap_err()
    .to_string();
    assert!(error.contains("blueprints/product"), "{error}");
}

#[test]
fn a_default_from_path_back_to_its_owner_adds_no_dependency() {
    let variant = simple_blueprint(
        "variant",
        "  - code: price\n    value_type: number\n  - code: base\n    value_type: relationship\n    target_blueprint: blueprints/variant\n    cardinality: one\n  - code: variant_price\n    value_type: number\n    default_from: base.price\n",
    );
    let pack = default_from_pack(&[("blueprints/variant", &variant)]).unwrap();
    assert!(
        pack.blueprints["blueprints/variant"]
            .default_from_dependencies()
            .is_empty()
    );
    let workspace = default_from_workspace();
    for publication in [BlueprintPublication::Publish, BlueprintPublication::Draft] {
        let plan = build_solution_pack_plan(&pack, "df", publication, &workspace).unwrap();
        assert!(plan.ready);
    }
}

#[test]
fn a_default_from_cycle_is_a_pack_error() {
    let first = simple_blueprint(
        "first",
        "  - code: other\n    value_type: relationship\n    target_blueprint: blueprints/second\n    cardinality: one\n  - code: copied\n    value_type: string\n    default_from: other.name\n",
    );
    let second = simple_blueprint(
        "second",
        "  - code: other\n    value_type: relationship\n    target_blueprint: blueprints/first\n    cardinality: one\n  - code: copied\n    value_type: string\n    default_from: other.name\n",
    );
    let error = default_from_pack(&[("blueprints/first", &first), ("blueprints/second", &second)])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(
            "blueprint default_from, dropdown_option or suffix references contain a cycle"
        ),
        "{error}"
    );
}

/// A stock document whose quantity shows the unit of its conversion, or else
/// its item's base unit.
pub(super) fn suffixed_line(suffix: &str) -> String {
    format!(
        "format_version: 1\ncode: stock_line\nname: stock_line\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [name]\n  detail:\n    type: stack\n    children:\n      - {{type: field, field: quantity, suffix: {suffix}}}\nattributes:\n  - code: name\n    value_type: string\n  - code: quantity\n    value_type: number\n  - code: item\n    value_type: relationship\n    target_blueprint: blueprints/item\n    cardinality: one\n  - code: conversion\n    value_type: relationship\n    target_blueprint: blueprints/conversion\n    cardinality: one\n"
    )
}

pub(super) fn suffix_targets() -> [(&'static str, String); 3] {
    [
        (
            "blueprints/unit",
            simple_blueprint("unit", "  - code: code\n    value_type: string\n"),
        ),
        (
            "blueprints/item",
            simple_blueprint(
                "item",
                "  - code: base_unit\n    value_type: relationship\n    target_blueprint: blueprints/unit\n    cardinality: one\n  - code: variants\n    value_type: relationship\n    target_blueprint: blueprints/unit\n    cardinality: many\n",
            ),
        ),
        (
            "blueprints/conversion",
            simple_blueprint(
                "conversion",
                "  - code: unit\n    value_type: relationship\n    target_blueprint: blueprints/unit\n    cardinality: one\n",
            ),
        ),
    ]
}

#[test]
fn planner_orders_suffix_targets_before_their_owner() {
    let line = suffixed_line("[conversion.unit.code, item.base_unit.code]");
    let targets = suffix_targets();
    let mut blueprints = vec![("blueprints/stock_line", line.as_str())];
    blueprints.extend(targets.iter().map(|(key, source)| (*key, source.as_str())));
    let pack = default_from_pack(&blueprints).unwrap();
    assert_eq!(
        pack.blueprints["blueprints/stock_line"].default_from_dependencies(),
        &BTreeSet::from([
            "blueprints/conversion".to_owned(),
            "blueprints/item".to_owned(),
            "blueprints/unit".to_owned(),
        ])
    );
    let publish = build_solution_pack_plan(
        &pack,
        "sfx",
        BlueprintPublication::Publish,
        &default_from_workspace(),
    )
    .unwrap();
    assert!(publish.ready);
    let order = publish
        .actions
        .iter()
        .map(|action| action.logical_key.as_str())
        .collect::<Vec<_>>();
    let position = |key| {
        order
            .iter()
            .position(|candidate| *candidate == key)
            .unwrap()
    };
    for target in [
        "blueprints/unit",
        "blueprints/item",
        "blueprints/conversion",
    ] {
        assert!(
            position(target) < position("blueprints/stock_line"),
            "{target}"
        );
    }
}

#[test]
fn a_suffix_through_a_many_valued_relationship_is_a_pack_error() {
    let line = suffixed_line("[item.variants.code]");
    let targets = suffix_targets();
    let mut blueprints = vec![("blueprints/stock_line", line.as_str())];
    blueprints.extend(targets.iter().map(|(key, source)| (*key, source.as_str())));
    let error = default_from_pack(&blueprints).unwrap_err().to_string();
    assert!(
        error.contains(
            "views.detail field 'quantity' suffix 'item.variants.code' must follow relationships with cardinality: one"
        ),
        "{error}"
    );
}

/// The pack's product and category, with `product` and `category` extra
/// attribute lines appended to each.
pub(super) fn archive_with_attribute_lines(product: &str, category: &str) -> Vec<u8> {
    let product = [PRODUCT_BLUEPRINT, product.as_bytes()].concat();
    let category = [CATEGORY_BLUEPRINT, category.as_bytes()].concat();
    let files = vec![
        ("blueprints/product.yaml", product.as_slice()),
        ("blueprints/category.yaml", category.as_slice()),
    ];
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&product));
    manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(&category));
    archive(&manifest, &files)
}

#[test]
fn picker_filters_and_target_scopes_are_checked_against_the_packs_targets() {
    // Each side filters the other's picker: no publication order is needed.
    ValidatedSolutionPack::from_tar_zst(&archive_with_attribute_lines(
        r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    picker_filter:
      - {field: name, operator: contains, value: "a"}
"#,
        r#"  - code: featured_product
    value_type: relationship
    target_blueprint: blueprints/product
    cardinality: one
    picker_filter:
      - {field: name, operator: contains, value: "a"}
"#,
    ))
    .unwrap();

    // An extension type's value type is known only at publication, which
    // checks conditions on it.
    ValidatedSolutionPack::from_tar_zst(&archive_with_attribute_lines(
        r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    picker_filter:
      - {field: rating, operator: gte, value: 3}
"#,
        r#"  - code: rating
    extension_type: 'acme:stars@^1'
"#,
    ))
    .unwrap();
    // A scope must name a relationship, which an extension type never is.
    assert_invalid(
        &archive_with_attribute_lines(
            r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
  - code: rated_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    target_scope: {attribute: rating, equals: main_category}
"#,
            r#"  - code: rating
    extension_type: 'acme:stars@^1'
"#,
        ),
        "'rating' is not a relationship of 'category' with cardinality: one",
    );

    assert_invalid(
        &archive_with_attribute_lines(
            r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    picker_filter:
      - {field: nmae, operator: contains, value: "a"}
"#,
            "",
        ),
        "blueprint 'blueprints/product' relationship attribute 'main_category' has an invalid picker_filter: 'nmae' is not an attribute of 'category'",
    );
    assert_invalid(
        &archive_with_attribute_lines(
            r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    picker_filter:
      - {field: name, operator: gt, value: 1}
"#,
            "",
        ),
        "operator 'gt' does not apply to string attribute 'name'",
    );
    assert_invalid(
        &archive_with_attribute_lines(
            r#"  - code: main_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
  - code: similar_category
    value_type: relationship
    target_blueprint: blueprints/category
    cardinality: one
    target_scope: {attribute: name, equals: main_category}
"#,
            "",
        ),
        "has an invalid target_scope: 'name' is not a relationship of 'category' with cardinality: one",
    );
}

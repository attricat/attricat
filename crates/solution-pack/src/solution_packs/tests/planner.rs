//! Planning: reference rewrites, mappings, prefixes, dependencies and publish order.

use super::*;

#[test]
fn planner_rewrites_portable_references_and_orders_dependencies() {
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest_value(), &valid_files())).unwrap();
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
    assert_eq!(
        plan.actions
            .iter()
            .map(|action| action.logical_key.as_str())
            .collect::<Vec<_>>(),
        ["blueprints/category", "blueprints/product"]
    );
    assert!(
        plan.actions
            .iter()
            .all(|action| action.action == PlanActionKind::Create)
    );
    let product = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    let definition = product.normalized_payload.as_ref().unwrap()["definition"]
        .as_str()
        .unwrap();
    assert!(definition.contains("code: ecom_product"));
    assert!(definition.contains("target_blueprint: ecom_category"));
    assert_eq!(
        product.normalized_payload.as_ref().unwrap()["publication"],
        "publish"
    );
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
    assert!(category_definition.contains("source_blueprint: ecom_product"));
    assert!(category_definition.contains("target_blueprint: ecom_product"));
}

#[test]
fn planner_rewrites_relationship_target_lists() {
    let product = PRODUCT_BLUEPRINT.replace_ascii(
        b"target_blueprint: blueprints/category",
        b"target_blueprints: [blueprints/category, blueprints/product]",
    );
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&product));
    let mut files = valid_files();
    files[0] = (files[0].0, &product);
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
    let definition = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap()
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap();
    let definition: Value = attricat_yaml::from_str(definition).unwrap();
    assert_eq!(
        definition["attributes"][1]["target_blueprints"],
        json!(["ecom_category", "ecom_product"]),
        "{definition}"
    );
}

#[test]
fn planner_keeps_the_authors_comments_and_order() {
    let product = br#"# Products the shop sells.
format_version: 1
kind: record
name: Product # shown in navigation
code: product
attributes:
  - code: name
    value_type: string
  # Products may sit in several categories.
  - code: categories
    value_type: relationship
    target_blueprints: [blueprints/category, blueprints/product]
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
"#;
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(product));
    let mut files = valid_files();
    files[0] = (files[0].0, product);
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
    let definition = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap()
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap();
    let expected = std::str::from_utf8(product)
        .unwrap()
        .replace("code: product", "code: ecom_product")
        .replace(
            "[blueprints/category, blueprints/product]",
            "[ecom_category, ecom_product]",
        );
    assert_eq!(definition, expected);
}

#[test]
fn planner_rewrites_portable_includes_to_mapped_revision_one() {
    let record = br#"format_version: 1
code: product
name: Product
kind: record
includes:
  - alias: base # shared fields
    key: blueprints/base
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    from: base.name
"#;
    let mixin = br#"format_version: 1
code: base
name: Base
kind: mixin
attributes:
  - code: name
    value_type: string
"#;
    let manifest = json!({
        "manifest_version": 1,
        "id": "attricat.includes",
        "name": "Includes",
        "version": "1.0.0",
        "description": "Include rewrite",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": [
            resource("blueprints/product", "blueprints/product.yaml", record),
            resource("blueprints/base", "blueprints/base.yaml", mixin)
        ]}
    });
    let files = [
        ("blueprints/product.yaml", record.as_slice()),
        ("blueprints/base.yaml", mixin.as_slice()),
    ];
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "mapped",
        BlueprintPublication::Draft,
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
    assert_eq!(plan.actions[0].logical_key, "blueprints/base");
    let definition = plan.actions[1].normalized_payload.as_ref().unwrap()["definition"]
        .as_str()
        .unwrap();
    assert!(
        definition
            .contains("  - alias: base # shared fields\n    code: mapped_base\n    version: 1\n"),
        "{definition}"
    );

    let base_definition = plan.actions[0].normalized_payload.as_ref().unwrap()["definition"]
        .as_str()
        .unwrap();
    let existing_id = uuid::Uuid::from_u128(42);
    let reused = build_solution_pack_plan(
        &pack,
        "mapped",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["default".to_owned(), "mapped_base".to_owned()]),
            existing_presentation_assets: BTreeMap::new(),
            existing_blueprints: BTreeMap::from([(
                "blueprints/base".to_owned(),
                ExistingBlueprintSnapshot {
                    id: existing_id,
                    code: "mapped_base".to_owned(),
                    version: 7,
                    kind: "mixin".to_owned(),
                    canonical_definition_hash: attricat_blueprint::canonical_definition_hash(
                        base_definition,
                    )
                    .unwrap(),
                    definition_hash: attricat_blueprint::raw_hash(base_definition),
                },
            )]),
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
    assert!(reused.ready);
    assert_eq!(reused.actions[0].action, PlanActionKind::Map);
    assert_eq!(reused.actions[0].reason_code, "exact_blueprint_match");
    assert!(reused.actions[0].normalized_payload.is_none());
    assert_eq!(reused.mappings[0].mapping_kind, MappingKind::Existing);
    assert_eq!(reused.mappings[0].target_id, existing_id);
    assert_eq!(reused.mappings[0].target_version, Some(7));
    let dependent = reused.actions[1].normalized_payload.as_ref().unwrap()["definition"]
        .as_str()
        .unwrap();
    assert!(dependent.contains("version: 7"));

    let incompatible = build_solution_pack_plan(
        &pack,
        "mapped",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["mapped_base".to_owned()]),
            existing_presentation_assets: BTreeMap::new(),
            existing_blueprints: BTreeMap::from([(
                "blueprints/base".to_owned(),
                ExistingBlueprintSnapshot {
                    id: existing_id,
                    code: "mapped_base".to_owned(),
                    version: 7,
                    kind: "mixin".to_owned(),
                    canonical_definition_hash: "0".repeat(64),
                    definition_hash: "0".repeat(64),
                },
            )]),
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
    assert!(!incompatible.ready);
    assert_eq!(incompatible.actions[0].action, PlanActionKind::Conflict);
    assert_eq!(
        incompatible.actions[0].reason_code,
        "existing_blueprint_incompatible"
    );
}

#[test]
fn rejects_invalid_explicit_blueprint_mapping_requests() {
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest_value(), &valid_files())).unwrap();
    assert!(
        validate_blueprint_mapping_requests(
            &pack,
            &[
                BlueprintMappingRequest {
                    key: "blueprints/product".to_owned(),
                    code: "shared".to_owned(),
                },
                BlueprintMappingRequest {
                    key: "blueprints/product".to_owned(),
                    code: "other".to_owned(),
                },
            ],
        )
        .unwrap_err()
        .to_string()
        .contains("duplicate")
    );
    assert!(
        validate_blueprint_mapping_requests(
            &pack,
            &vec![
                BlueprintMappingRequest {
                    key: "blueprints/product".to_owned(),
                    code: "shared".to_owned(),
                };
                MAX_SOLUTION_PACK_BLUEPRINTS + 1
            ],
        )
        .unwrap_err()
        .to_string()
        .contains("too many")
    );
    for request in [
        BlueprintMappingRequest {
            key: "blueprints/unknown".to_owned(),
            code: "shared".to_owned(),
        },
        BlueprintMappingRequest {
            key: "blueprints/product".to_owned(),
            code: "Unsafe-code".to_owned(),
        },
    ] {
        assert!(validate_blueprint_mapping_requests(&pack, &[request]).is_err());
    }
}

#[test]
fn fully_mapped_resource_does_not_validate_an_unused_generated_code() {
    let suffix = "a".repeat(117);
    let key = format!("blueprints/{suffix}");
    assert_eq!(key.len(), MAX_IDENTIFIER_BYTES);
    let blueprint = format!(
        r#"format_version: 1
code: '{suffix}'
name: Portable
kind: record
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
    let manifest = json!({
        "manifest_version": 1,
        "id": "attricat.long-key",
        "name": "Long key",
        "version": "1.0.0",
        "description": "Mapped long logical key",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": [resource(&key, "blueprints/long.yaml", &blueprint)]}
    });
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(
        &manifest,
        &[("blueprints/long.yaml", blueprint.as_slice())],
    ))
    .unwrap();
    let mut canonical: serde_json::Value =
        attricat_yaml::from_str(std::str::from_utf8(&blueprint).unwrap()).unwrap();
    canonical.as_object_mut().unwrap().insert(
        "code".to_owned(),
        serde_json::Value::String("shared".to_owned()),
    );
    let definition = attricat_yaml::to_string(&canonical).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "a2345678901234567890123456789012",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["shared".to_owned()]),
            existing_presentation_assets: BTreeMap::new(),
            existing_blueprints: BTreeMap::from([(
                key,
                ExistingBlueprintSnapshot {
                    id: uuid::Uuid::from_u128(102),
                    code: "shared".to_owned(),
                    version: 3,
                    kind: "record".to_owned(),
                    canonical_definition_hash: attricat_blueprint::canonical_definition_hash(
                        &definition,
                    )
                    .unwrap(),
                    definition_hash: attricat_blueprint::raw_hash(&definition),
                },
            )]),
            installed_extensions: BTreeMap::new(),
            explore_navigation: Vec::new(),
            explore_navigation_valid: true,
            extension_layout: json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::from(["shared".to_owned()]),
            seed: Default::default(),
        },
    )
    .unwrap();
    assert!(plan.ready);
    assert_eq!(plan.actions[0].action, PlanActionKind::Map);
}

#[test]
fn planner_rejects_unsafe_prefixes_and_reports_collisions() {
    for prefix in [
        "",
        "Bad",
        "bad-",
        "bad_",
        "a23456789012345678901234567890123",
    ] {
        assert!(validate_plan_prefix(prefix).is_err(), "accepted {prefix:?}");
    }
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest_value(), &valid_files())).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["default".to_owned(), "ecom_product".to_owned()]),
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
    assert!(!plan.ready);
    let product = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    assert_eq!(product.action, PlanActionKind::Conflict);
    assert_eq!(product.reason_code, "target_code_exists");
}

#[test]
fn planner_blocks_required_resources_when_optional_dependencies_are_skipped() {
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][1]["required"] = json!(false);
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &valid_files())).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Draft,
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
    let category = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/category")
        .unwrap();
    let product = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    assert_eq!(
        (category.action, category.reason_code),
        (PlanActionKind::Skip, "optional_not_selected")
    );
    assert_eq!(
        (product.action, product.reason_code),
        (PlanActionKind::Blocked, "dependency_not_creatable")
    );
    assert!(!plan.ready);

    let required_pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest_value(), &valid_files())).unwrap();
    let baseline = build_solution_pack_plan(
        &required_pack,
        "ecom",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::new(),
            existing_blueprints: BTreeMap::new(),
            existing_presentation_assets: BTreeMap::new(),
            installed_extensions: BTreeMap::new(),
            explore_navigation: Vec::new(),
            explore_navigation_valid: true,
            extension_layout: json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::new(),
            seed: Default::default(),
        },
    )
    .unwrap();
    let product_definition = baseline
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap()
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap();
    let mapped = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Draft,
        &PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::from(["ecom_product".to_owned()]),
            existing_presentation_assets: BTreeMap::new(),
            existing_blueprints: BTreeMap::from([(
                "blueprints/product".to_owned(),
                ExistingBlueprintSnapshot {
                    id: uuid::Uuid::from_u128(99),
                    code: "ecom_product".to_owned(),
                    version: 1,
                    kind: "record".to_owned(),
                    canonical_definition_hash: attricat_blueprint::canonical_definition_hash(
                        product_definition,
                    )
                    .unwrap(),
                    definition_hash: attricat_blueprint::raw_hash(product_definition),
                },
            )]),
            installed_extensions: BTreeMap::new(),
            explore_navigation: Vec::new(),
            explore_navigation_valid: true,
            extension_layout: json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::from(["ecom_product".to_owned()]),
            seed: Default::default(),
        },
    )
    .unwrap();
    let mapped_product = mapped
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    assert_eq!(
        (mapped_product.action, mapped_product.reason_code),
        (PlanActionKind::Blocked, "dependency_not_creatable")
    );
    assert!(!mapped.ready);
}

#[test]
fn mapped_blueprints_are_blocked_by_skipped_include_relationship_and_view_dependencies() {
    let cases = [
        (
            "include",
            br#"format_version: 1
code: main
name: Main
kind: mixin
includes:
  - alias: base
    key: blueprints/dep
attributes:
  - code: name
    from: base.name
"#
            .as_slice(),
            br#"format_version: 1
code: dep
name: Dependency
kind: mixin
attributes:
  - code: name
    value_type: string
"#
            .as_slice(),
            "mixin",
        ),
        (
            "relationship",
            br#"format_version: 1
code: main
name: Main
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: dep
    value_type: relationship
    target_blueprint: blueprints/dep
"#
            .as_slice(),
            br#"format_version: 1
code: dep
name: Dependency
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#
            .as_slice(),
            "record",
        ),
        (
            "view",
            br#"format_version: 1
code: main
name: Main
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  detail:
    type: stack
    children:
      - type: tabs
        tabs:
          - label: Relationships
            children:
              - type: grid
                children:
                  - type: incoming_relationship_list
                    label: Dependencies
                    relationships:
                      - {source_blueprint: blueprints/dep, field: main_ref}
                    page_size: 10
attributes:
  - code: name
    value_type: string
"#
            .as_slice(),
            br#"format_version: 1
code: dep
name: Dependency
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: main_ref
    value_type: relationship
    target_blueprint: blueprints/main
"#
            .as_slice(),
            "record",
        ),
    ];
    for (case, main, dep, main_kind) in cases {
        let manifest_for = |dep_required| {
            let mut dep_resource = resource("blueprints/dep", "blueprints/dep.yaml", dep);
            dep_resource["required"] = json!(dep_required);
            json!({
                "manifest_version": 1,
                "id": format!("attricat.dependency-{case}"),
                "name": "Dependency",
                "version": "1.0.0",
                "description": "Mapped dependency closure",
                "attricat": {"host_api": "^1.0"},
                "resources": {"blueprints": [
                    resource("blueprints/main", "blueprints/main.yaml", main),
                    dep_resource
                ]}
            })
        };
        let files = [("blueprints/main.yaml", main), ("blueprints/dep.yaml", dep)];
        let required_pack =
            ValidatedSolutionPack::from_tar_zst(&archive(&manifest_for(true), &files))
                .unwrap_or_else(|error| panic!("{case}: {error}"));
        let empty_workspace = PlanningWorkspaceSnapshot {
            workspace_id: uuid::Uuid::nil(),
            catalog_epoch: 0,
            physical_codes: BTreeSet::new(),
            existing_blueprints: BTreeMap::new(),
            existing_presentation_assets: BTreeMap::new(),
            installed_extensions: BTreeMap::new(),
            explore_navigation: Vec::new(),
            explore_navigation_valid: true,
            extension_layout: json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::new(),
            seed: Default::default(),
        };
        let baseline = build_solution_pack_plan(
            &required_pack,
            "deps",
            BlueprintPublication::Draft,
            &empty_workspace,
        )
        .unwrap();
        let main_definition = baseline
            .actions
            .iter()
            .find(|action| action.logical_key == "blueprints/main")
            .unwrap()
            .normalized_payload
            .as_ref()
            .unwrap()["definition"]
            .as_str()
            .unwrap();
        let optional_pack =
            ValidatedSolutionPack::from_tar_zst(&archive(&manifest_for(false), &files)).unwrap();
        let mapped = build_solution_pack_plan(
            &optional_pack,
            "deps",
            BlueprintPublication::Draft,
            &PlanningWorkspaceSnapshot {
                workspace_id: uuid::Uuid::nil(),
                catalog_epoch: 0,
                physical_codes: BTreeSet::from(["deps_main".to_owned()]),
                existing_presentation_assets: BTreeMap::new(),
                existing_blueprints: BTreeMap::from([(
                    "blueprints/main".to_owned(),
                    ExistingBlueprintSnapshot {
                        id: uuid::Uuid::new_v4(),
                        code: "deps_main".to_owned(),
                        version: 1,
                        kind: main_kind.to_owned(),
                        canonical_definition_hash: attricat_blueprint::canonical_definition_hash(
                            main_definition,
                        )
                        .unwrap(),
                        definition_hash: attricat_blueprint::raw_hash(main_definition),
                    },
                )]),
                installed_extensions: BTreeMap::new(),
                explore_navigation: Vec::new(),
                explore_navigation_valid: true,
                extension_layout: json!({"version":1,"outlets":{}}),
                extension_layout_valid: true,
                role_codes: BTreeSet::new(),
                published_record_codes: BTreeSet::from(["deps_main".to_owned()]),
                seed: Default::default(),
            },
        )
        .unwrap();
        let main_action = mapped
            .actions
            .iter()
            .find(|action| action.logical_key == "blueprints/main")
            .unwrap();
        assert_eq!(
            (main_action.action, main_action.reason_code),
            (PlanActionKind::Blocked, "dependency_not_creatable"),
            "{case}"
        );
        assert!(!mapped.ready, "{case}");
    }
}

#[test]
fn browse_by_paths_resolve_within_the_pack_and_order_publish_targets() {
    let vehicle = br#"format_version: 1
code: vehicle
name: Vehicle
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [vin]
  explorer:
    type: explorer
    browse_by: model.brand
attributes:
  - code: vin
    value_type: string
  - code: model
    value_type: relationship
    target_blueprint: blueprints/model
    cardinality: one
"#;
    let model = br#"format_version: 1
code: model
name: Model
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: brand
    value_type: relationship
    target_blueprint: blueprints/brand
    cardinality: one
"#;
    let brand = br#"format_version: 1
code: brand
name: Brand
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;
    let pack_with = |model: &[u8]| {
        let manifest = json!({
            "manifest_version": 1,
            "id": "attricat.browse",
            "name": "Browse",
            "version": "1.0.0",
            "description": "Browse paths",
            "attricat": {"host_api": "^1.0"},
            "resources": {"blueprints": [
                resource("blueprints/vehicle", "blueprints/vehicle.yaml", vehicle),
                resource("blueprints/model", "blueprints/model.yaml", model),
                resource("blueprints/brand", "blueprints/brand.yaml", brand)
            ]}
        });
        let files = [
            ("blueprints/vehicle.yaml", vehicle.as_slice()),
            ("blueprints/model.yaml", model),
            ("blueprints/brand.yaml", brand.as_slice()),
        ];
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files))
    };
    let pack = pack_with(model).unwrap();
    let vehicle_blueprint = &pack.blueprints["blueprints/vehicle"];
    // The second hop is read from the model blueprint when vehicle is published.
    assert_eq!(
        vehicle_blueprint.table_path_dependencies(),
        &BTreeSet::from(["blueprints/model".to_owned()])
    );

    let many_brands = String::from_utf8(model.to_vec())
        .unwrap()
        .replace("cardinality: one", "cardinality: many");
    let error = pack_with(many_brands.as_bytes()).unwrap_err().to_string();
    assert!(
        error.contains("browse_by 'model.brand' segment 'brand' must be a relationship"),
        "{error}"
    );
    let unknown = String::from_utf8(model.to_vec())
        .unwrap()
        .replace("code: brand", "code: maker");
    assert!(pack_with(unknown.as_bytes()).is_err());
}

#[test]
fn planner_blocks_draft_relationship_paths_and_orders_publish_targets() {
    let product = br#"format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: category.name}
attributes:
  - code: name
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: blueprints/category
"#;
    let category = br#"format_version: 1
code: category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;
    let manifest = json!({
        "manifest_version": 1,
        "id": "attricat.paths",
        "name": "Paths",
        "version": "1.0.0",
        "description": "Relationship table paths",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": [
            resource("blueprints/product", "blueprints/product.yaml", product),
            resource("blueprints/category", "blueprints/category.yaml", category)
        ]}
    });
    let files = [
        ("blueprints/product.yaml", product.as_slice()),
        ("blueprints/category.yaml", category.as_slice()),
    ];
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let workspace = PlanningWorkspaceSnapshot {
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
    };

    let draft =
        build_solution_pack_plan(&pack, "paths", BlueprintPublication::Draft, &workspace).unwrap();
    let product_action = draft
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    assert_eq!(
        (product_action.action, product_action.reason_code),
        (
            PlanActionKind::Blocked,
            "draft_table_path_target_unpublished"
        )
    );
    assert!(!draft.ready);

    let publish =
        build_solution_pack_plan(&pack, "paths", BlueprintPublication::Publish, &workspace)
            .unwrap();
    assert!(publish.ready);
    assert_eq!(
        publish
            .actions
            .iter()
            .map(|action| action.logical_key.as_str())
            .collect::<Vec<_>>(),
        ["blueprints/category", "blueprints/product"]
    );

    let cyclic_category = br#"format_version: 1
code: category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: product.name}
attributes:
  - code: name
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: blueprints/product
"#;
    let mut cyclic_manifest = manifest;
    cyclic_manifest["resources"]["blueprints"][1]["sha256"] = json!(digest(cyclic_category));
    let cyclic_files = [
        ("blueprints/product.yaml", product.as_slice()),
        ("blueprints/category.yaml", cyclic_category.as_slice()),
    ];
    let cyclic_pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&cyclic_manifest, &cyclic_files)).unwrap();
    let error = build_solution_pack_plan(
        &cyclic_pack,
        "paths",
        BlueprintPublication::Publish,
        &workspace,
    )
    .unwrap_err();
    assert!(error.to_string().contains("dependencies contain a cycle"));

    let mut mapping_graph = BTreeMap::new();
    for (key, code, version, id) in [
        ("blueprints/category", "existing_category", 4, 103_u128),
        ("blueprints/product", "existing_product", 6, 104_u128),
    ] {
        mapping_graph.insert(
            key.to_owned(),
            PlannedMapping {
                resource_kind: PlanResourceKind::Blueprint,
                logical_key: key.to_owned(),
                target_id: uuid::Uuid::from_u128(id),
                target_code: code.to_owned(),
                target_version: Some(version),
                mapping_kind: MappingKind::Existing,
                snapshot: json!({}),
            },
        );
    }
    let mut mapped_workspace = PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from([
            "existing_category".to_owned(),
            "existing_product".to_owned(),
        ]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::new(),
        explore_navigation: Vec::new(),
        explore_navigation_valid: true,
        extension_layout: json!({"version":1,"outlets":{}}),
        extension_layout_valid: true,
        role_codes: BTreeSet::new(),
        published_record_codes: BTreeSet::from([
            "existing_category".to_owned(),
            "existing_product".to_owned(),
        ]),
        seed: Default::default(),
    };
    for (key, code, version, id) in [
        ("blueprints/category", "existing_category", 4, 103_u128),
        ("blueprints/product", "existing_product", 6, 104_u128),
    ] {
        let payload = normalized_blueprint_payload(
            cyclic_pack.blueprint(key).unwrap(),
            &mapping_graph,
            BlueprintPublication::Publish,
        )
        .unwrap();
        mapped_workspace.existing_blueprints.insert(
            key.to_owned(),
            ExistingBlueprintSnapshot {
                id: uuid::Uuid::from_u128(id),
                code: code.to_owned(),
                version,
                kind: "record".to_owned(),
                canonical_definition_hash: attricat_blueprint::canonical_definition_hash(
                    payload["definition"].as_str().unwrap(),
                )
                .unwrap(),
                definition_hash: attricat_blueprint::raw_hash(
                    payload["definition"].as_str().unwrap(),
                ),
            },
        );
    }
    let mapped = build_solution_pack_plan(
        &cyclic_pack,
        "paths",
        BlueprintPublication::Publish,
        &mapped_workspace,
    )
    .unwrap();
    assert!(mapped.ready);
    assert!(
        mapped
            .actions
            .iter()
            .all(|action| action.action == PlanActionKind::Map)
    );
}

#[test]
fn planner_uses_workspace_wide_codes_and_deterministic_target_ids() {
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest_value(), &valid_files())).unwrap();
    let workspace = PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::from_u128(1),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned(), "ecom_product".to_owned()]),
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
    };
    let first =
        build_solution_pack_plan(&pack, "ecom", BlueprintPublication::Publish, &workspace).unwrap();
    let second =
        build_solution_pack_plan(&pack, "ecom", BlueprintPublication::Publish, &workspace).unwrap();

    assert_eq!(
        first
            .mappings
            .iter()
            .map(|mapping| mapping.target_id)
            .collect::<Vec<_>>(),
        second
            .mappings
            .iter()
            .map(|mapping| mapping.target_id)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        first
            .actions
            .iter()
            .map(|action| &action.normalized_payload)
            .collect::<Vec<_>>(),
        second
            .actions
            .iter()
            .map(|action| &action.normalized_payload)
            .collect::<Vec<_>>()
    );
    let product = first
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    assert_eq!(
        (product.action, product.reason_code),
        (PlanActionKind::Conflict, "target_code_exists")
    );
}

#[test]
fn rejects_unsafe_workspace_dependent_blueprint_constructs_and_allows_view_extensions() {
    let role = PRODUCT_BLUEPRINT.replace_ascii(
        b"kind: record",
        b"kind: record\npublication:\n  retain_on_edit_roles: [editor]",
    );
    assert_blueprint_error(&role, "cannot declare workspace roles");

    let renderer = with_additional_views(
        PRODUCT_BLUEPRINT,
        br#"
views:
  table:
    type: table
    columns:
      - field: name
        renderer: {id: acme.custom, version: 1}
"#,
    );
    assert_blueprint_error(&renderer, "cannot declare extension table renderers");

    let layout = with_additional_views(
        PRODUCT_BLUEPRINT,
        br#"
views:
  detail:
    type: stack
    extensions: [acme.shop/action]
"#,
    );
    let mut files = valid_files();
    files[0] = (files[0].0, &layout);
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&layout));
    ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
}

/// Merges a YAML `views:` fragment into the blueprint's existing `views` mapping.
pub(super) fn with_additional_views(blueprint: &[u8], views: &[u8]) -> Vec<u8> {
    let views = std::str::from_utf8(views)
        .unwrap()
        .strip_prefix("\nviews:\n")
        .expect("fragment starts with a views mapping");
    let blueprint = std::str::from_utf8(blueprint).unwrap();
    assert!(blueprint.contains("\nviews:\n"));
    blueprint
        .replacen("\nviews:\n", &format!("\nviews:\n{views}"), 1)
        .into_bytes()
}

impl ReplaceAscii for [u8] {
    fn replace_ascii(&self, from: &[u8], to: &[u8]) -> Vec<u8> {
        let text = std::str::from_utf8(self).unwrap();
        text.replace(
            std::str::from_utf8(from).unwrap(),
            std::str::from_utf8(to).unwrap(),
        )
        .into_bytes()
    }
}

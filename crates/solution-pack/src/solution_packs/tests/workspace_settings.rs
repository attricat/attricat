//! Explore navigation, extension layout and lexicon contracts and planning.

use super::*;

#[test]
fn validates_strict_explore_navigation_contract() {
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_explore_navigation(true)).unwrap();
    let navigation = pack.explore_navigation().unwrap();
    assert_eq!(navigation.entries.len(), 1);
    assert_eq!(
        navigation.entries[0].visible_to_role_codes,
        ["editor", "viewer"]
    );

    for (invalid, expected) in [
        (
            br#"{"format_version":1,"kind":"explore_navigation","entries":[{"blueprint":"blueprints/product","visible_to_role_codes":["editor","editor"]}]}"#.as_slice(),
            "duplicate role codes",
        ),
        (
            br#"{"format_version":1,"kind":"explore_navigation","entries":[{"blueprint":"blueprints/product","unknown":true}]}"#.as_slice(),
            "not valid strict JSON",
        ),
    ] {
        let mut manifest = manifest_value();
        manifest["resources"]["workspace_settings"] = json!([resource(
            "workspace/explore-navigation",
            "workspace/explore-navigation.json",
            invalid,
        )]);
        let mut files = valid_files();
        files.push(("workspace/explore-navigation.json", invalid));
        assert_invalid(&archive(&manifest, &files), expected);
    }

    for (navigation, expected) in [
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "entries": (0..=MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ENTRIES)
                    .map(|index| json!({"blueprint": format!("blueprints/product_{index}")}))
                    .collect::<Vec<_>>(),
            }),
            "must contain 1-64 entries",
        ),
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "entries": [{
                    "blueprint": "blueprints/product",
                    "visible_to_role_codes": (0..=MAX_SOLUTION_PACK_EXPLORE_NAVIGATION_ROLES)
                        .map(|index| format!("role_{index}"))
                        .collect::<Vec<_>>(),
                }],
            }),
            "too many role codes",
        ),
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "entries": [{"blueprint": "blueprints/product", "section": "Catalog"}],
            }),
            "must be declared in sections",
        ),
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "sections": ["Catalog", "Empty"],
                "entries": [{"blueprint": "blueprints/product", "section": "Catalog"}],
            }),
            "groups no entries",
        ),
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "sections": ["Catalog", "Catalog"],
                "entries": [{"blueprint": "blueprints/product", "section": "Catalog"}],
            }),
            "declared more than once",
        ),
        (
            json!({
                "format_version": 1,
                "kind": "explore_navigation",
                "sections": [" Catalog"],
                "entries": [{"blueprint": "blueprints/product", "section": " Catalog"}],
            }),
            "without surrounding whitespace",
        ),
    ] {
        let navigation = serde_json::to_vec(&navigation).unwrap();
        let mut manifest = manifest_value();
        manifest["resources"]["workspace_settings"] = json!([resource(
            "workspace/explore-navigation",
            "workspace/explore-navigation.json",
            &navigation,
        )]);
        let mut files: Vec<(&str, &[u8])> = valid_files();
        files.push(("workspace/explore-navigation.json", navigation.as_slice()));
        assert_invalid(&archive(&manifest, &files), expected);
    }
}

#[test]
fn validates_and_plans_extension_layout_item_level_merge() {
    let layout = br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"navigation","promoted":true,"required":true}]}"#;
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(layout, true)).unwrap();
    assert_eq!(pack.extension_layout().unwrap().entries.len(), 1);

    let installed = InstalledExtensionSnapshot {
        installed_release_id: uuid::Uuid::from_u128(7),
        version: "1.2.0".into(),
        state: ExtensionState::Disabled,
        configuration: json!({}),
        policy_compatible: true,
        contributions: BTreeMap::from([("acme.shop:nav".to_owned(), "navigation".to_owned())]),
        contribution_views: BTreeMap::new(),
        pending_install: false,
    };
    let workspace = |extension_layout| PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned()]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::from([("acme.shop".to_owned(), installed.clone())]),
        explore_navigation: Vec::new(),
        explore_navigation_valid: true,
        extension_layout,
        extension_layout_valid: true,
        role_codes: BTreeSet::new(),
        published_record_codes: BTreeSet::new(),
        seed: Default::default(),
    };
    let action_for = |current| {
        build_solution_pack_plan(
            &pack,
            "shop",
            BlueprintPublication::Draft,
            &workspace(current),
        )
        .unwrap()
        .actions
        .into_iter()
        .find(|action| action.logical_key == "workspace/extension-layout")
        .unwrap()
    };
    assert_eq!(
        action_for(json!({"version":1,"outlets":{}})).action,
        PlanActionKind::Append
    );
    assert_eq!(
        action_for(json!({"version":1,"outlets":{"navigation":{"order":["acme.shop:nav"],"hidden":[],"promoted":["acme.shop:nav"]}}})).action,
        PlanActionKind::Satisfied
    );
    assert_eq!(
        action_for(json!({"version":1,"outlets":{"navigation":{"order":[],"hidden":["acme.shop:nav"],"promoted":[]}}})).action,
        PlanActionKind::Conflict
    );
    assert_eq!(
        action_for(json!({"version":1,"outlets":{"navigation":{"order":[],"hidden":[],"promoted":["acme.shop:nav"]}}})).action,
        PlanActionKind::Conflict
    );
    assert_eq!(
        action_for(json!({"version":1,"outlets":{
            "navigation":{"order":[],"hidden":[],"promoted":["acme.shop:nav"]},
            "record_action":{"order":["acme.shop:nav"],"hidden":[]}
        }}))
        .action,
        PlanActionKind::Conflict
    );

    let unavailable_action = |installed: Option<InstalledExtensionSnapshot>| {
        let plan = build_solution_pack_plan(
            &pack,
            "shop",
            BlueprintPublication::Draft,
            &PlanningWorkspaceSnapshot {
                workspace_id: uuid::Uuid::nil(),
                catalog_epoch: 0,
                physical_codes: BTreeSet::from(["default".to_owned()]),
                existing_blueprints: BTreeMap::new(),
                existing_presentation_assets: BTreeMap::new(),
                installed_extensions: installed
                    .map(|installed| BTreeMap::from([("acme.shop".to_owned(), installed)]))
                    .unwrap_or_default(),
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
        let action = plan
            .actions
            .iter()
            .find(|action| action.logical_key == "workspace/extension-layout")
            .unwrap();
        (action.action, action.reason_code)
    };
    let mut missing_contribution = installed.clone();
    missing_contribution.contributions.clear();
    let mut wrong_outlet = installed.clone();
    wrong_outlet
        .contributions
        .insert("acme.shop:nav".to_owned(), "record_action".to_owned());
    let mut quarantined = installed.clone();
    quarantined.state = ExtensionState::Quarantined;
    let mut policy_incompatible = installed.clone();
    policy_incompatible.policy_compatible = false;
    let mut incompatible_version = installed.clone();
    incompatible_version.version = "2.0.0".to_owned();
    for (candidate, reason) in [
        (None, "missing"),
        (Some(missing_contribution), "contribution_missing"),
        (Some(wrong_outlet), "outlet_mismatch"),
        (Some(quarantined), "quarantined"),
        (Some(policy_incompatible), "policy_incompatible"),
        (Some(incompatible_version), "incompatible_version"),
    ] {
        assert_eq!(
            unavailable_action(candidate),
            (PlanActionKind::Blocked, reason)
        );
    }

    let optional_layout = br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"navigation","required":false}]}"#;
    let optional_pack =
        ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(optional_layout, false))
            .unwrap();
    let optional_plan = build_solution_pack_plan(
        &optional_pack,
        "shop",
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
            extension_layout: json!({"version":1,"outlets":{}}),
            extension_layout_valid: true,
            role_codes: BTreeSet::new(),
            published_record_codes: BTreeSet::new(),
            seed: Default::default(),
        },
    )
    .unwrap();
    assert_eq!(
        optional_plan
            .actions
            .iter()
            .find(|action| action.logical_key == "workspace/extension-layout")
            .unwrap()
            .action,
        PlanActionKind::Skip
    );
}

#[test]
fn workspace_layout_accepts_shared_outlets_and_both_primary_lists() {
    let layout = |outlet: &str, hidden: bool| {
        serde_json::to_vec(&json!({
            "format_version": 1,
            "kind": "extension_layout",
            "entries": [{
                "contribution": "acme.shop:item",
                "outlet": outlet,
                "hidden": hidden,
                "required": true,
            }],
        }))
        .unwrap()
    };
    for outlet in [
        "navigation",
        "blueprint_attribute_configuration",
        "explorer_table_cell",
        "blueprint_detail_panel",
        "blueprint_panel",
        "blueprint_publish_check",
        "audit_event_panel",
        "data_health_card",
    ] {
        for hidden in [false, true] {
            ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(
                &layout(outlet, hidden),
                true,
            ))
            .unwrap();
        }
    }
    // Blueprint views place record and Explorer contributions.
    for outlet in [
        "record_tab",
        "record_action",
        "record_header_action",
        "explorer_row_action",
        "explorer_action",
        "explorer_bulk_action",
    ] {
        let error = ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(
            &layout(outlet, false),
            true,
        ))
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("placed by blueprint views"),
            "{outlet}: {error}"
        );
    }
}

#[test]
fn planner_reports_view_extensions_without_requiring_their_extensions() {
    // The pack lists contributions of an extension it neither requires nor
    // installs: the host ignores them until the extension is enabled.
    let blueprint = with_additional_views(
        PRODUCT_BLUEPRINT,
        br#"
views:
  detail:
    type: stack
    extensions: [acme.shop/recalculate, acme.shop/bulk_issue, acme.shop/legacy, acme.later/assist]
  table:
    type: table
    extensions: [acme.shop/bulk_issue]
"#,
    );
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"][0]["sha256"] = json!(digest(&blueprint));
    let mut files = valid_files();
    files[0] = (files[0].0, &blueprint);
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    assert_eq!(
        pack.blueprint("blueprints/product")
            .unwrap()
            .view_extensions(),
        [
            ("detail".to_owned(), "acme.shop/recalculate".to_owned()),
            ("detail".to_owned(), "acme.shop/bulk_issue".to_owned()),
            ("detail".to_owned(), "acme.shop/legacy".to_owned()),
            ("detail".to_owned(), "acme.later/assist".to_owned()),
            ("table".to_owned(), "acme.shop/bulk_issue".to_owned()),
        ]
    );

    let installed = InstalledExtensionSnapshot {
        installed_release_id: uuid::Uuid::from_u128(7),
        version: "1.2.0".into(),
        state: ExtensionState::Enabled,
        configuration: json!({}),
        policy_compatible: true,
        contributions: BTreeMap::new(),
        contribution_views: BTreeMap::from([
            (
                "acme.shop:recalculate".to_owned(),
                Some("detail".to_owned()),
            ),
            ("acme.shop:bulk_issue".to_owned(), Some("table".to_owned())),
            ("acme.shop:legacy".to_owned(), None),
        ]),
        pending_install: false,
    };
    let workspace = PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned()]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::from([("acme.shop".to_owned(), installed)]),
        explore_navigation: Vec::new(),
        explore_navigation_valid: true,
        extension_layout: serde_json::json!({"version":1,"outlets":{}}),
        extension_layout_valid: true,
        role_codes: BTreeSet::new(),
        published_record_codes: BTreeSet::new(),
        seed: Default::default(),
    };
    let plan =
        build_solution_pack_plan(&pack, "shop", BlueprintPublication::Publish, &workspace).unwrap();
    assert!(plan.ready);
    let action = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "blueprints/product")
        .unwrap();
    let statuses = action.summary["view_extensions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["view"].as_str().unwrap(),
                entry["contribution"].as_str().unwrap(),
                entry["status"].as_str().unwrap(),
                entry["warning"].as_bool().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        statuses,
        [
            ("detail", "acme.shop/recalculate", "available", false),
            (
                "detail",
                "acme.shop/bulk_issue",
                "contribution_targets_other_view",
                true
            ),
            (
                "detail",
                "acme.shop/legacy",
                "contribution_has_no_view",
                true
            ),
            (
                "detail",
                "acme.later/assist",
                "extension_not_installed",
                false
            ),
            ("table", "acme.shop/bulk_issue", "available", false),
        ]
    );
    // The entries stay in the created definition, for extensions enabled later.
    let payload = action.normalized_payload.as_ref().unwrap();
    assert!(
        payload["definition"]
            .as_str()
            .unwrap()
            .contains("acme.later/assist")
    );
}

#[test]
fn rejects_invalid_extension_layout_contract() {
    for invalid in [
        br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"blueprint_panel","promoted":true,"required":true}]}"#.as_slice(),
        br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"navigation","hidden":true,"promoted":true,"required":true}]}"#.as_slice(),
        br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"navigation","required":true,"unknown":true}]}"#.as_slice(),
        br#"{"format_version":1,"kind":"extension_layout","entries":[{"contribution":"acme.shop:nav","outlet":"navigation","required":true},{"contribution":"acme.shop:nav","outlet":"navigation","required":true}]}"#.as_slice(),
    ] {
        assert!(ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(invalid, true)).is_err());
    }
    let too_many = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": (0..=MAX_SOLUTION_PACK_EXTENSION_LAYOUT_ENTRIES)
            .map(|index| json!({
                "contribution": format!("acme.shop:item_{index}"),
                "outlet": "blueprint_panel",
                "required": true,
            }))
            .collect::<Vec<_>>(),
    }))
    .unwrap();
    assert!(
        ValidatedSolutionPack::from_tar_zst(&archive_with_extension_layout(&too_many, true))
            .is_err()
    );
}

#[test]
fn planner_appends_satisfies_and_conflicts_explore_navigation() {
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_explore_navigation(true)).unwrap();
    let workspace = |navigation| PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned()]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::new(),
        explore_navigation: navigation,
        explore_navigation_valid: true,
        extension_layout: serde_json::json!({"version":1,"outlets":{}}),
        extension_layout_valid: true,
        role_codes: BTreeSet::from(["editor".to_owned(), "viewer".to_owned()]),
        published_record_codes: BTreeSet::from(["ecom_product".to_owned()]),
        seed: Default::default(),
    };
    let appended = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &workspace(Vec::new()),
    )
    .unwrap();
    let action = appended.actions.last().unwrap();
    assert_eq!(
        (action.action, action.reason_code),
        (PlanActionKind::Append, "target_absent")
    );
    assert!(appended.ready);

    let exact = PlanningExploreNavigationEntry {
        blueprint_code: "ecom_product".to_owned(),
        visible_to_role_codes: vec!["viewer".to_owned(), "editor".to_owned()],
        section: None,
    };
    let satisfied = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &workspace(vec![exact]),
    )
    .unwrap();
    assert_eq!(
        satisfied.actions.last().unwrap().action,
        PlanActionKind::Satisfied
    );

    let conflicting = PlanningExploreNavigationEntry {
        blueprint_code: "ecom_product".to_owned(),
        visible_to_role_codes: vec!["viewer".to_owned()],
        section: None,
    };
    let conflicted = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &workspace(vec![conflicting]),
    )
    .unwrap();
    assert_eq!(
        conflicted.actions.last().unwrap().action,
        PlanActionKind::Conflict
    );
    assert!(!conflicted.ready);
}

#[test]
fn planner_carries_and_matches_explore_navigation_sections() {
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_navigation_file(
        SECTIONED_EXPLORE_NAVIGATION,
        true,
    ))
    .unwrap();
    assert_eq!(pack.explore_navigation().unwrap().sections, ["Catalog"]);
    let workspace = |navigation| PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned()]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::new(),
        explore_navigation: navigation,
        explore_navigation_valid: true,
        extension_layout: serde_json::json!({"version":1,"outlets":{}}),
        extension_layout_valid: true,
        role_codes: BTreeSet::from(["editor".to_owned(), "viewer".to_owned()]),
        published_record_codes: BTreeSet::from(["ecom_product".to_owned()]),
        seed: Default::default(),
    };
    let current = |section: Option<&str>| PlanningExploreNavigationEntry {
        blueprint_code: "ecom_product".to_owned(),
        visible_to_role_codes: vec!["editor".to_owned(), "viewer".to_owned()],
        section: section.map(str::to_owned),
    };
    let plan = |navigation| {
        build_solution_pack_plan(
            &pack,
            "ecom",
            BlueprintPublication::Publish,
            &workspace(navigation),
        )
        .unwrap()
    };

    let appended = plan(Vec::new());
    let action = appended.actions.last().unwrap();
    assert_eq!(action.action, PlanActionKind::Append);
    let payload = action.normalized_payload.as_ref().unwrap();
    assert_eq!(payload["sections"], json!(["Catalog"]));
    assert_eq!(payload["entries"][0]["section"], "Catalog");
    assert_eq!(action.summary["entries"][0]["section"], "Catalog");

    let satisfied = plan(vec![current(Some("Catalog"))]);
    assert_eq!(
        satisfied.actions.last().unwrap().action,
        PlanActionKind::Satisfied
    );

    for other in [None, Some("Elsewhere")] {
        let conflicted = plan(vec![current(other)]);
        let action = conflicted.actions.last().unwrap();
        assert_eq!(
            (action.action, action.reason_code),
            (PlanActionKind::Conflict, "section_mismatch")
        );
        assert!(!conflicted.ready);
    }

    // A pack shortcut without a section accepts whatever group the
    // workspace put it in.
    let unsectioned =
        ValidatedSolutionPack::from_tar_zst(&archive_with_explore_navigation(true)).unwrap();
    let satisfied = build_solution_pack_plan(
        &unsectioned,
        "ecom",
        BlueprintPublication::Publish,
        &workspace(vec![current(Some("Elsewhere"))]),
    )
    .unwrap();
    let action = satisfied.actions.last().unwrap();
    assert_eq!(action.action, PlanActionKind::Satisfied);
    assert_eq!(
        action.normalized_payload.as_ref().unwrap()["sections"],
        json!([])
    );
}

#[test]
fn validates_lexicon_and_plans_an_idempotent_append() {
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_lexicon(LEXICON)).unwrap();
    let entries = pack.lexicon().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1].context.as_deref(), Some("sorting"));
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
    let action = plan
        .actions
        .iter()
        .find(|action| action.logical_key == "workspace/lexicon")
        .unwrap();
    assert_eq!(action.action, PlanActionKind::Append);
    assert_eq!(action.summary["languages"], json!(["en", "pl"]));
    assert_eq!(action.summary["entry_count"], 3);
    assert_eq!(
        action.normalized_payload.as_ref().unwrap()["entries"][0]["key"],
        "Product"
    );

    for (invalid, expected) in [
        (
            br#"{"format_version":1,"kind":"lexicon","languages":[]}"#.as_slice(),
            "at least one language",
        ),
        (
            br#"{"format_version":1,"kind":"lexicon","languages":[{"language":"xx","entries":[{"key":"A","text":"B"}]}]}"#.as_slice(),
            "unsupported",
        ),
        (
            br#"{"format_version":1,"kind":"lexicon","languages":[{"language":"pl","entries":[{"key":"A","text":"B"}]},{"language":"PL","entries":[{"key":"A","text":"B"}]}]}"#.as_slice(),
            "duplicated",
        ),
        (
            br#"{"format_version":1,"kind":"lexicon","languages":[{"language":"en","entries":[{"key":"A","plural_category":"few","text":"B"}]}]}"#.as_slice(),
            "plural category",
        ),
        (
            br#"{"format_version":1,"kind":"lexicon","languages":[{"language":"en","entries":[{"key":"A","text":"B","unknown":1}]}]}"#.as_slice(),
            "not valid strict JSON",
        ),
    ] {
        assert_invalid(&archive_with_lexicon(invalid), expected);
    }
}

#[test]
fn planner_blocks_required_navigation_and_skips_optional_unmet_navigation() {
    for (required, expected) in [
        (true, PlanActionKind::Blocked),
        (false, PlanActionKind::Skip),
    ] {
        let pack = ValidatedSolutionPack::from_tar_zst(&archive_with_explore_navigation(required))
            .unwrap();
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
                role_codes: BTreeSet::from(["editor".to_owned(), "viewer".to_owned()]),
                published_record_codes: BTreeSet::new(),
                seed: Default::default(),
            },
        )
        .unwrap();
        assert_eq!(plan.actions.last().unwrap().action, expected);
    }

    let navigation = br#"{"format_version":1,"kind":"explore_navigation","entries":[{"blueprint":"blueprints/product"},{"blueprint":"blueprints/category","visible_to_role_codes":["missing_role"]}]}"#;
    let mut manifest = manifest_value();
    manifest["resources"]["workspace_settings"] = json!([{
        "key": "workspace/explore-navigation",
        "path": "workspace/explore-navigation.json",
        "required": false,
        "sha256": digest(navigation),
    }]);
    let files = [
        ("blueprints/product.yaml", PRODUCT_BLUEPRINT),
        ("blueprints/category.yaml", CATEGORY_BLUEPRINT),
        ("workspace/explore-navigation.json", navigation.as_slice()),
    ];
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
    let action = plan.actions.last().unwrap();
    assert_eq!(action.action, PlanActionKind::Append);
    assert_eq!(action.summary["entries"][1]["outcome"], "skip");
    assert_eq!(
        action.normalized_payload.as_ref().unwrap()["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

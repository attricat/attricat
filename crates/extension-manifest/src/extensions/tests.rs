use super::validation::validate_cell_namespace;
use super::*;

#[test]
fn host_api_ranges_must_accept_the_supported_abi() {
    let mut value = manifest();
    for range in [
        "^1.0",
        ">=1.0.0, <2.0.0",
        "1.0.0",
        "^1.1",
        "^1.2",
        "^1.3",
        "^1.4",
        "^1.5",
        "^1.6",
        "^1.7",
        "^1.8",
        "^1.9",
    ] {
        value.attricat.host_api = range.into();
        assert!(value.validate(SUPPORTED_HOST_API).is_ok(), "{range}");
    }
    for range in [">=1.10.0, <2.0.0", "^2", "<1.0.0"] {
        value.attricat.host_api = range.into();
        assert!(value.validate(SUPPORTED_HOST_API).is_err(), "{range}");
    }
}

#[test]
fn shared_layout_placement_classifier_covers_plan_and_apply_states() {
    let layout = serde_json::json!({
        "version": 1,
        "outlets": {
            "navigation": {
                "order": ["acme.shop:nav"],
                "hidden": [],
                "promoted": ["acme.shop:nav"]
            },
            "record_action": {
                "order": [],
                "hidden": ["acme.shop:hidden"]
            }
        }
    });
    for (contribution, outlet, hidden, promoted, expected) in [
        (
            "acme.shop:nav",
            "navigation",
            false,
            true,
            ExtensionLayoutPlacement::Exact,
        ),
        (
            "acme.shop:hidden",
            "record_action",
            true,
            false,
            ExtensionLayoutPlacement::Exact,
        ),
        (
            "acme.shop:absent",
            "record_action",
            false,
            false,
            ExtensionLayoutPlacement::Absent,
        ),
        (
            "acme.shop:nav",
            "navigation",
            false,
            false,
            ExtensionLayoutPlacement::Conflict,
        ),
        (
            "acme.shop:hidden",
            "navigation",
            true,
            false,
            ExtensionLayoutPlacement::Conflict,
        ),
    ] {
        assert_eq!(
            classify_extension_layout_placement(&layout, contribution, outlet, hidden, promoted,),
            expected
        );
    }

    for malformed in [
        serde_json::json!({
            "version":1,
            "outlets": {
                "navigation": {
                    "order":[],
                    "hidden":[],
                    "promoted":["acme.shop:item"]
                }
            }
        }),
        serde_json::json!({
            "version":1,
            "outlets": {
                "navigation": {
                    "order":[],
                    "hidden":[],
                    "promoted":["acme.shop:item"]
                },
                "record_action": {
                    "order":["acme.shop:item"],
                    "hidden":[]
                }
            }
        }),
    ] {
        assert_eq!(
            classify_extension_layout_placement(
                &malformed,
                "acme.shop:item",
                "record_action",
                false,
                false,
            ),
            ExtensionLayoutPlacement::Conflict
        );
    }
}

fn manifest() -> Manifest {
    serde_json::from_value(serde_json::json!({"manifest_version":1,"name":"Acme","version":"1.2.3","description":"test extension","icons":{"48":"icon.png"},"attricat":{"id":"acme.test","host_api":"^1.0"},"permissions":["network.request"],"host_permissions":[{"id":"acme","matches":["https://api.acme.example/v1/*"],"methods":["GET"]}],"artifacts":[{"id":"server","kind":"server_wasm","path":"server.wasm"}],"configuration":{"version":1,"schema":{"type":"object","required":["url"],"properties":{"url":{"type":"string"}},"additionalProperties":false}},"server":{}})).unwrap()
}
#[test]
fn bounds_tar_metadata_and_trailing_expansion() {
    // A tar end marker followed by highly compressible padding used to
    // leave the decoder unchecked. Exercise a small limit, not a 128MiB
    // allocation, and reject nonzero data after the end marker too.
    for bytes in [vec![0u8; 8192], {
        let mut bytes = vec![0u8; 1024];
        bytes.extend_from_slice(b"hidden trailing data");
        bytes
    }] {
        let compressed = zstd::stream::encode_all(Cursor::new(bytes), 1).unwrap();
        let error = ExtensionPackage::from_tar_zst_with_expanded_limit(&compressed, 4096)
            .err()
            .expect("invalid archive");
        assert!(
            error.to_string().contains("expanded size limit")
                || error.to_string().contains("after the tar end marker")
        );
    }
    // GNU long-name metadata is interpreted by tar before a file entry
    // reaches our regular-file checks.
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::GNULongName);
    header.set_path("././@LongLink").unwrap();
    header.set_size(8192);
    header.set_cksum();
    let mut bytes = header.as_bytes().to_vec();
    bytes.extend_from_slice(&vec![b'a'; 8192]);
    let compressed = zstd::stream::encode_all(Cursor::new(bytes), 1).unwrap();
    assert!(ExtensionPackage::from_tar_zst_with_expanded_limit(&compressed, 4096).is_err());
}

/// A manifest with one native artifact and the given contributions.
fn native_manifest(ui: serde_json::Value) -> Manifest {
    serde_json::from_value(serde_json::json!({
        "manifest_version": 1, "name": "Acme", "version": "1.0.0",
        "description": "native UI", "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.native", "host_api": "^1.0"},
        "permissions": ["client.blueprint_panel", "client.record_tab", "client.attribute_editor"],
        "artifacts": [
            {"id": "ui", "kind": "client_native", "path": "ui.js", "ui_kit": "^1.0"},
            {"id": "page", "kind": "client_frame", "path": "page.js"}
        ],
        "ui": ui
    }))
    .unwrap()
}

fn package(manifest: &serde_json::Value, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let manifest = serde_json::to_vec(manifest).unwrap();
    for (path, bytes) in
        std::iter::once(("manifest.json", manifest.as_slice())).chain(files.iter().copied())
    {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, path, bytes).unwrap();
    }
    zstd::stream::encode_all(Cursor::new(builder.into_inner().unwrap()), 1).unwrap()
}

#[test]
fn frame_artifacts_are_named_client_frame() {
    let artifact = |kind: &str| {
        serde_json::from_value::<Artifact>(
            serde_json::json!({"id": "client", "kind": kind, "path": "client.js"}),
        )
    };
    assert_eq!(
        artifact("client_frame").unwrap().kind,
        ArtifactKind::ClientFrame
    );
    assert!(artifact("client_component").is_err());
}

#[test]
fn native_artifacts_declare_a_supported_ui_kit_and_appear_once() {
    let panel = serde_json::json!([{"id": "panel", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"}]);
    assert!(
        native_manifest(panel.clone())
            .validate(SUPPORTED_HOST_API)
            .is_ok()
    );
    let mut value = native_manifest(panel.clone());
    value.artifacts[0].ui_kit = None;
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.artifacts[0].ui_kit = Some("^2.0".into());
    assert!(
        value
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("matches no UI kit")
    );
    let mut value = native_manifest(panel.clone());
    value.artifacts[1].ui_kit = Some("^1.0".into());
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    let mut value = native_manifest(panel);
    let mut second = value.artifacts[0].clone();
    second.id = "other".into();
    second.path = "other.js".into();
    value.artifacts.push(second);
    assert!(
        value
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("at most one client_native")
    );
    assert_eq!(negotiated_ui_kit("^1.0"), Some(Version::new(1, 0, 0)));
    assert_eq!(negotiated_ui_kit(">=2"), None);
}

#[test]
fn native_mode_follows_the_artifact_and_the_outlet_allowlist() {
    // Native contributions may share an outlet; frames keep one each.
    let value = native_manifest(serde_json::json!([
        {"id": "a", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"},
        {"id": "b", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"},
        {"id": "c", "version": 1, "kind": "panel", "artifact": "page", "outlet": "blueprint_panel"}
    ]));
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    assert_eq!(
        value.rendering_mode(&value.ui[0]),
        Some(RenderingMode::Native)
    );
    assert_eq!(
        value.rendering_mode(&value.ui[2]),
        Some(RenderingMode::Frame)
    );
    let two_frames = native_manifest(serde_json::json!([
        {"id": "a", "version": 1, "kind": "panel", "artifact": "page", "outlet": "blueprint_panel"},
        {"id": "b", "version": 1, "kind": "panel", "artifact": "page", "outlet": "blueprint_panel"}
    ]));
    assert!(two_frames.validate(SUPPORTED_HOST_API).is_err());
    // Routes are frame-only.
    let route = native_manifest(serde_json::json!([
        {"id": "page", "version": 1, "kind": "route", "artifact": "ui", "title": "Page"}
    ]));
    assert!(
        route
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("cannot use a client_native")
    );
    for outlet in [
        UiOutlet::RecordTab,
        UiOutlet::BlueprintAttributeConfiguration,
        UiOutlet::BlueprintDetailPanel,
        UiOutlet::BlueprintPanel,
        UiOutlet::DataHealthCard,
        UiOutlet::ExportMapping,
        UiOutlet::ActionDialog,
        UiOutlet::AttributeEditor,
        UiOutlet::ExtensionConfiguration,
    ] {
        assert!(
            outlet.rendering_modes().contains(&RenderingMode::Native),
            "{outlet:?}"
        );
    }
    for outlet in [
        UiOutlet::Navigation,
        UiOutlet::BlueprintPublishCheck,
        UiOutlet::AuditEventPanel,
    ] {
        assert_eq!(
            outlet.rendering_modes(),
            &[RenderingMode::Frame],
            "{outlet:?}"
        );
    }
}

#[test]
fn attribute_editors_are_native_declarations_with_typed_props() {
    let editor = |artifact: &str, editor: serde_json::Value| {
        native_manifest(serde_json::json!([{
            "id": "formula", "version": 1, "kind": "editor", "artifact": artifact,
            "outlet": "attribute_editor", "title": "Formula", "editor": editor
        }]))
    };
    let declaration = serde_json::json!({"value_types": ["string"], "props": {"rows": {"type": "integer", "minimum": 1, "maximum": 8}}});
    let value = editor("ui", declaration.clone());
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    let declared = value.ui[0].editor.as_ref().unwrap();
    assert!(
        declared
            .validate_props(&serde_json::json!({"rows": 3}))
            .is_ok()
    );
    assert!(
        declared
            .validate_props(&serde_json::json!({"rows": 9}))
            .is_err()
    );
    assert!(
        declared
            .validate_props(&serde_json::json!({"other": 1}))
            .is_err()
    );
    // An editor is always native.
    assert!(
        editor("page", declaration)
            .validate(SUPPORTED_HOST_API)
            .is_err()
    );
    assert!(
        editor("ui", serde_json::json!({"value_types": ["relationship"]}))
            .validate(SUPPORTED_HOST_API)
            .is_err()
    );
    let mut missing = editor("ui", serde_json::json!({"value_types": ["string"]}));
    missing.ui[0].editor = None;
    assert!(missing.validate(SUPPORTED_HOST_API).is_err());
    let mut ungranted = editor("ui", serde_json::json!({"value_types": ["string"]}));
    ungranted
        .permissions
        .retain(|item| item != "client.attribute_editor");
    assert!(ungranted.validate(SUPPORTED_HOST_API).is_err());
    // Other kinds cannot declare an editor.
    let mut panel = native_manifest(serde_json::json!([
        {"id": "a", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"}
    ]));
    panel.ui[0].editor = value.ui[0].editor.clone();
    assert!(panel.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn configuration_editors_are_one_native_panel_over_a_declared_schema() {
    let with_editor = |ui: serde_json::Value| {
        let mut manifest = native_manifest(ui);
        manifest.configuration = Some(
            serde_json::from_value(serde_json::json!({
                "version": 1,
                "schema": {"type": "object", "properties": {"region": {"type": "string"}}}
            }))
            .unwrap(),
        );
        manifest
    };
    let editor = |artifact: &str| {
        serde_json::json!({
            "id": "settings", "version": 1, "kind": "panel", "artifact": artifact,
            "outlet": "extension_configuration"
        })
    };
    // It needs no capability: it only proposes what could be typed as JSON.
    assert!(
        with_editor(serde_json::json!([editor("ui")]))
            .validate(SUPPORTED_HOST_API)
            .is_ok()
    );
    assert!(UiOutlet::ExtensionConfiguration.blueprint_view().is_none());
    // Always native, one per extension, a panel, version 1.
    let invalid = [
        serde_json::json!([editor("page")]),
        serde_json::json!([editor("ui"), {
            "id": "more", "version": 1, "kind": "panel", "artifact": "ui",
            "outlet": "extension_configuration"
        }]),
        serde_json::json!([{
            "id": "settings", "version": 1, "kind": "embedded", "artifact": "ui",
            "outlet": "extension_configuration"
        }]),
        serde_json::json!([{
            "id": "settings", "version": 2, "kind": "panel", "artifact": "ui",
            "outlet": "extension_configuration"
        }]),
    ];
    for ui in invalid {
        assert!(
            with_editor(ui.clone())
                .validate(SUPPORTED_HOST_API)
                .is_err(),
            "{ui}"
        );
    }
    // There must be a configuration to edit.
    assert!(
        native_manifest(serde_json::json!([editor("ui")]))
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("requires a configuration schema")
    );
}

#[test]
fn form_assists_watch_and_propose_fields_through_a_declared_command() {
    let assist = |contribution: serde_json::Value| {
        let mut manifest = native_manifest(serde_json::json!([contribution]));
        manifest.permissions.push(FORM_ASSIST_CAPABILITY.into());
        manifest.permissions.push("client.commands".into());
        manifest.artifacts.push(
            serde_json::from_value(
                serde_json::json!({"id": "server", "kind": "server_wasm", "path": "server.wasm"}),
            )
            .unwrap(),
        );
        manifest.server = Some(
            serde_json::from_value(serde_json::json!({"commands": [{
                "id": "propose", "handler": "propose",
                "request_schema": {"type": "object"}, "response_schema": {"type": "object"}
            }]}))
            .unwrap(),
        );
        manifest
    };
    let valid = serde_json::json!({
        "id": "customer_price", "version": 1, "kind": "form_assist", "outlet": "record_form", "view": "detail",
        "when": {"blueprints": ["order_line"]},
        "form_assist": {"command": "propose", "watch": ["item", "quantity"], "proposes": ["unit_price_net"]}
    });
    let manifest = assist(valid.clone());
    manifest.validate(SUPPORTED_HOST_API).unwrap();
    assert_eq!(
        manifest.ui[0].form_assist.as_ref().unwrap().proposes,
        ["unit_price_net"]
    );

    let with = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut contribution = valid.clone();
        change(&mut contribution);
        assist(contribution).validate(SUPPORTED_HOST_API)
    };
    let codes = |count: usize| {
        serde_json::Value::from(
            (0..count)
                .map(|index| format!("field_{index}"))
                .collect::<Vec<_>>(),
        )
    };
    type Change<'a> = &'a dyn Fn(&mut serde_json::Value);
    let invalid: [(&str, Change); 9] = [
        ("no view", &|value| {
            value.as_object_mut().unwrap().remove("view");
        }),
        ("table view", &|value| value["view"] = "table".into()),
        ("other condition", &|value| {
            value["when"]["min_records"] = 1.into()
        }),
        ("no watch", &|value| {
            value["form_assist"]["watch"] = serde_json::json!([])
        }),
        ("too many proposals", &|value| {
            value["form_assist"]["proposes"] = codes(17)
        }),
        ("repeated code", &|value| {
            value["form_assist"]["watch"] = serde_json::json!(["item", "item"])
        }),
        ("undeclared command", &|value| {
            value["form_assist"]["command"] = "missing".into()
        }),
        ("artifact", &|value| value["artifact"] = "ui".into()),
        ("other outlet", &|value| {
            value["outlet"] = "record_action".into()
        }),
    ];
    for (case, change) in invalid {
        assert!(with(change).is_err(), "{case}");
    }
    assert!(with(&|value| value["form_assist"]["proposes"] = codes(16)).is_ok());
    // The blueprint's detail view decides where it runs; `when` may
    // still narrow it by blueprint code.
    assert!(
        with(&|value| {
            value.as_object_mut().unwrap().remove("when");
        })
        .is_ok()
    );
    assert!(with(&|value| value["when"]["blueprints"] = serde_json::json!([])).is_ok());

    let mut ungranted = assist(valid.clone());
    ungranted
        .permissions
        .retain(|item| item != FORM_ASSIST_CAPABILITY);
    assert!(ungranted.validate(SUPPORTED_HOST_API).is_err());
    let mut undeclared = assist(valid);
    undeclared.ui[0].form_assist = None;
    assert!(undeclared.validate(SUPPORTED_HOST_API).is_err());
    // Other kinds cannot declare a form assist.
    let mut panel = native_manifest(serde_json::json!([
        {"id": "a", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"}
    ]));
    panel.ui[0].form_assist = manifest.ui[0].form_assist.clone();
    assert!(panel.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn native_archives_record_the_ui_kit_they_were_built_against() {
    let manifest = serde_json::json!({
        "manifest_version": 1, "name": "Acme", "version": "1.0.0",
        "description": "native UI", "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.native", "host_api": "^1.0"},
        "permissions": ["client.blueprint_panel"],
        "artifacts": [{"id": "ui", "kind": "client_native", "path": "ui.js", "ui_kit": "^1.0"}],
        "ui": [{"id": "panel", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"}]
    });
    let ok = package(
        &manifest,
        &[
            ("ui.js", b"export {}"),
            ("ui.js.build.json", br#"{"ui_kit":"1.0.0"}"#),
        ],
    );
    assert!(ExtensionPackage::from_tar_zst(&ok).is_ok());
    let missing = package(&manifest, &[("ui.js", b"export {}")]);
    assert!(
        ExtensionPackage::from_tar_zst(&missing)
            .err()
            .unwrap()
            .to_string()
            .contains("build record")
    );
    let newer = package(
        &manifest,
        &[
            ("ui.js", b"export {}"),
            ("ui.js.build.json", br#"{"ui_kit":"1.4.0"}"#),
        ],
    );
    assert!(
        ExtensionPackage::from_tar_zst(&newer)
            .err()
            .unwrap()
            .to_string()
            .contains("built against UI kit 1.4.0")
    );
}

#[test]
fn validates_contract_boundaries() {
    let value = manifest();
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    let mut invalid = value.clone();
    invalid.attricat.host_api = "^2".into();
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());
    invalid = value.clone();
    invalid.host_permissions[0].matches = vec!["https://127.0.0.1/*".into()];
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());
    invalid = value.clone();
    invalid.host_permissions[0].matches = vec!["https://224.0.0.1/*".into()];
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());
    invalid = value;
    invalid.permissions.clear();
    invalid.optional_permissions = vec!["network.request".into()];
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());
}
#[test]
fn ui_contribution_stable_key_enforces_combined_length_boundary() {
    let mut value = manifest();
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    value.ui.push(UiContribution {
        id: "b".repeat(128),
        version: 1,
        kind: UiContributionKind::Embedded,
        artifact: Some("client".into()),
        route: None,
        outlet: Some(UiOutlet::Navigation),
        view: UiOutlet::Navigation.blueprint_view(),
        title: None,
        invoke: None,
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    value.attricat.id = "a".repeat(127);
    assert_eq!(
        format!("{}:{}", value.attricat.id, value.ui[0].id).len(),
        256
    );
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    value.attricat.id = "a".repeat(128);
    assert_eq!(
        format!("{}:{}", value.attricat.id, value.ui[0].id).len(),
        257
    );
    let error = value.validate(SUPPORTED_HOST_API).unwrap_err();
    assert!(error.to_string().contains("layout key limit"));

    let mut invalid_contribution = value.clone();
    invalid_contribution.attricat.id = "acme.test".into();
    invalid_contribution.ui[0].id = "b".repeat(129);
    assert!(
        invalid_contribution
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("UI contribution id")
    );
    let mut invalid_extension = value;
    invalid_extension.attricat.id = "a".repeat(129);
    assert!(
        invalid_extension
            .validate(SUPPORTED_HOST_API)
            .unwrap_err()
            .to_string()
            .contains("attricat.id")
    );
}

#[test]
fn event_handlers_require_subscription_capability_and_versioned_types() {
    let mut value = manifest();
    value.permissions.push("events.subscribe".into());
    value.server.as_mut().unwrap().event_handlers = vec![EventHandler {
        id: "on-record".into(),
        event_types: vec!["record.updated.v1".into()],
        handler: "handle-event".into(),
        debounce_ms: None,
        max_wait_ms: None,
    }];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value
        .permissions
        .retain(|permission| permission != "events.subscribe");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.permissions.push("events.subscribe".into());
    value.server.as_mut().unwrap().event_handlers[0].event_types = vec!["record.updated".into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn validates_event_contracts_and_requires_scoped_capabilities() {
    let mut value = manifest();
    value.permissions.push("events.emit".into());
    value.event_contracts.exports.push(EventContractExport {
        id: "inventory.changed".into(),
        version: "1.0.0".into(),
        event_type: "plugin.acme.test.inventory_changed.v1".into(),
        schema: serde_json::json!({"type":"object","required":["sku"]}),
        max_payload_bytes: 1024,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.event_contracts.exports[0].event_type = "plugin.other.changed.v1".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.event_contracts.exports[0].event_type = "plugin.acme.test.inventory_changed.v1".into();
    value
        .permissions
        .retain(|permission| permission != "events.emit");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn validates_versioned_attribute_type_contracts() {
    let mut value = manifest();
    value.attribute_types = vec![ExtensionAttributeType {
        id: "money".into(),
        version: "1.0.0".into(),
        primitive: "number".into(),
        value_schema: Some(serde_json::json!({ "minimum": 0 })),
        configuration_schema: Some(serde_json::json!({
            "type": "object",
            "properties": { "currency": { "type": "string" } },
            "required": ["currency"]
        })),
    }];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.attribute_types.push(ExtensionAttributeType {
        id: "money".into(),
        version: "2.0.0".into(),
        primitive: "number".into(),
        value_schema: None,
        configuration_schema: None,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.attribute_types[1].version = "1.0.0".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.attribute_types.pop();
    value.attribute_types[0].primitive = "relationship".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.attribute_types[0].primitive = "json".into();
    value.attribute_types[0].version = "not-semver".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn operations_require_bounded_object_contracts() {
    let mut value = manifest();
    value.server.as_mut().unwrap().operations = vec![ServerOperation {
        id: "import-records".into(),
        handler: "import-records".into(),
        request_schema: serde_json::json!({"type":"object"}),
        max_request_bytes: 1024,
        max_checkpoint_bytes: 1024,
        interactive: None,
    }];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    value.server.as_mut().unwrap().operations[0].request_schema = serde_json::json!([]);
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

fn interactive_manifest() -> Manifest {
    serde_json::from_value(serde_json::json!({
            "manifest_version": 1,
            "name": "Documents",
            "version": "1.0.0",
            "description": "Selection documents",
            "icons": {"48": "icon.png"},
            "attricat": {"id": "acme.documents", "host_api": ">=1.0.0, <2.0.0"},
            "permissions": [
                "attricat.read",
                "attricat.annotations.write",
                "artifacts.write",
                "client.explorer_bulk_action",
                "client.action_dialog",
                "client.operations.start",
                "client.operations.read"
            ],
            "artifacts": [
                {"id": "server", "kind": "server_wasm", "path": "server.wasm"},
                {"id": "client", "kind": "client_frame", "path": "client.js"}
            ],
            "server": {"operations": [{
                "id": "generate",
                "handler": "generate",
                "request_schema": {"type": "object"},
                "interactive": {"version": 1, "max_selection": 50}
            }]},
            "ui": [
                {"id": "bulk", "version": 1, "kind": "action", "outlet": "explorer_bulk_action", "view": "table", "title": "Generate documents", "invoke": {"dialog": "dialog"}},
                {"id": "dialog", "version": 1, "kind": "dialog", "artifact": "client", "outlet": "action_dialog", "title": "Generate"}
            ]
        }))
        .unwrap()
}

#[test]
fn interactive_operations_and_dialog_actions_validate_their_contract() {
    let value = interactive_manifest();
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    let mut invalid = value.clone();
    invalid
        .permissions
        .retain(|permission| permission != "client.operations.start");
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());

    invalid = value.clone();
    invalid.server.as_mut().unwrap().operations[0]
        .interactive
        .as_mut()
        .unwrap()
        .max_selection = MAX_INTERACTIVE_SELECTION + 1;
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());

    invalid = value.clone();
    invalid.ui[0].version = 2;
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());

    invalid = value.clone();
    invalid.ui[1].title = None;
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());

    invalid = value.clone();
    invalid.ui[1].kind = UiContributionKind::Embedded;
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());

    invalid = value;
    invalid
        .permissions
        .retain(|permission| permission != "client.action_dialog");
    assert!(invalid.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn only_toolbar_and_bulk_actions_are_placed_on_every_blueprint() {
    let mut value = interactive_manifest();
    value.ui[0].placement = Some(ContributionPlacement::EveryBlueprint);
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    let mut dialog = interactive_manifest();
    dialog.ui[1].placement = Some(ContributionPlacement::EveryBlueprint);
    assert!(dialog.validate(SUPPORTED_HOST_API).is_err());

    value.permissions.push("client.explorer_row_action".into());
    value.ui[0].outlet = Some(UiOutlet::ExplorerRowAction);
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.ui[0].placement = None;
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
}

#[test]
fn a_dialog_may_accept_files_the_extension_can_take() {
    let mut value = interactive_manifest();
    value.ui[1].accepts = vec!["text/csv".into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value
        .permissions
        .extend(["client.files.upload".into(), "artifacts.read".into()]);
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    value.ui[1].accepts = vec!["CSV".into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn field_notes_come_from_a_declared_command_and_reach_badge_actions() {
    let mut value = interactive_manifest();
    value
        .permissions
        .extend(["client.record_field_notes".into(), "client.commands".into()]);
    value.server.as_mut().unwrap().commands.push(ServerCommand {
        id: "describe-fields".into(),
        handler: "describe-fields".into(),
        request_schema: serde_json::json!({"type":"object"}),
        response_schema: serde_json::json!({"type":"object"}),
        max_request_bytes: 1024,
        max_response_bytes: 1024,
    });
    value.record_field_notes = Some(RecordFieldNotes {
        version: RECORD_FIELD_NOTES_VERSION,
        source: FieldNotesSource::Command("describe-fields".into()),
    });
    value.ui.push(UiContribution {
        id: "explain".into(),
        version: 1,
        kind: UiContributionKind::Action,
        artifact: None,
        outlet: Some(UiOutlet::RecordAttributeAction),
        view: UiOutlet::RecordAttributeAction.blueprint_view(),
        route: None,
        title: Some("Explain".into()),
        invoke: Some(ActionInvocation::Dialog("dialog".into())),
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    assert!(
        value.validate(SUPPORTED_HOST_API).is_ok(),
        "{:?}",
        value.validate(SUPPORTED_HOST_API)
    );

    let invalid = |change: &dyn Fn(&mut Manifest)| {
        let mut manifest = value.clone();
        change(&mut manifest);
        manifest.validate(SUPPORTED_HOST_API).is_err()
    };
    assert!(invalid(&|m| m
        .record_field_notes
        .as_mut()
        .unwrap()
        .version = 2));
    assert!(invalid(&|m| {
        m.record_field_notes.as_mut().unwrap().source = FieldNotesSource::Command("missing".into());
    }));
    assert!(invalid(&|m| m
        .permissions
        .retain(|permission| permission != "client.record_field_notes")));
    // A badge action is unreachable without the notes that show badges.
    assert!(invalid(&|m| m.record_field_notes = None));
    // A client source names a client component artifact.
    assert!(!invalid(&|m| {
        m.record_field_notes.as_mut().unwrap().source = FieldNotesSource::Client("client".into());
    }));
    assert!(invalid(&|m| {
        m.record_field_notes.as_mut().unwrap().source = FieldNotesSource::Client("server".into());
    }));
    let parsed: Manifest = serde_json::from_value(serde_json::json!({
        "manifest_version": 1, "name": "N", "version": "1.0.0", "description": "D",
        "icons": {"48": "i.png"}, "attricat": {"id": "acme.notes", "host_api": "^1.0"},
        "permissions": [], "artifacts": [],
        "record_field_notes": {"version": 1, "source": {"command": "describe-fields"}}
    }))
    .unwrap();
    assert_eq!(
        parsed.record_field_notes.unwrap().source,
        FieldNotesSource::Command("describe-fields".into())
    );
}

#[test]
fn actions_declare_conditions_confirmations_icons_operations_and_translations() {
    let mut value = interactive_manifest();
    value.ui[0].when = Some(ActionCondition {
        blueprints: vec!["product".into()],
        min_records: Some(1),
        max_records: Some(10),
        requires_write: true,
        has_tags: vec!["checked".into()],
        missing_tags: vec!["archived".into()],
    });
    value.ui[0].confirm = Some(ActionConfirmation {
        message: "Generate documents for the selection?".into(),
        destructive: false,
    });
    value.ui[0].icon = Some("file".into());
    value.ui[0].translations.insert(
        "pl".into(),
        ContributionTranslation {
            title: "Generuj dokumenty…".into(),
        },
    );
    value.ui[0].invoke = Some(ActionInvocation::Operation(OperationInvocation {
        id: "generate".into(),
        input: serde_json::json!({}),
    }));
    assert!(
        value.validate(SUPPORTED_HOST_API).is_ok(),
        "{:?}",
        value.validate(SUPPORTED_HOST_API)
    );
    // A dialog may be translated; it has a title.
    value.ui[1].translations.insert(
        "pt-BR".into(),
        ContributionTranslation {
            title: "Gerar".into(),
        },
    );
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    let invalid = |change: &dyn Fn(&mut Manifest)| {
        let mut manifest = value.clone();
        change(&mut manifest);
        manifest.validate(SUPPORTED_HOST_API).is_err()
    };
    assert!(invalid(
        &|m| m.ui[0].when.as_mut().unwrap().min_records = Some(11)
    ));
    assert!(invalid(
        &|m| m.ui[0].when.as_mut().unwrap().max_records = Some(51)
    ));
    assert!(invalid(
        &|m| m.ui[0].confirm.as_mut().unwrap().message = " ".into()
    ));
    assert!(invalid(&|m| m.ui[0].icon = Some("rocket".into())));
    assert!(invalid(&|m| {
        m.ui[0].translations.insert(
            "Polish".into(),
            ContributionTranslation { title: "x".into() },
        );
    }));
    assert!(invalid(&|m| {
        m.ui[0].invoke = Some(ActionInvocation::Operation(OperationInvocation {
            id: "missing".into(),
            input: serde_json::json!({}),
        }));
    }));
    assert!(invalid(&|m| m
        .permissions
        .retain(|permission| permission != "client.operations.start")));
    // Only actions declare conditions, confirmations and icons.
    assert!(invalid(&|m| m.ui[1].icon = Some("file".into())));
    let parsed: ActionInvocation =
        serde_json::from_value(serde_json::json!({"operation": {"id": "generate"}})).unwrap();
    assert_eq!(
        parsed,
        ActionInvocation::Operation(OperationInvocation {
            id: "generate".into(),
            input: serde_json::json!({}),
        })
    );
}

#[test]
fn actions_are_host_rendered_and_invoke_what_the_extension_declares() {
    let mut value = interactive_manifest();
    value.permissions.extend([
        "client.commands".into(),
        "client.explorer_row_action".into(),
    ]);
    value.server.as_mut().unwrap().commands.push(ServerCommand {
        id: "check".into(),
        handler: "check".into(),
        request_schema: serde_json::json!({"type":"object"}),
        response_schema: serde_json::json!({"type":"object"}),
        max_request_bytes: 1024,
        max_response_bytes: 1024,
    });
    let action = |id: &str, outlet: UiOutlet, invoke: ActionInvocation| UiContribution {
        id: id.into(),
        version: 1,
        kind: UiContributionKind::Action,
        artifact: None,
        view: outlet.blueprint_view(),
        outlet: Some(outlet),
        route: None,
        title: Some("Check".into()),
        invoke: Some(invoke),
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    };
    // Several actions may share an outlet; each invokes one thing.
    value.ui.push(action(
        "check-bulk",
        UiOutlet::ExplorerBulkAction,
        ActionInvocation::Command("check".into()),
    ));
    value.ui.push(action(
        "open-row",
        UiOutlet::ExplorerRowAction,
        ActionInvocation::Dialog("dialog".into()),
    ));
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    let invalid = |change: &dyn Fn(&mut Manifest)| {
        let mut manifest = value.clone();
        change(&mut manifest);
        manifest.validate(SUPPORTED_HOST_API).is_err()
    };
    let last = |manifest: &mut Manifest| manifest.ui.len() - 1;
    // Every record and Explorer action names the blueprint view it
    // belongs to, and only that one.
    for outlet in [
        UiOutlet::RecordAction,
        UiOutlet::RecordHeaderAction,
        UiOutlet::ExplorerRowAction,
        UiOutlet::ExplorerBulkAction,
        UiOutlet::ExplorerAction,
    ] {
        let mut placed = value.clone();
        let permission = format!(
            "client.{}",
            serde_json::to_value(&outlet).unwrap().as_str().unwrap()
        );
        if !placed.permissions.contains(&permission) {
            placed.permissions.push(permission);
        }
        placed.ui.push(action(
            "placed",
            outlet.clone(),
            ActionInvocation::Command("check".into()),
        ));
        let result = placed.validate(SUPPORTED_HOST_API);
        assert!(result.is_ok(), "{outlet:?} {result:?}");
        let index = last(&mut placed);
        let expected = outlet.blueprint_view().unwrap();
        for view in [
            None,
            Some(if expected == ContributionView::Detail {
                ContributionView::Table
            } else {
                ContributionView::Detail
            }),
        ] {
            let mut wrong = placed.clone();
            wrong.ui[index].view = view;
            assert!(
                wrong.validate(SUPPORTED_HOST_API).is_err(),
                "{outlet:?} {view:?}"
            );
        }
    }
    // A field-note action is reached from its badge, on any blueprint.
    assert!(invalid(&|m| {
        m.ui.push(action(
            "badge",
            UiOutlet::RecordAttributeAction,
            ActionInvocation::Command("check".into()),
        ));
        let index = last(m);
        m.ui[index].view = Some(ContributionView::Detail);
    }));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].artifact = Some("client".into());
    }));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].invoke = None;
    }));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].title = Some("x".repeat(MAX_ACTION_TITLE_CHARS + 1));
    }));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].invoke = Some(ActionInvocation::Dialog("bulk".into()));
    }));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].invoke = Some(ActionInvocation::Command("missing".into()));
    }));
    assert!(invalid(&|m| m
        .permissions
        .retain(|permission| permission != "client.commands")));
    assert!(invalid(&|m| {
        let index = last(m);
        m.ui[index].outlet = Some(UiOutlet::RecordTab);
    }));
    // Only actions declare what they invoke.
    assert!(invalid(
        &|m| m.ui[1].invoke = Some(ActionInvocation::Dialog("dialog".into()))
    ));
}

#[test]
fn validates_record_tabs() {
    let mut value = manifest();
    value.permissions.push("client.record_tab".into());
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    let tab = |id: &str| UiContribution {
        id: id.into(),
        version: 1,
        kind: UiContributionKind::Tab,
        artifact: Some("client".into()),
        outlet: Some(UiOutlet::RecordTab),
        view: UiOutlet::RecordTab.blueprint_view(),
        route: None,
        title: Some("Stock".into()),
        invoke: None,
        when: Some(ActionCondition {
            blueprints: vec!["product".into()],
            ..ActionCondition::default()
        }),
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: Some("tag".into()),
        translations: BTreeMap::from([(
            "pl".into(),
            ContributionTranslation {
                title: "Stany".into(),
            },
        )]),
        cell: None,
        editor: None,
        form_assist: None,
    };
    // An extension may add several tabs, up to its limit.
    value.ui.push(tab("stock"));
    value.ui.push(tab("pricing"));
    assert!(
        value.validate(SUPPORTED_HOST_API).is_ok(),
        "{:?}",
        value.validate(SUPPORTED_HOST_API)
    );

    let invalid = |change: &dyn Fn(&mut Manifest)| {
        let mut manifest = value.clone();
        change(&mut manifest);
        manifest.validate(SUPPORTED_HOST_API).is_err()
    };
    assert!(invalid(&|m| m.ui.push(tab("third"))));
    assert!(invalid(&|m| m
        .permissions
        .retain(|permission| permission != "client.record_tab")));
    assert!(invalid(&|m| m.ui[0].title = None));
    assert!(invalid(
        &|m| m.ui[0].title = Some("x".repeat(MAX_RECORD_TAB_TITLE_CHARS + 1))
    ));
    assert!(invalid(&|m| {
        m.ui[0].translations.insert(
            "de".into(),
            ContributionTranslation {
                title: "x".repeat(MAX_RECORD_TAB_TITLE_CHARS + 1),
            },
        );
    }));
    assert!(invalid(&|m| m.ui[0].artifact = None));
    assert!(invalid(&|m| m.ui[0].icon = Some("rocket".into())));
    assert!(invalid(
        &|m| m.ui[0].invoke = Some(ActionInvocation::Command("check".into()))
    ));
    assert!(invalid(&|m| {
        m.ui[0].when.as_mut().unwrap().requires_write = true;
    }));
    assert!(invalid(&|m| {
        m.ui[0].when.as_mut().unwrap().max_records = Some(1);
    }));
    assert!(invalid(&|m| m.ui[0].outlet = Some(UiOutlet::Navigation)));
    assert!(invalid(&|m| m.ui[0].kind = UiContributionKind::Embedded));
}

#[test]
fn validates_navigation_targets() {
    let mut value = manifest();
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    value.ui = vec![
        UiContribution {
            id: "workbench".into(),
            version: 1,
            kind: UiContributionKind::Route,
            artifact: Some("client".into()),
            outlet: None,
            view: None,
            route: None,
            title: Some("Workbench".into()),
            invoke: None,
            when: None,
            confirm: None,
            accepts: Vec::new(),
            placement: None,
            icon: None,
            translations: BTreeMap::new(),
            cell: None,
            editor: None,
            form_assist: None,
        },
        UiContribution {
            id: "workbench-nav".into(),
            version: 1,
            kind: UiContributionKind::Navigation,
            artifact: None,
            outlet: None,
            view: None,
            route: Some("workbench".into()),
            title: Some("Workbench".into()),
            invoke: None,
            when: None,
            confirm: None,
            accepts: Vec::new(),
            placement: None,
            icon: None,
            translations: BTreeMap::new(),
            cell: None,
            editor: None,
            form_assist: None,
        },
    ];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.ui[1].route = Some("missing".into());
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.ui[1].route = Some("workbench".into());
    value.ui[0].kind = UiContributionKind::Embedded;
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn rejects_capabilities_and_declarations_the_host_does_not_implement() {
    for capability in [
        "client.confirmation",
        "client.download",
        "client.external_navigation",
        "client.files.read",
        "client.search",
        "client.live_updates",
        "client.clipboard",
        "client.theme.read",
        "client.locale.read",
    ] {
        let mut value = manifest();
        value.permissions.push(capability.into());
        assert!(value.validate(SUPPORTED_HOST_API).is_err(), "{capability}");
    }
}

#[test]
fn validates_webhooks() {
    let webhook = |id: &str| Webhook {
        id: id.into(),
        title: "Orders".into(),
        max_body_bytes: DEFAULT_WEBHOOK_BODY_BYTES,
    };
    let mut value = manifest();
    value
        .server
        .as_mut()
        .unwrap()
        .webhooks
        .push(webhook("orders"));
    assert!(
        value.validate(SUPPORTED_HOST_API).is_err(),
        "needs the capability"
    );
    value.permissions.push(WEBHOOKS_RECEIVE_CAPABILITY.into());
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value
        .server
        .as_mut()
        .unwrap()
        .webhooks
        .push(webhook("orders"));
    assert!(value.validate(SUPPORTED_HOST_API).is_err(), "duplicate id");
    value.server.as_mut().unwrap().webhooks.pop();
    value.server.as_mut().unwrap().webhooks[0].max_body_bytes = MAX_WEBHOOK_BODY_BYTES + 1;
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.server.as_mut().unwrap().webhooks[0].max_body_bytes = MAX_WEBHOOK_BODY_BYTES;
    value.server.as_mut().unwrap().webhooks[0].title = " ".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.server.as_mut().unwrap().webhooks[0] = webhook("bad id");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());

    let mut raw = serde_json::to_value(manifest()).unwrap();
    raw["server"] = serde_json::json!({"webhooks": [{"id": "orders", "title": "Orders"}]});
    let parsed: Manifest = serde_json::from_value(raw).unwrap();
    assert_eq!(
        parsed.server.unwrap().webhooks[0].max_body_bytes,
        DEFAULT_WEBHOOK_BODY_BYTES
    );
}

#[test]
fn validates_secret_declarations() {
    let secret = |name: &str| SecretDeclaration {
        name: name.into(),
        title: "API key".into(),
        description: None,
        required: true,
    };
    let mut value = manifest();
    fn secrets(value: &mut Manifest) -> &mut Vec<SecretDeclaration> {
        &mut value.server.as_mut().unwrap().secrets
    }
    secrets(&mut value).push(secret("api-key"));
    assert!(
        value.validate(SUPPORTED_HOST_API).is_err(),
        "needs the capability"
    );
    value.permissions.push(SECRETS_READ_CAPABILITY.into());
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    secrets(&mut value).push(secret("api-key"));
    assert!(
        value.validate(SUPPORTED_HOST_API).is_err(),
        "duplicate name"
    );
    secrets(&mut value).pop();
    secrets(&mut value)[0].title = " ".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err(), "blank title");
    secrets(&mut value)[0] = secret("bad name");
    assert!(value.validate(SUPPORTED_HOST_API).is_err(), "bad name");
    secrets(&mut value)[0] = secret(&"a".repeat(MAX_SECRET_NAME_BYTES + 1));
    assert!(value.validate(SUPPORTED_HOST_API).is_err(), "long name");
    secrets(&mut value)[0] = secret("api-key");
    secrets(&mut value)[0].description = Some(String::new());
    assert!(
        value.validate(SUPPORTED_HOST_API).is_err(),
        "empty description"
    );
    *secrets(&mut value) = (0..=MAX_SECRET_DECLARATIONS)
        .map(|index| secret(&format!("key-{index}")))
        .collect();
    assert!(value.validate(SUPPORTED_HOST_API).is_err(), "too many");

    let mut raw = serde_json::to_value(manifest()).unwrap();
    raw["permissions"] = serde_json::json!(["network.request", SECRETS_READ_CAPABILITY]);
    raw["server"] = serde_json::json!({"secrets": [{"name": "api-key", "title": "API key"}]});
    let parsed: Manifest = serde_json::from_value(raw).unwrap();
    assert!(!parsed.server.unwrap().secrets[0].required);
}

#[test]
fn a_cell_id_names_one_extension() {
    for (extension, cell, valid) in [
        ("acme", "acme.amount", true),
        ("acme.foo", "acme.foo.amount", true),
        (
            "attricat-extension-example",
            "attricat-extension-example.amount",
            true,
        ),
        ("acme", "amount", false),
        ("acme", "acme.", false),
        ("acme", "acme-amount", false),
        ("acme", "other.amount", false),
        // This would also be `acme.foo`'s cell `bar`.
        ("acme", "acme.foo.bar", false),
        // The host resolves these as built-in renderers.
        ("attricat", "attricat.amount", false),
        ("attricat.x", "attricat.x.amount", false),
    ] {
        assert_eq!(
            validate_cell_namespace(extension, cell).is_ok(),
            valid,
            "{extension} {cell}"
        );
    }
}

#[test]
fn recognizes_artifact_stream_capabilities() {
    let mut value = manifest();
    value.permissions = vec![
        "network.request".into(),
        "artifacts.read".into(),
        "artifacts.write".into(),
    ];
    assert!(
        value.validate(SUPPORTED_HOST_API).is_ok(),
        "{:?}",
        value.validate(SUPPORTED_HOST_API)
    );
    value.permissions[2] = "artifacts.execute".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn validates_mediated_capabilities_and_matching_placement() {
    let mut value = manifest();
    value.permissions.push("client.explorer_action".into());
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    value.ui.push(UiContribution {
        id: "explorer-dialog".into(),
        version: 1,
        kind: UiContributionKind::Dialog,
        artifact: Some("client".into()),
        outlet: Some(UiOutlet::ActionDialog),
        view: UiOutlet::ActionDialog.blueprint_view(),
        route: None,
        title: Some("Explore".into()),
        invoke: None,
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    value.permissions.push("client.action_dialog".into());
    value.ui.push(UiContribution {
        id: "explorer-action".into(),
        version: 1,
        kind: UiContributionKind::Action,
        artifact: None,
        outlet: Some(UiOutlet::ExplorerAction),
        view: UiOutlet::ExplorerAction.blueprint_view(),
        route: None,
        title: Some("Explore".into()),
        invoke: Some(ActionInvocation::Dialog("explorer-dialog".into())),
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    // A toolbar action names no records, so it cannot require write access.
    value.ui[1].when = Some(ActionCondition {
        requires_write: true,
        ..ActionCondition::default()
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.ui[1].when = None;
    value
        .permissions
        .retain(|permission| permission != "client.explorer_action");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn validates_declarative_cells() {
    let mut value = manifest();
    value.permissions.push("client.explorer_table_cell".into());
    let cell = || -> CellDeclaration {
        serde_json::from_value(serde_json::json!({
                "value_types": ["number", "integer"],
                "props": {
                    "precision": {"type": "integer", "minimum": 0, "maximum": 4},
                    "unit": {"type": "string", "max_length": 8}
                },
                "display": {"type": "number", "precision": {"prop": "precision"}, "unit": {"prop": "unit"}}
            }))
            .unwrap()
    };
    value.ui.push(UiContribution {
        id: "acme.test.amount".into(),
        version: 1,
        kind: UiContributionKind::Cell,
        artifact: None,
        outlet: Some(UiOutlet::ExplorerTableCell),
        view: UiOutlet::ExplorerTableCell.blueprint_view(),
        route: None,
        title: None,
        invoke: None,
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: Some(cell()),
        editor: None,
        form_assist: None,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    // Several cells may share the outlet.
    let mut second = value.ui[0].clone();
    second.id = "acme.test.other".into();
    second.cell = Some(
        serde_json::from_value(serde_json::json!({
            "value_types": ["number"],
            "display": {"type": "number", "precision": 2, "unit": "EUR"}
        }))
        .unwrap(),
    );
    value.ui.push(second);
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());

    let rejects = |change: &dyn Fn(&mut UiContribution)| {
        let mut changed = value.clone();
        change(&mut changed.ui[0]);
        assert!(changed.validate(SUPPORTED_HOST_API).is_err());
    };
    rejects(&|cell| cell.cell = None);
    rejects(&|cell| cell.artifact = Some("client".into()));
    rejects(&|cell| cell.title = Some("Amount".into()));
    rejects(&|cell| cell.cell.as_mut().unwrap().value_types = vec!["string".into()]);
    rejects(&|cell| {
        cell.cell.as_mut().unwrap().props.insert(
            "precision".into(),
            CellProp::Integer {
                minimum: Some(0),
                maximum: Some(99),
            },
        );
    });
    rejects(&|cell| {
        cell.cell.as_mut().unwrap().display = CellDisplay::Number {
            precision: Some(CellSetting::Prop(CellPropReference {
                prop: "missing".into(),
            })),
            unit: None,
        };
    });
    rejects(&|cell| {
        cell.cell.as_mut().unwrap().display = CellDisplay::Number {
            precision: None,
            unit: Some(CellSetting::Value("a unit far too long".into())),
        };
    });
    let mut without_permission = value.clone();
    without_permission.permissions.clear();
    assert!(without_permission.validate(SUPPORTED_HOST_API).is_err());

    let cell = cell();
    assert!(
        cell.validate_props(&serde_json::json!({"precision": 2, "unit": "EUR"}))
            .is_ok()
    );
    assert!(cell.validate_props(&Value::Null).is_ok());
    assert!(
        cell.validate_props(&serde_json::json!({"precision": 5}))
            .is_err()
    );
    assert!(
        cell.validate_props(&serde_json::json!({"precision": "2"}))
            .is_err()
    );
    assert!(
        cell.validate_props(&serde_json::json!({"unit": "too long unit"}))
            .is_err()
    );
    assert!(
        cell.validate_props(&serde_json::json!({"currency": "EUR"}))
            .is_err()
    );
}

#[test]
fn validates_generic_scoped_configuration_and_commands() {
    let mut value = manifest();
    value.permissions.extend([
        "configuration.write".into(),
        "client.commands".into(),
        "client.record_action".into(),
    ]);
    value.scoped_configuration = Some(ScopedConfiguration {
        version: 1,
        schema: serde_json::json!({"type":"object","additionalProperties":false}),
        scopes: vec![ConfigurationScope::Attribute],
    });
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    value.server.as_mut().unwrap().commands.push(ServerCommand {
        id: "refresh".into(),
        handler: "refresh".into(),
        request_schema: serde_json::json!({"type":"object"}),
        response_schema: serde_json::json!({"type":"object"}),
        max_request_bytes: 64,
        max_response_bytes: 64,
    });
    value.ui.push(UiContribution {
        id: "action".into(),
        version: 1,
        kind: UiContributionKind::Action,
        artifact: None,
        outlet: Some(UiOutlet::RecordAction),
        view: UiOutlet::RecordAction.blueprint_view(),
        route: None,
        title: Some("Refresh".into()),
        invoke: Some(ActionInvocation::Command("refresh".into())),
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value
        .permissions
        .retain(|permission| permission != "client.record_action");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());

    value.permissions.push("client.record_action".into());
    value.server.as_mut().unwrap().commands[0].handler = "".into();
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.server.as_mut().unwrap().commands[0].handler = "refresh-handler".into();
    value.server.as_mut().unwrap().commands[0].max_response_bytes = 65_537;
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn validates_explicit_context_outlet_kinds_and_capabilities() {
    let mut value = manifest();
    value.permissions.push("client.explorer_row_action".into());
    value.artifacts.push(Artifact {
        id: "client".into(),
        kind: ArtifactKind::ClientFrame,
        path: "client.js".into(),
        ui_kit: None,
    });
    value.permissions.push("client.action_dialog".into());
    value.ui.push(UiContribution {
        id: "row-dialog".into(),
        version: 1,
        kind: UiContributionKind::Dialog,
        artifact: Some("client".into()),
        outlet: Some(UiOutlet::ActionDialog),
        view: UiOutlet::ActionDialog.blueprint_view(),
        route: None,
        title: Some("Row".into()),
        invoke: None,
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    value.ui.push(UiContribution {
        id: "explorer-action".into(),
        version: 1,
        kind: UiContributionKind::Action,
        artifact: None,
        outlet: Some(UiOutlet::ExplorerRowAction),
        view: UiOutlet::ExplorerRowAction.blueprint_view(),
        route: None,
        title: Some("Open".into()),
        invoke: Some(ActionInvocation::Dialog("row-dialog".into())),
        when: None,
        confirm: None,
        accepts: Vec::new(),
        placement: None,
        icon: None,
        translations: BTreeMap::new(),
        cell: None,
        editor: None,
        form_assist: None,
    });
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.ui[1].kind = UiContributionKind::Panel;
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.ui[1].kind = UiContributionKind::Action;
    value
        .permissions
        .retain(|permission| permission != "client.explorer_row_action");
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn mediated_https_rules_reject_plaintext_and_match_only_granted_paths() {
    let rule = HostPermission {
        id: "api".into(),
        matches: vec!["https://*.example.com/v1/*".into()],
        host_from: None,
        paths: Vec::new(),
        private_destinations: false,
        methods: vec!["POST".into()],
        max_request_bytes: 1,
        max_response_bytes: 1,
        timeout_ms: 1,
        max_transfer_bytes: 0,
        idempotent_delivery: false,
        allow_query: false,
        response_headers: Vec::new(),
        rate_limit: None,
    };
    assert!(rule.validate().is_ok());
    assert!(rule.allows_request(
        &Url::parse("https://api.example.com/v1/items").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    assert!(!rule.allows_request(
        &Url::parse("https://example.com/v1/items").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    assert!(!rule.allows_request(
        &Url::parse("https://api.example.com/v2/items").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    assert!(!rule.allows_request(
        &Url::parse("http://api.example.com/v1/items").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    assert!(!rule.allows_request(
        &Url::parse("https://api.example.com/v1/%2e%2e/admin").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    let plaintext = HostPermission {
        matches: vec!["http://api.example.com/v1/*".into()],
        ..rule
    };
    assert!(plaintext.validate().is_err());
    let unbounded = HostPermission {
        max_response_bytes: MAX_NETWORK_RESPONSE_BYTES + 1,
        ..plaintext
    };
    assert!(unbounded.validate().is_err());
}

#[test]
fn rejects_private_and_documentation_destinations() {
    for value in [
        "127.0.0.1",
        "10.0.0.1",
        "169.254.1.1",
        "192.0.2.1",
        "::1",
        "fc00::1",
        "fec0::1",
        "::127.0.0.1",
        "2001::1",
        "192.88.99.1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:10.0.0.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
    ] {
        assert!(!is_public_destination(value.parse().unwrap()), "{value}");
    }
}

#[test]
fn an_extension_without_a_schema_only_accepts_empty_configuration() {
    let mut value = manifest();
    value.configuration = None;
    for empty in [serde_json::Value::Null, serde_json::json!({})] {
        assert!(value.validate_configuration(&empty).is_ok(), "{empty}");
    }
    assert!(
        value
            .validate_configuration(&serde_json::json!({"url":"https://example.test"}))
            .is_err()
    );
}

#[test]
fn validates_configuration() {
    let value = manifest();
    assert!(
        value
            .validate_configuration(&serde_json::json!({"url":"https://example.test"}))
            .is_ok()
    );
    assert!(
        value
            .validate_configuration(&serde_json::json!({"url":1}))
            .is_err()
    );
}

fn export_manifest() -> Manifest {
    serde_json::from_value(serde_json::json!({
            "manifest_version": 1,
            "name": "Exporter",
            "version": "1.0.0",
            "description": "export test",
            "icons": {"48": "icon.png"},
            "attricat": {"id": "acme.exporter", "host_api": "^1.1"},
            "permissions": ["network.request", "connections.use", "exports.mappings", "client.commands"],
            "host_permissions": [
                {"id": "token", "matches": ["https://shop.example.com/oauth/*"], "methods": ["POST"]},
                {"id": "admin", "matches": ["https://shop.example.com/admin/*"], "methods": ["POST"],
                 "allow_query": true, "response_headers": ["x-request-id"],
                 "rate_limit": {"requests": 2, "per_seconds": 1, "burst": 40}}
            ],
            "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
            "server": {
                "commands": [{"id": "preview", "handler": "preview", "request_schema": {"type": "object"}, "response_schema": {"type": "object"}}],
                "operations": [{"id": "export", "handler": "export", "request_schema": {"type": "object"}}],
                "event_handlers": [],
                "connections": [{"id": "shop", "title": "Shop", "grant_types": ["client_credentials"],
                                 "host_permission": "token", "api_host_permissions": ["admin"],
                                 "token_header": {"name": "X-Shop-Access-Token"}}],
                "exports": [{"id": "shop", "title": "Shop", "connection": "shop",
                             "preview_command": "preview", "resync_operation": "export"}]
            }
        }))
        .unwrap()
}

#[test]
fn export_destinations_and_connections_reference_declared_items() {
    let manifest = export_manifest();
    assert!(manifest.validate(SUPPORTED_HOST_API).is_ok());
    let mut missing_command = export_manifest();
    missing_command.server.as_mut().unwrap().exports[0].preview_command = Some("absent".into());
    assert!(missing_command.validate(SUPPORTED_HOST_API).is_err());
    let mut unknown_rule = export_manifest();
    unknown_rule.server.as_mut().unwrap().connections[0].api_host_permissions =
        vec!["absent".into()];
    assert!(unknown_rule.validate(SUPPORTED_HOST_API).is_err());
    let mut no_capability = export_manifest();
    no_capability
        .permissions
        .retain(|item| item != "connections.use");
    assert!(no_capability.validate(SUPPORTED_HOST_API).is_err());
    let mut no_mappings = export_manifest();
    no_mappings
        .permissions
        .retain(|item| item != "exports.mappings");
    assert!(no_mappings.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn host_permission_budgets_headers_and_queries_are_bounded() {
    let manifest = export_manifest();
    let rule = manifest.host_permission("admin").unwrap();
    assert_eq!(rule.rate_limit.unwrap().burst(), 40);
    let signed = Url::parse("https://shop.example.com/admin/upload?X-Amz-Signature=abc").unwrap();
    assert!(rule.allows_request_with_query(&signed, "POST", &serde_json::json!({})));
    assert!(!rule.allows_request(&signed, "POST", &serde_json::json!({})));
    let token = manifest.host_permission("token").unwrap();
    assert!(!token.allows_request_with_query(
        &Url::parse("https://shop.example.com/oauth/token?x=1").unwrap(),
        "POST",
        &serde_json::json!({})
    ));
    for header in ["set-cookie", "X-Upper", ""] {
        let mut invalid = export_manifest();
        invalid.host_permissions[1].response_headers = vec![header.into()];
        assert!(invalid.validate(SUPPORTED_HOST_API).is_err(), "{header}");
    }
    let mut zero = export_manifest();
    zero.host_permissions[1].rate_limit = Some(RateLimit {
        requests: 0,
        per_seconds: 1,
        burst: None,
    });
    assert!(zero.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn debounced_handlers_have_bounded_windows() {
    let handler = |debounce_ms, max_wait_ms| EventHandler {
        id: "push".into(),
        event_types: vec!["record.updated.v1".into()],
        handler: "handle-event".into(),
        debounce_ms,
        max_wait_ms,
    };
    let permissions = vec!["events.subscribe".to_owned()];
    assert!(handler(Some(500), None).validate(&permissions).is_ok());
    assert_eq!(
        handler(Some(500), None).debounce(),
        Some((
            std::time::Duration::from_millis(500),
            std::time::Duration::from_millis(5000)
        ))
    );
    assert!(handler(Some(0), None).validate(&permissions).is_err());
    assert!(
        handler(Some(1000), Some(10))
            .validate(&permissions)
            .is_err()
    );
    assert!(handler(None, Some(10)).validate(&permissions).is_err());
}

#[test]
fn accepts_the_record_picker_capability_and_rejects_unknown_ones() {
    let mut value = manifest();
    value.permissions.push(RECORDS_PICK_CAPABILITY.into());
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.permissions.pop();
    value.optional_permissions = vec![RECORDS_PICK_CAPABILITY.into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.optional_permissions = vec!["client.records.list".into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn accepts_the_blueprint_picker_capability() {
    let mut value = manifest();
    value.permissions.push(BLUEPRINTS_PICK_CAPABILITY.into());
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.permissions.pop();
    value.optional_permissions = vec![BLUEPRINTS_PICK_CAPABILITY.into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.optional_permissions = vec!["client.blueprints.list".into()];
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

fn rule(value: serde_json::Value) -> HostPermission {
    let mut base = serde_json::json!({"id": "render", "methods": ["POST"]});
    base.as_object_mut()
        .unwrap()
        .extend(value.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

#[test]
fn private_rules_name_one_exact_approvable_host() {
    let private = rule(
        serde_json::json!({"matches": ["https://render.internal:8443/v1/*"], "private_destinations": true}),
    );
    assert!(private.validate().is_ok());
    assert!(private.needs_approval());
    assert_eq!(
        private
            .destination(&serde_json::json!({}))
            .unwrap()
            .as_deref(),
        Some("render.internal:8443")
    );
    for matches in [
        serde_json::json!(["https://localhost/*"]),
        serde_json::json!(["https://10.1.2.3/*"]),
    ] {
        assert!(
            rule(serde_json::json!({"matches": matches, "private_destinations": true}))
                .validate()
                .is_ok(),
            "{matches}"
        );
        // A public rule still refuses them.
        assert!(
            rule(serde_json::json!({"matches": matches}))
                .validate()
                .is_err()
        );
    }
    for matches in [
        // Link-local and cloud metadata stay unreachable even with approval.
        serde_json::json!(["https://169.254.169.254/*"]),
        serde_json::json!(["https://*.internal/*"]),
        serde_json::json!(["https://a.internal/*", "https://b.internal/*"]),
        serde_json::json!(["https://a.internal/*", "https://a.internal:8443/*"]),
    ] {
        assert!(
            rule(serde_json::json!({"matches": matches, "private_destinations": true}))
                .validate()
                .is_err(),
            "{matches}"
        );
    }
    let public = rule(serde_json::json!({"matches": ["https://api.example.com/*"]}));
    assert!(!public.needs_approval());
    assert_eq!(public.destination(&serde_json::json!({})).unwrap(), None);
}

#[test]
fn approvable_private_addresses_exclude_link_local_and_reserved_ranges() {
    for value in [
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "100.64.0.1",
        "127.0.0.1",
        "::1",
        "fd12::1",
        "::ffff:10.0.0.1",
    ] {
        assert!(is_private_destination(value.parse().unwrap()), "{value}");
    }
    for value in [
        "169.254.169.254",
        "fe80::1",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "192.0.2.1",
        "8.8.8.8",
        "::",
    ] {
        assert!(!is_private_destination(value.parse().unwrap()), "{value}");
    }
}

#[test]
fn configured_rules_reach_only_their_paths_on_the_configured_origin() {
    let configured = rule(serde_json::json!({"host_from": "render_url", "paths": ["/render/*"]}));
    assert!(configured.validate().is_ok());
    assert!(configured.needs_approval());
    let configuration = serde_json::json!({"render_url": "https://Render.Example.com"});
    assert_eq!(
        configured.destination(&configuration).unwrap().as_deref(),
        Some("render.example.com:443")
    );
    let url = |raw: &str| Url::parse(raw).unwrap();
    assert!(configured.allows_request(
        &url("https://render.example.com/render/pdf"),
        "POST",
        &configuration
    ));
    for refused in [
        "https://render.example.com/other/pdf",
        "https://render.example.com:8443/render/pdf",
        "https://other.example.com/render/pdf",
        "https://render.example.com/render/%2e%2e/admin",
    ] {
        assert!(
            !configured.allows_request(&url(refused), "POST", &configuration),
            "{refused}"
        );
    }
    assert!(!configured.allows_request(
        &url("https://render.example.com/render/pdf"),
        "POST",
        &serde_json::json!({})
    ));
    for origin in [
        "http://render.example.com",
        "https://render.example.com/render",
        "https://user@render.example.com",
        "https://render.example.com?x=1",
        "https://localhost",
        "https://10.0.0.5",
        "not a url",
    ] {
        assert!(
            configured
                .destination(&serde_json::json!({"render_url": origin}))
                .is_err(),
            "{origin}"
        );
    }
    let private = rule(serde_json::json!({
        "host_from": "render_url", "paths": ["/*"], "private_destinations": true
    }));
    assert!(private.validate().is_ok());
    assert_eq!(
        private
            .destination(&serde_json::json!({"render_url": "https://10.0.0.5:9443/"}))
            .unwrap()
            .as_deref(),
        Some("10.0.0.5:9443")
    );
    assert!(
        private
            .destination(&serde_json::json!({"render_url": "https://169.254.169.254"}))
            .is_err()
    );
    assert_eq!(
        private
            .destination(&serde_json::json!({"render_url": "https://[fd00::1]"}))
            .unwrap()
            .as_deref(),
        Some("[fd00::1]:443")
    );
    for invalid in [
        serde_json::json!({"host_from": "render_url"}),
        serde_json::json!({"host_from": "render_url", "paths": ["/a/*"], "matches": ["https://a.example.com/*"]}),
        serde_json::json!({"paths": ["/a/*"], "matches": ["https://a.example.com/*"]}),
        serde_json::json!({"host_from": "render_url", "paths": ["/a"]}),
        serde_json::json!({"host_from": "render_url", "paths": ["/a/*/b/*"]}),
        serde_json::json!({"host_from": "render_url", "paths": ["//a/*"]}),
        serde_json::json!({"host_from": "bad field", "paths": ["/*"]}),
    ] {
        assert!(rule(invalid.clone()).validate().is_err(), "{invalid}");
    }
}

#[test]
fn a_configured_host_must_be_a_declared_string_field() {
    let mut value = manifest();
    value.host_permissions[0] = rule(serde_json::json!({"host_from": "url", "paths": ["/*"]}));
    // The base manifest declares `url` as a string.
    assert!(value.validate(SUPPORTED_HOST_API).is_ok());
    value.host_permissions[0].host_from = Some("missing".into());
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
    value.configuration = None;
    value.host_permissions[0].host_from = Some("url".into());
    assert!(value.validate(SUPPORTED_HOST_API).is_err());
}

#[test]
fn rules_without_the_new_fields_serialize_as_before() {
    let public = rule(serde_json::json!({"matches": ["https://api.example.com/*"]}));
    let serialized = serde_json::to_value(&public).unwrap();
    for field in ["host_from", "paths", "private_destinations"] {
        assert!(serialized.get(field).is_none(), "{field}");
    }
}

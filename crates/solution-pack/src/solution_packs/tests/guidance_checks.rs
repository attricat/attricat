//! Public guidance and informational checks.

use super::*;

#[test]
fn validates_and_normalizes_public_guidance_and_informational_checks() {
    let readme = b"# Setup\r\n\r\nSee [details](#details).";
    let checklist = br#"{"format_version":1,"items":[{"key":"checklist/publish","title":"Publish product","markdown":"Publish the product.","check":"checks/product-published"}]}"#;
    let checks = br#"{"format_version":1,"checks":[{"key":"checks/product-published","title":"Product is published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}}]}"#;
    let mut manifest = manifest_value();
    manifest["documentation"] = json!({
        "readme":{"path":"README.md","sha256":digest(readme)},
        "setup_checklist":{"path":"setup/checklist.json","sha256":digest(checklist)}
    });
    manifest["checks"] = json!({"path":"checks/checks.json","sha256":digest(checks)});
    let mut files = valid_files();
    files.extend([
        ("README.md", readme.as_slice()),
        ("setup/checklist.json", checklist.as_slice()),
        ("checks/checks.json", checks.as_slice()),
    ]);
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    assert_eq!(
        pack.guidance().readme_markdown.as_deref(),
        Some("# Setup\n\nSee [details](#details).")
    );
    assert_eq!(
        pack.guidance()
            .setup_checklist
            .as_ref()
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        pack.checks()[0].predicate.predicate_type(),
        "blueprint_published"
    );

    let unsafe_readme = b"![remote](https://example.test/image.png)";
    manifest["documentation"]["readme"]["sha256"] = json!(digest(unsafe_readme));
    files[2] = ("README.md", unsafe_readme);
    assert_invalid(&archive(&manifest, &files), "unsafe Markdown");
}

#[test]
fn guidance_text_bounds_count_utf8_bytes() {
    assert!(validate_bounded_text(&"é".repeat(100), "title", 200).is_ok());
    assert!(validate_bounded_text(&"é".repeat(101), "title", 200).is_err());
    assert!(validate_markdown(&"é".repeat(2048), 4096, "markdown").is_ok());
    assert!(validate_markdown(&"é".repeat(2049), 4096, "markdown").is_err());
}

#[test]
fn check_predicates_are_a_closed_host_defined_catalogue() {
    for (value, expected) in [
        (
            json!({"type":"blueprint_published","blueprint":"blueprints/product"}),
            "blueprint_published",
        ),
        (
            json!({"type":"extension_installed","extension":"extensions/shop"}),
            "extension_installed",
        ),
        (
            json!({"type":"extension_enabled","extension":"extensions/shop"}),
            "extension_enabled",
        ),
        (
            json!({"type":"extension_configuration_matches","extension":"extensions/shop"}),
            "extension_configuration_matches",
        ),
        (
            json!({"type":"explore_navigation_entry_present","blueprint":"blueprints/product"}),
            "explore_navigation_entry_present",
        ),
        (
            json!({"type":"workspace_extension_layout_placement_present","contribution":"acme.shop:nav"}),
            "workspace_extension_layout_placement_present",
        ),
    ] {
        let predicate: SolutionPackCheckPredicate = serde_json::from_value(value).unwrap();
        assert_eq!(predicate.predicate_type(), expected);
    }
    assert!(
        serde_json::from_value::<SolutionPackCheckPredicate>(
            json!({"type":"query","sql":"select 1"})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<SolutionPackCheckPredicate>(
            json!({"type":"blueprint_published","blueprint":"blueprints/product","required":true})
        )
        .is_err()
    );
}

#[test]
fn rejects_unknown_or_unresolvable_guidance_and_check_fields() {
    let checklist = br#"{"format_version":1,"items":[{"key":"checklist/setup","title":"Setup","markdown":"Do setup.","check":"checks/missing"}]}"#;
    let checks = br#"{"format_version":1,"checks":[{"key":"checks/missing","title":"Missing","predicate":{"type":"blueprint_published","blueprint":"blueprints/missing"}}]}"#;
    let mut manifest = manifest_value();
    manifest["documentation"] =
        json!({"setup_checklist":{"path":"setup.json","sha256":digest(checklist)}});
    manifest["checks"] = json!({"path":"checks.json","sha256":digest(checks)});
    let mut files = valid_files();
    files.extend([
        ("setup.json", checklist.as_slice()),
        ("checks.json", checks.as_slice()),
    ]);
    assert_invalid(&archive(&manifest, &files), "undeclared blueprint");

    let context_reference = br#"{"format_version":1,"checks":[{"key":"checks/context","title":"Context","predicate":{"type":"blueprint_published","blueprint":"contexts/web"}}]}"#;
    manifest["checks"]["sha256"] = json!(digest(context_reference));
    files[3] = ("checks.json", context_reference);
    assert_invalid(
        &archive(&manifest, &files),
        "undeclared blueprint 'contexts/web'",
    );

    let unknown = br#"{"format_version":1,"checks":[],"query":"select *"}"#;
    manifest["checks"]["sha256"] = json!(digest(unknown));
    files[3] = ("checks.json", unknown);
    assert_invalid(&archive(&manifest, &files), "not valid strict JSON");
}

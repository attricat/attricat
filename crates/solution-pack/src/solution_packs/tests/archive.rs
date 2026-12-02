//! Archive and manifest validation: entries, limits, schemas and digests.

use super::*;

#[test]
fn validates_a_complete_archive_and_exposes_validated_content() {
    let archive_bytes = archive(&manifest_value(), &valid_files());
    let pack = ValidatedSolutionPack::from_tar_zst(&archive_bytes).unwrap();

    assert_eq!(pack.manifest().id, "attricat.ecommerce");
    assert_eq!(pack.manifest().version, "1.2.0");
    assert_eq!(pack.archive_sha256(), digest(&archive_bytes));
    assert_eq!(pack.files().count(), 2);
    assert_eq!(
        pack.blueprint("blueprints/product").unwrap().code(),
        "product"
    );

    let mut illustrative_range = manifest_value();
    illustrative_range["attricat"]["host_api"] = json!(">=1.0.0 <2.0.0");
    ValidatedSolutionPack::from_tar_zst(&archive(&illustrative_range, &valid_files())).unwrap();
}

#[test]
fn accepts_safe_directory_entries() {
    let manifest = serde_json::to_vec(&manifest_value()).unwrap();
    let files = valid_files();
    let mut entries = vec![(
        b"blueprints/".as_slice(),
        EntryType::Directory,
        b"".as_slice(),
    )];
    entries.push((b"solution-pack.json", EntryType::Regular, &manifest));
    entries.extend(
        files
            .iter()
            .map(|(path, bytes)| (path.as_bytes(), EntryType::Regular, *bytes)),
    );
    ValidatedSolutionPack::from_tar_zst(&custom_archive(&entries)).unwrap();
}

#[test]
fn published_sample_schema_allows_only_the_exact_native_time_object() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-sample-data-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&schema).unwrap();
    let sample = |value: Value| {
        json!({
            "format_version":1,
            "kind":"solution_pack_sample_data",
            "classification":"synthetic",
            "records":[{
                "key":"sample-records/item",
                "blueprint":"blueprints/product",
                "facts":[{"attribute":"blueprints/product/attributes/available_at","value":value}],
                "relationships":[]
            }]
        })
    };
    assert!(
        attricat_validation::validate_json_schema(
            &schema,
            &sample(json!({"time":"12:34:56","time_zone":"UTC"})),
        )
        .unwrap()
        .is_empty()
    );
    for invalid in [
        json!({"time":"12:34:56"}),
        json!({"time":"12:34:56","time_zone":"UTC","extra":true}),
        json!({"copied":true}),
    ] {
        assert!(
            !attricat_validation::validate_json_schema(&schema, &sample(invalid))
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn published_manifest_schema_accepts_the_v1_fixture_and_is_strict() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-manifest-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&schema).unwrap();
    assert!(
        attricat_validation::validate_json_schema(&schema, &manifest_value())
            .unwrap()
            .is_empty()
    );
    for contexts in [
        json!([{"key": "contexts/web"}]),
        json!([{"key": "contexts/web", "path": "contexts/web.yaml", "required": true, "sha256": "0".repeat(64)}]),
    ] {
        let mut with_contexts = manifest_value();
        with_contexts["resources"]["contexts"] = contexts;
        assert!(
            !attricat_validation::validate_json_schema(&schema, &with_contexts)
                .unwrap()
                .is_empty()
        );
    }
    let mut with_navigation = manifest_value();
    with_navigation["resources"]["workspace_settings"] = json!([{
        "key": "workspace/explore-navigation",
        "path": "workspace/explore-navigation.json",
        "required": true,
        "sha256": "0".repeat(64),
    }]);
    assert!(
        attricat_validation::validate_json_schema(&schema, &with_navigation)
            .unwrap()
            .is_empty()
    );
    let mut with_asset = manifest_value();
    with_asset["resources"]["presentation_assets"] = json!([{
        "key": "assets/brand-logo",
        "path": "assets/brand-logo.svg",
        "required": true,
        "purpose": "logo",
        "media_type": "image/svg+xml",
        "sha256": "0".repeat(64),
    }]);
    assert!(
        attricat_validation::validate_json_schema(&schema, &with_asset)
            .unwrap()
            .is_empty()
    );
    with_asset["resources"]["presentation_assets"][0]["media_type"] = json!("image/jpeg");
    assert!(
        !attricat_validation::validate_json_schema(&schema, &with_asset)
            .unwrap()
            .is_empty()
    );
    let mut duplicate_navigation = with_navigation.clone();
    duplicate_navigation["resources"]["workspace_settings"] = json!([
        with_navigation["resources"]["workspace_settings"][0].clone(),
        with_navigation["resources"]["workspace_settings"][0].clone(),
    ]);
    assert!(
        !attricat_validation::validate_json_schema(&schema, &duplicate_navigation)
            .unwrap()
            .is_empty()
    );
    let checklist_schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-setup-checklist-v1.schema.json"
    ))
    .unwrap();
    let checks_schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-checks-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&checklist_schema).unwrap();
    attricat_validation::validate_json_schema_definition(&checks_schema).unwrap();
    let checklist = json!({"format_version":1,"items":[{"key":"checklist/publish","title":"Publish","markdown":"Publish it.","check":"checks/published"}]});
    let checks = json!({"format_version":1,"checks":[{"key":"checks/published","title":"Published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}}]});
    assert!(
        attricat_validation::validate_json_schema(&checklist_schema, &checklist)
            .unwrap()
            .is_empty()
    );
    assert!(
        attricat_validation::validate_json_schema(&checks_schema, &checks)
            .unwrap()
            .is_empty()
    );
    let duplicate_checks = json!({"format_version":1,"checks":[
        {"key":"checks/published","title":"Published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}},
        {"key":"checks/published","title":"Published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}}
    ]});
    assert!(
        !attricat_validation::validate_json_schema(&checks_schema, &duplicate_checks)
            .unwrap()
            .is_empty()
    );
    let contribution_256 = format!("a:{}", "b".repeat(254));
    let contribution_257 = format!("a:{}", "b".repeat(255));
    for (contribution, valid) in [(contribution_256, true), (contribution_257, false)] {
        assert_eq!(valid_contribution_key(&contribution), valid);
        let value = json!({"format_version":1,"checks":[{"key":"checks/layout","title":"Layout","predicate":{"type":"workspace_extension_layout_placement_present","contribution":contribution}}]});
        assert_eq!(
            attricat_validation::validate_json_schema(&checks_schema, &value)
                .unwrap()
                .is_empty(),
            valid
        );
    }
    let mut unknown_check = checks;
    unknown_check["checks"][0]["predicate"]["query"] = json!("select 1");
    assert!(
        !attricat_validation::validate_json_schema(&checks_schema, &unknown_check)
            .unwrap()
            .is_empty()
    );

    let duplicate_checklist = json!({"format_version":1,"items":[
        {"key":"checklist/publish","title":"Publish","markdown":"Publish it."},
        {"key":"checklist/publish","title":"Publish","markdown":"Publish it."}
    ]});
    assert!(
        !attricat_validation::validate_json_schema(&checklist_schema, &duplicate_checklist)
            .unwrap()
            .is_empty()
    );
    let mut manifest_with_guidance = manifest_value();
    manifest_with_guidance["documentation"] =
        json!({"readme":{"path":"README.md","sha256":"0".repeat(64)}});
    assert!(
        attricat_validation::validate_json_schema(&schema, &manifest_with_guidance)
            .unwrap()
            .is_empty()
    );
    for unsafe_path in [
        "/README.md",
        "../README.md",
        "docs/../README.md",
        "C:README.md",
        "docs\\README.md",
        "docs/README\n.md",
        "docs/README\u{85}.md",
    ] {
        manifest_with_guidance["documentation"]["readme"]["path"] = json!(unsafe_path);
        assert!(
            !attricat_validation::validate_json_schema(&schema, &manifest_with_guidance)
                .unwrap()
                .is_empty(),
            "schema accepted unsafe path {unsafe_path}"
        );
    }

    let navigation_schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-explore-navigation-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&navigation_schema).unwrap();
    let navigation: Value = serde_json::from_slice(EXPLORE_NAVIGATION).unwrap();
    assert!(
        attricat_validation::validate_json_schema(&navigation_schema, &navigation)
            .unwrap()
            .is_empty()
    );
    let sectioned: Value = serde_json::from_slice(SECTIONED_EXPLORE_NAVIGATION).unwrap();
    assert!(
        attricat_validation::validate_json_schema(&navigation_schema, &sectioned)
            .unwrap()
            .is_empty()
    );
    let mut padded = sectioned;
    padded["sections"] = json!(["Catalog "]);
    assert!(
        !attricat_validation::validate_json_schema(&navigation_schema, &padded)
            .unwrap()
            .is_empty()
    );
    let mut unknown_navigation = navigation;
    unknown_navigation["unknown"] = json!(true);
    assert!(
        !attricat_validation::validate_json_schema(&navigation_schema, &unknown_navigation)
            .unwrap()
            .is_empty()
    );

    let lexicon_schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-lexicon-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&lexicon_schema).unwrap();
    let lexicon: Value = serde_json::from_slice(LEXICON).unwrap();
    assert!(
        attricat_validation::validate_json_schema(&lexicon_schema, &lexicon)
            .unwrap()
            .is_empty()
    );
    let mut with_lexicon = manifest_value();
    with_lexicon["resources"]["workspace_settings"] = json!([{
        "key": "workspace/lexicon",
        "path": "workspace/lexicon.json",
        "required": false,
        "sha256": "0".repeat(64),
    }]);
    assert!(
        attricat_validation::validate_json_schema(&schema, &with_lexicon)
            .unwrap()
            .is_empty()
    );

    let layout_schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-extension-layout-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&layout_schema).unwrap();
    let layout_entry = json!({
        "contribution": "acme.shop:nav",
        "outlet": "navigation",
        "required": true,
    });
    let valid_layout = json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": [layout_entry],
    });
    assert!(
        attricat_validation::validate_json_schema(&layout_schema, &valid_layout)
            .unwrap()
            .is_empty()
    );
    // Blueprint views place record and Explorer contributions.
    let placed_layout = json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": [{"contribution": "acme.shop:action", "outlet": "record_action", "required": true}],
    });
    assert!(
        !attricat_validation::validate_json_schema(&layout_schema, &placed_layout)
            .unwrap()
            .is_empty()
    );
    let promoted_layout = json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": [{
            "contribution": "acme.shop:nav",
            "outlet": "navigation",
            "hidden": false,
            "promoted": true,
            "required": true,
        }],
    });
    assert!(
        attricat_validation::validate_json_schema(&layout_schema, &promoted_layout)
            .unwrap()
            .is_empty()
    );
    for invalid_layout in [
        json!({
            "format_version": 1,
            "kind": "extension_layout",
            "entries": [layout_entry.clone(), layout_entry],
        }),
        json!({
            "format_version": 1,
            "kind": "extension_layout",
            "entries": [{
                "contribution": "acme.shop:nav",
                "outlet": "navigation",
                "hidden": true,
                "promoted": true,
                "required": true,
            }],
        }),
    ] {
        assert!(
            !attricat_validation::validate_json_schema(&layout_schema, &invalid_layout)
                .unwrap()
                .is_empty()
        );
    }

    let mut unknown = manifest_value();
    unknown["unknown"] = json!(true);
    assert!(
        !attricat_validation::validate_json_schema(&schema, &unknown)
            .unwrap()
            .is_empty()
    );

    let mut with_extension = manifest_value();
    with_extension["extensions"] = json!([{
        "key":"extensions/shopify",
        "id":"acme.shopify",
        "version":">=2.1.0 <3.0.0",
        "required":true,
        "configuration_template": {
            "path":"extensions/shopify.json",
            "sha256":"0".repeat(64)
        }
    }]);
    assert!(
        attricat_validation::validate_json_schema(&schema, &with_extension)
            .unwrap()
            .is_empty()
    );
    with_extension["extensions"][0]["unknown"] = json!(true);
    assert!(
        !attricat_validation::validate_json_schema(&schema, &with_extension)
            .unwrap()
            .is_empty()
    );

    for (pointer, invalid_value, runtime_error) in [
        ("/extensions/0/version", "not-a-range", "SemVer range"),
        (
            "/extensions/0/configuration_template/path",
            "extensions/../template.json",
            "configuration template path is invalid",
        ),
        (
            "/extensions/0/key",
            "extensions/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "extension requirement key",
        ),
    ] {
        let mut invalid = manifest_value();
        invalid["extensions"] = json!([{
            "key":"extensions/shopify",
            "id":"acme.shopify",
            "version":"^1.0",
            "required":true,
            "configuration_template": {
                "path":"extensions/shopify.json",
                "sha256":"0".repeat(64)
            }
        }]);
        *invalid.pointer_mut(pointer).unwrap() = json!(invalid_value);
        assert!(
            !attricat_validation::validate_json_schema(&schema, &invalid)
                .unwrap()
                .is_empty(),
            "schema accepted invalid extension value '{invalid_value}'"
        );
        assert_invalid(&archive(&invalid, &valid_files()), runtime_error);
    }

    for (field, invalid_value, runtime_error) in [
        ("id", "attricat.foo-", "reverse-DNS-style"),
        ("version", "1.0.0-01", "version must be SemVer"),
    ] {
        let mut invalid = manifest_value();
        invalid[field] = json!(invalid_value);
        assert!(
            !attricat_validation::validate_json_schema(&schema, &invalid)
                .unwrap()
                .is_empty(),
            "schema accepted invalid {field} '{invalid_value}'"
        );
        assert_invalid(&archive(&invalid, &valid_files()), runtime_error);
    }
}

#[test]
fn rejects_unknown_fields_at_each_manifest_contract_level() {
    for pointer in ["", "/attricat", "/resources", "/resources/blueprints/0"] {
        let mut manifest = manifest_value();
        manifest
            .pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("unknown".into(), json!(true));
        assert_invalid(&archive(&manifest, &valid_files()), "strict v1 manifest");
    }
}

#[test]
fn rejects_invalid_container_manifest_and_package_confusion() {
    assert!(ValidatedSolutionPack::from_tar_zst(b"not zstd").is_err());

    let only_extension_manifest =
        custom_archive(&[(b"manifest.json", EntryType::Regular, br#"{}"#)]);
    assert_invalid(&only_extension_manifest, "must contain solution-pack.json");

    let nested = custom_archive(&[(b"nested/solution-pack.json", EntryType::Regular, br#"{}"#)]);
    assert_invalid(&nested, "must contain solution-pack.json");

    let manifest = serde_json::to_vec(&manifest_value()).unwrap();
    let duplicate = custom_archive(&[
        (b"solution-pack.json", EntryType::Regular, &manifest),
        (b"solution-pack.json", EntryType::Regular, &manifest),
    ]);
    assert_invalid(&duplicate, "duplicate entry paths");
}

#[test]
fn rejects_unsafe_non_utf8_and_non_file_entries() {
    let manifest = serde_json::to_vec(&manifest_value()).unwrap();
    for path in [
        b"../solution-pack.json".as_slice(),
        b"/solution-pack.json",
        b"C:/solution-pack.json",
        b"dir\\solution-pack.json",
        b"dir/solution-pack\n.json",
        b"dir/solution-pack\x7f.json",
    ] {
        let archive = custom_archive(&[(path, EntryType::Regular, &manifest)]);
        assert_invalid(&archive, "unsafe entry path");
    }
    let archive = custom_archive(&[(&[0xff], EntryType::Regular, b"x")]);
    assert_invalid(&archive, "paths must be UTF-8");

    for kind in [EntryType::Symlink, EntryType::Link, EntryType::Char] {
        let archive = custom_archive(&[(b"solution-pack.json", kind, b"")]);
        assert_invalid(&archive, "non-file entry");
    }
}

#[test]
fn enforces_compressed_expanded_per_file_manifest_and_entry_limits() {
    let valid = archive(&manifest_value(), &valid_files());
    let limits = ArchiveLimits {
        compressed_bytes: valid.len() - 1,
        ..ArchiveLimits::default()
    };
    assert!(ValidatedSolutionPack::from_tar_zst_with_limits(&valid, limits).is_err());

    let limits = ArchiveLimits {
        file_bytes: PRODUCT_BLUEPRINT.len() - 1,
        ..ArchiveLimits::default()
    };
    assert_invalid_with_limits(&valid, limits, "per-file size limit");

    let limits = ArchiveLimits {
        manifest_bytes: 10,
        ..ArchiveLimits::default()
    };
    assert_invalid_with_limits(&valid, limits, "manifest exceeds");

    let limits = ArchiveLimits {
        entries: 2,
        ..ArchiveLimits::default()
    };
    assert_invalid_with_limits(&valid, limits, "too many entries");

    let mut tar_bytes = Vec::new();
    {
        let mut builder = Builder::new(&mut tar_bytes);
        append_file(&mut builder, SOLUTION_PACK_MANIFEST_PATH, b"{}");
        builder.finish().unwrap();
    }
    tar_bytes.write_all(&vec![0; 4096]).unwrap();
    let trailing = zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap();
    let limits = ArchiveLimits {
        expanded_bytes: 2048,
        file_bytes: 1024,
        ..ArchiveLimits::default()
    };
    assert_invalid_with_limits(&trailing, limits, "expanded size limit");
}

#[test]
fn rejects_non_zero_data_after_the_tar_end_marker() {
    let valid = archive(&manifest_value(), &valid_files());
    let mut tar_bytes = zstd::stream::decode_all(Cursor::new(valid)).unwrap();
    tar_bytes.extend_from_slice(b"hidden payload");
    let archive = zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap();

    assert_invalid(&archive, "data after the tar end marker");
}

pub(super) fn assert_invalid_with_limits(archive: &[u8], limits: ArchiveLimits, expected: &str) {
    let error = ValidatedSolutionPack::from_tar_zst_with_limits(archive, limits).unwrap_err();
    assert!(
        error.to_string().contains(expected),
        "expected '{expected}' in '{error}'"
    );
}

#[test]
fn rejects_missing_undeclared_and_digest_mismatched_files() {
    let files = valid_files();
    assert_invalid(&archive(&manifest_value(), &files[..1]), "is missing");

    let mut extra = files.clone();
    extra.push(("README.md", b"undeclared"));
    assert_invalid(&archive(&manifest_value(), &extra), "is not declared");

    let mut changed = files;
    changed[0] = (changed[0].0, b"changed");
    assert_invalid(&archive(&manifest_value(), &changed), "sha256 digest");
}

#[test]
fn rejects_invalid_manifest_versions_ids_keys_paths_and_digests() {
    let cases = [
        ("/manifest_version", json!(2), "manifest_version 2"),
        ("/id", json!("Ecommerce"), "reverse-DNS"),
        ("/version", json!("latest"), "SemVer"),
        ("/attricat/host_api", json!(">=2"), "incompatible"),
        (
            "/resources/blueprints/0/key",
            json!("contexts/product"),
            "blueprints/ namespace",
        ),
        (
            "/resources/blueprints/0/path",
            json!("contexts/product.yaml"),
            "resource path",
        ),
        (
            "/resources/blueprints/0/sha256",
            json!("ABC"),
            "64 lowercase",
        ),
    ];
    for (pointer, replacement, expected) in cases {
        let mut manifest = manifest_value();
        *manifest.pointer_mut(pointer).unwrap() = replacement;
        assert_invalid(&archive(&manifest, &valid_files()), expected);
    }

    let mut duplicate_key = manifest_value();
    duplicate_key["resources"]["blueprints"][1]["key"] = json!("blueprints/product");
    assert_invalid(
        &archive(&duplicate_key, &valid_files()),
        "duplicate resource key",
    );

    let mut duplicate_path = manifest_value();
    duplicate_path["resources"]["blueprints"][1]["path"] = json!("blueprints/product.yaml");
    assert_invalid(
        &archive(&duplicate_path, &valid_files()),
        "duplicate resource path",
    );
}

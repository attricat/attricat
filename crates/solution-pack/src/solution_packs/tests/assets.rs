//! Presentation assets: SVG sanitizing, raster checks and asset manifests.

use super::*;

#[test]
fn validates_and_deterministically_normalizes_static_svg_assets() {
    let svg = br##"<svg height="10" xmlns="http://www.w3.org/2000/svg" width="20"><defs><linearGradient id="paint"><stop offset="0" stop-color="#fff"/></linearGradient></defs><rect height="10" fill="#fff" width="20"/></svg>"##;
    let manifest = asset_manifest(svg, "logo", "image/svg+xml");
    let pack =
        ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &[("assets/brand-logo.svg", svg)]))
            .unwrap();
    let asset = pack.presentation_asset("assets/brand-logo").unwrap();
    assert_eq!(asset.source_sha256, digest(svg));
    assert_eq!(asset.stored_sha256, digest(&asset.stored_bytes));
    assert_eq!(asset.width, None);
    assert_eq!(
        std::str::from_utf8(&asset.stored_bytes).unwrap(),
        r##"<svg height="10" width="20" xmlns="http://www.w3.org/2000/svg"><defs><linearGradient id="paint"><stop offset="0" stop-color="#fff"/></linearGradient></defs><rect fill="#fff" height="10" width="20"/></svg>"##
    );
    assert_eq!(
        sanitize_svg(&asset.stored_bytes, "assets/brand-logo").unwrap(),
        asset.stored_bytes
    );
}

#[test]
fn svg_assets_reject_active_remote_and_scriptable_content() {
    for svg in [
        br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#.as_slice(),
        br#"<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"/>"#,
        br#"<svg xmlns="http://www.w3.org/2000/svg"><foreignObject/></svg>"#,
        br#"<svg xmlns="http://www.w3.org/2000/svg"><use href="https://example.test/a.svg#x"/></svg>"#,
        br#"<svg xmlns="http://www.w3.org/2000/svg"><rect fill="url(https://example.test/x)"/></svg>"#,
        br#"<svg xmlns="http://www.w3.org/2000/svg"><animate attributeName="x"/></svg>"#,
        br#"<!DOCTYPE svg [<!RECORD xxe SYSTEM "file:///etc/passwd">]><svg xmlns="http://www.w3.org/2000/svg"/>"#,
    ] {
        let manifest = asset_manifest(svg, "logo", "image/svg+xml");
        assert_invalid(
            &archive(&manifest, &[("assets/brand-logo.svg", svg)]),
            "SVG",
        );
    }
}

#[test]
fn svg_url_capable_attributes_reject_css_escapes() {
    let attributes = [
        "fill",
        "stroke",
        "stop-color",
        "clip-path",
        "mask",
        "href",
        "xlink:href",
    ];
    let escaped_values = [
        r"\75\72\6c(\68\74\74\70\73\3a\2f\2f example.test/x)",
        r"\68\74\74\70\73\3a\2f\2f example.test/x",
        r"\64\61\74\61\3a image/svg+xml,x",
    ];
    for attribute in attributes {
        for value in escaped_values {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><use {attribute}="{value}"/></svg>"#
            );
            let manifest = asset_manifest(svg.as_bytes(), "logo", "image/svg+xml");
            assert_invalid(
                &archive(&manifest, &[("assets/brand-logo.svg", svg.as_bytes())]),
                "SVG",
            );
        }
    }
}

#[test]
fn raster_presentation_assets_reject_oversized_dimensions_before_decode() {
    let image = image::DynamicImage::new_luma8(MAX_SOLUTION_PACK_ASSET_DIMENSION + 1, 1);
    let mut encoded = Cursor::new(Vec::new());
    image.write_to(&mut encoded, ImageFormat::Png).unwrap();
    assert!(encoded.get_ref().len() < MAX_SOLUTION_PACK_PRESENTATION_ASSET_BYTES);
    let error =
        validate_presentation_asset_bytes("logo", "image/png", encoded.get_ref(), "oversized")
            .unwrap_err();
    assert!(error.to_string().contains("dimensions exceed"));
}

#[test]
fn raster_presentation_assets_require_exact_magic_decode_and_dimensions() {
    for (media_type, format) in [
        ("image/png", ImageFormat::Png),
        ("image/jpeg", ImageFormat::Jpeg),
        ("image/webp", ImageFormat::WebP),
    ] {
        let image = image::DynamicImage::new_rgb8(2, 3);
        let mut encoded = Cursor::new(Vec::new());
        image.write_to(&mut encoded, format).unwrap();
        let purpose = if media_type == "image/jpeg" {
            "illustration"
        } else {
            "logo"
        };
        let normalized =
            validate_presentation_asset_bytes(purpose, media_type, encoded.get_ref(), "test")
                .unwrap();
        assert_eq!((normalized.width, normalized.height), (Some(2), Some(3)));
        assert_eq!(normalized.bytes, encoded.into_inner());
    }
    assert!(validate_presentation_asset_bytes("logo", "image/png", b"not a png", "test").is_err());
    assert!(
        validate_presentation_asset_bytes("logo", "image/jpeg", &[0xff, 0xd8, 0xff, 0xd9], "test")
            .is_err()
    );
}

#[test]
fn presentation_asset_manifest_enforces_media_purpose_and_digest() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
    let manifest = asset_manifest(svg, "logo", "image/jpeg");
    assert_invalid(
        &archive(&manifest, &[("assets/brand-logo.svg", svg)]),
        "media type is not allowed",
    );

    let mut manifest = asset_manifest(svg, "logo", "image/svg+xml");
    manifest["resources"]["presentation_assets"][0]["sha256"] = json!("A".repeat(64));
    assert_invalid(
        &archive(&manifest, &[("assets/brand-logo.svg", svg)]),
        "lowercase hexadecimal",
    );
}

#[test]
fn presentation_asset_path_runtime_and_schema_share_strict_ascii_grammar() {
    let schema: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-manifest-v1.schema.json"
    ))
    .unwrap();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"/>"#;
    for path in [
        "assets/.logo.svg",
        "assets/brand logo.svg",
        "assets/bränd-logo.svg",
    ] {
        let mut manifest = asset_manifest(svg, "logo", "image/svg+xml");
        manifest["resources"]["presentation_assets"][0]["path"] = json!(path);
        assert!(
            !attricat_validation::validate_json_schema(&schema, &manifest)
                .unwrap()
                .is_empty(),
            "schema accepted {path}"
        );
        assert_invalid(&archive(&manifest, &[(path, svg)]), "path");
    }
}

use attricat_domain::states::ExtensionState;
use std::io::Write;

use serde_json::json;
use tar::{Builder, EntryType, Header};

use image::ImageFormat;

use super::{
    guidance::{validate_configuration_template_value, validate_markdown},
    plan::normalized_blueprint_payload,
    presentation_assets::sanitize_svg,
    *,
};
use crate::solution_pack_seeds::SeedWorkspaceSnapshot;

mod archive;
mod assets;
mod blueprints;
mod extensions;
mod guidance_checks;
mod planner;
mod samples;
mod seeds;
mod value_dependencies;
mod workspace_settings;

use blueprints::*;
use planner::*;
use seeds::*;
use value_dependencies::*;

const PRODUCT_BLUEPRINT: &[u8] = br#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: categories
    value_type: relationship
    target_blueprint: blueprints/category
"#;
const CATEGORY_BLUEPRINT: &[u8] = br#"
format_version: 1
code: category
name: Category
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
                    label: Products
                    relationships:
                      - source_blueprint: blueprints/product
                        field: categories
                    page_size: 10
attributes:
  - code: name
    value_type: string
  - code: products
    value_type: relationship
    target_blueprint: blueprints/product
"#;
const EXPLORE_NAVIGATION: &[u8] = br#"{"format_version":1,"kind":"explore_navigation","entries":[{"blueprint":"blueprints/product","visible_to_role_codes":["viewer","editor"]}]}"#;

fn digest(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

fn resource(key: &str, path: &str, bytes: &[u8]) -> Value {
    json!({"key":key,"path":path,"required":true,"sha256":digest(bytes)})
}

fn manifest_value() -> Value {
    json!({
        "manifest_version": 1,
        "id": "attricat.ecommerce",
        "name": "Ecommerce",
        "version": "1.2.0",
        "description": "Starter catalog",
        "attricat": {"host_api": ">=1.0.0, <2.0.0"},
        "resources": {
            "blueprints": [
                resource("blueprints/product", "blueprints/product.yaml", PRODUCT_BLUEPRINT),
                resource("blueprints/category", "blueprints/category.yaml", CATEGORY_BLUEPRINT)
            ]
        }
    })
}

fn valid_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("blueprints/product.yaml", PRODUCT_BLUEPRINT),
        ("blueprints/category.yaml", CATEGORY_BLUEPRINT),
    ]
}

const SECTIONED_EXPLORE_NAVIGATION: &[u8] = br#"{"format_version":1,"kind":"explore_navigation","sections":["Catalog"],"entries":[{"blueprint":"blueprints/product","visible_to_role_codes":["viewer","editor"],"section":"Catalog"}]}"#;

fn archive_with_explore_navigation(required: bool) -> Vec<u8> {
    archive_with_navigation_file(EXPLORE_NAVIGATION, required)
}

fn archive_with_navigation_file(navigation: &[u8], required: bool) -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["resources"]["workspace_settings"] = json!([{
        "key": "workspace/explore-navigation",
        "path": "workspace/explore-navigation.json",
        "required": required,
        "sha256": digest(navigation),
    }]);
    let mut files = valid_files();
    files.push(("workspace/explore-navigation.json", navigation));
    archive(&manifest, &files)
}

const LEXICON: &[u8] = br#"{"format_version":1,"kind":"lexicon","languages":[{"language":"pl","entries":[{"key":"Product","plural_category":"one","text":"Produkt"},{"key":"Order","context":"sorting","text":"Kolejno\u015b\u0107"}]},{"language":"en","entries":[{"key":"Product","plural_category":"other","text":"Products"}]}]}"#;

fn archive_with_lexicon(lexicon: &[u8]) -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["resources"]["workspace_settings"] = json!([resource(
        "workspace/lexicon",
        "workspace/lexicon.json",
        lexicon
    )]);
    let mut files = valid_files();
    files.push(("workspace/lexicon.json", lexicon));
    archive(&manifest, &files)
}

fn archive_with_extension_layout(layout: &[u8], requirement_required: bool) -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["resources"]["workspace_settings"] = json!([{
        "key": "workspace/extension-layout",
        "path": "workspace/extension-layout.json",
        "required": true,
        "sha256": digest(layout),
    }]);
    manifest["extensions"] = json!([{
        "key": "extensions/shop",
        "id": "acme.shop",
        "version": "^1.0",
        "required": requirement_required,
    }]);
    let mut files = valid_files();
    files.push(("workspace/extension-layout.json", layout));
    archive(&manifest, &files)
}

fn archive_with_configuration_template(template: &[u8]) -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["extensions"] = json!([{
        "key": "extensions/shopify",
        "id": "acme.shopify",
        "version": ">=2.1.0 <3.0.0",
        "required": true,
        "configuration_template": {
            "path": "extensions/shopify.json",
            "sha256": digest(template)
        }
    }]);
    let mut files = valid_files();
    files.push(("extensions/shopify.json", template));
    archive(&manifest, &files)
}

fn archive(manifest: &Value, files: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = serde_json::to_vec(manifest).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut builder = Builder::new(&mut tar_bytes);
        append_file(&mut builder, SOLUTION_PACK_MANIFEST_PATH, &manifest);
        for (path, bytes) in files {
            append_file(&mut builder, path, bytes);
        }
        builder.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn custom_archive(entries: &[(&[u8], EntryType, &[u8])]) -> Vec<u8> {
    let mut tar_bytes = Vec::new();
    {
        let mut builder = Builder::new(&mut tar_bytes);
        for (path, kind, bytes) in entries {
            let mut header = Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(*kind);
            header.as_mut_bytes()[..path.len()].copy_from_slice(path);
            header.set_cksum();
            builder.append(&header, *bytes).unwrap();
        }
        builder.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn append_file(builder: &mut Builder<&mut Vec<u8>>, path: &str, bytes: &[u8]) {
    let mut header = Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder.append_data(&mut header, path, bytes).unwrap();
}

fn assert_invalid(archive: &[u8], expected: &str) {
    let error = ValidatedSolutionPack::from_tar_zst(archive).unwrap_err();
    assert!(
        error.to_string().contains(expected),
        "expected '{expected}' in '{error}'"
    );
}

fn asset_manifest(bytes: &[u8], purpose: &str, media_type: &str) -> Value {
    json!({
        "manifest_version": 1,
        "id": "attricat.brand",
        "name": "Brand",
        "version": "1.0.0",
        "description": "Brand assets",
        "attricat": {"host_api": ">=1.0.0, <2.0.0"},
        "resources": {"presentation_assets": [{
            "key": "assets/brand-logo",
            "path": "assets/brand-logo.svg",
            "required": true,
            "purpose": purpose,
            "media_type": media_type,
            "sha256": digest(bytes)
        }]}
    })
}

trait ReplaceAscii {
    fn replace_ascii(&self, from: &[u8], to: &[u8]) -> Vec<u8>;
}

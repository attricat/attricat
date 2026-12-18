use crate::support;

use std::{collections::BTreeSet, io::Cursor};

use api::{
    account::{Password, hash_password},
    extension_installer::ExtensionInstaller,
    extensions::ExtensionPackage,
    repository::AttricatRepository,
    solution_packs::MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES,
    storage::FakeObjectStore,
};
use reqwest::header::SET_COOKIE;
use sha2::{Digest, Sha256};
use support::*;

mod application;
mod checks;
mod extensions;
mod inspection;
pub(crate) mod installs;
mod planning;
mod sample_data;
pub(crate) mod workspace_settings;

const SAMPLE: &[u8] = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/navy-shirt","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"Sample Navy Shirt"}],"relationships":[]}]}"#;
pub(crate) const PRODUCT_BLUEPRINT: &[u8] = br#"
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
# source-only marker: BLUEPRINT_SOURCE_SECRET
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
attributes:
  - code: name
    value_type: string
"#;

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn valid_archive() -> Vec<u8> {
    archive_with_blueprint(PRODUCT_BLUEPRINT)
}

pub(crate) fn archive_with_sample_data() -> Vec<u8> {
    archive_with_sample_blueprint(PRODUCT_BLUEPRINT)
}

fn archive_with_sample_blueprint(blueprint: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,
        "id":"attricat.samples",
        "name":"Sample pack",
        "version":"1.0.0",
        "description":"Explicit synthetic samples",
        "attricat":{"host_api":"^1.0"},
        "resources":{
            "blueprints":[{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(blueprint)}],
            "sample_data":{"key":"sample-data/default","path":"sample-data/sample-data.json","sha256":digest(SAMPLE)}
        }
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", blueprint);
        append_file(&mut tar, "sample-data/sample-data.json", SAMPLE);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_sample(version: &str, blueprint: &[u8], sample: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,
        "id":"attricat.samples",
        "name":"Sample pack",
        "version":version,
        "description":"Explicit synthetic samples",
        "attricat":{"host_api":"^1.0"},
        "resources":{
            "blueprints":[{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(blueprint)}],
            "sample_data":{"key":"sample-data/default","path":"sample-data/sample-data.json","sha256":digest(sample)}
        }
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", blueprint);
        append_file(&mut tar, "sample-data/sample-data.json", sample);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_rejected_context_resource() -> Vec<u8> {
    const CONTEXT: &[u8] =
        br#"{"format_version":1,"code":"web","data":{},"parent":"system/default"}"#;
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.rejected-context",
        "name": "Rejected context",
        "version": "1.0.0",
        "description": "Contexts are not pack resources",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "blueprints": [{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(PRODUCT_BLUEPRINT)}],
            "contexts": [{"key":"contexts/web","path":"contexts/web.json","required":true,"sha256":digest(CONTEXT)}]
        }
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "contexts/web.json", CONTEXT);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_guidance_and_checks() -> Vec<u8> {
    const README: &[u8] = b"# Guided setup\n\nSee [publishing](#publishing).";
    const CHECKLIST: &[u8] = br#"{"format_version":1,"items":[{"key":"checklist/publish","title":"Publish product","markdown":"Publish the product.","check":"checks/product-published"}]}"#;
    const CHECKS: &[u8] = br#"{"format_version":1,"checks":[{"key":"checks/product-published","title":"Product is published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}}]}"#;
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,
        "id":"attricat.guidance",
        "name":"Guided pack",
        "version":"1.0.0",
        "description":"Guidance and informational checks",
        "attricat":{"host_api":"^1.0"},
        "resources":{"blueprints":[{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(PRODUCT_BLUEPRINT)}]},
        "documentation":{
            "readme":{"path":"README.md","sha256":digest(README)},
            "setup_checklist":{"path":"setup/checklist.json","sha256":digest(CHECKLIST)}
        },
        "checks":{"path":"checks/checks.json","sha256":digest(CHECKS)}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "README.md", README);
        append_file(&mut tar, "setup/checklist.json", CHECKLIST);
        append_file(&mut tar, "checks/checks.json", CHECKS);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_blueprint(product_blueprint: &[u8]) -> Vec<u8> {
    archive_with_options(product_blueprint)
}

fn archive_with_two_blueprints() -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.two-blueprints",
        "name": "Two blueprints",
        "version": "1.0.0",
        "description": "Retry fixture",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": [
            {"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(PRODUCT_BLUEPRINT)},
            {"key":"blueprints/category","path":"blueprints/category.yaml","required":true,"sha256":digest(CATEGORY_BLUEPRINT)}
        ]}
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "blueprints/category.yaml", CATEGORY_BLUEPRINT);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_reverse_order_dependency() -> Vec<u8> {
    const DEPENDENT_PRODUCT: &[u8] = br#"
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
  - code: category
    value_type: relationship
    target_blueprint: blueprints/category
"#;
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.reverse-order",
        "name": "Reverse order",
        "version": "1.0.0",
        "description": "Declaration order differs from dependency order",
        "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": [
            {"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(DEPENDENT_PRODUCT)},
            {"key":"blueprints/category","path":"blueprints/category.yaml","required":true,"sha256":digest(CATEGORY_BLUEPRINT)}
        ]}
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", DEPENDENT_PRODUCT);
        append_file(&mut tar, "blueprints/category.yaml", CATEGORY_BLUEPRINT);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_all_checks() -> Vec<u8> {
    const TEMPLATE: &[u8] = br#"{"nested":{"enabled":true},"list":[1,2]}"#;
    let navigation = serde_json::to_vec(&json!({
        "format_version":1,
        "kind":"explore_navigation",
        "entries":[{"blueprint":"blueprints/product"}]
    }))
    .unwrap();
    let layout = serde_json::to_vec(&json!({
        "format_version":1,
        "kind":"extension_layout",
        "entries":[{"contribution":"acme.layout:nav","outlet":"navigation","promoted":true,"required":true}]
    })).unwrap();
    let checks = serde_json::to_vec(&json!({
        "format_version":1,
        "checks":[
            {"key":"checks/published","title":"Published","predicate":{"type":"blueprint_published","blueprint":"blueprints/product"}},
            {"key":"checks/installed","title":"Installed","predicate":{"type":"extension_installed","extension":"extensions/layout"}},
            {"key":"checks/enabled","title":"Enabled","predicate":{"type":"extension_enabled","extension":"extensions/layout"}},
            {"key":"checks/configured","title":"Configured","predicate":{"type":"extension_configuration_matches","extension":"extensions/layout"}},
            {"key":"checks/navigation","title":"Navigation","predicate":{"type":"explore_navigation_entry_present","blueprint":"blueprints/product"}},
            {"key":"checks/layout","title":"Layout","predicate":{"type":"workspace_extension_layout_placement_present","contribution":"acme.layout:nav"}}
        ]
    })).unwrap();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,
        "id":"attricat.all-checks",
        "name":"All checks",
        "version":"1.0.0",
        "description":"All informational check predicates",
        "attricat":{"host_api":"^1.0"},
        "resources":{
            "blueprints":[{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(PRODUCT_BLUEPRINT)}],
            "workspace_settings":[
                {"key":"workspace/explore-navigation","path":"workspace/explore-navigation.json","required":true,"sha256":digest(&navigation)},
                {"key":"workspace/extension-layout","path":"workspace/extension-layout.json","required":true,"sha256":digest(&layout)}
            ]
        },
        "extensions":[{"key":"extensions/layout","id":"acme.layout","version":"^1.0","required":true,"configuration_template":{"path":"extensions/layout.json","sha256":digest(TEMPLATE)}}],
        "checks":{"path":"checks/checks.json","sha256":digest(&checks)}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "workspace/explore-navigation.json", &navigation);
        append_file(&mut tar, "workspace/extension-layout.json", &layout);
        append_file(&mut tar, "extensions/layout.json", TEMPLATE);
        append_file(&mut tar, "checks/checks.json", &checks);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_checklist(checklist: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,
        "id":"attricat.checklist",
        "name":"Checklist",
        "version":"1.0.0",
        "description":"Checklist boundary",
        "attricat":{"host_api":"^1.0"},
        "resources":{"blueprints":[{"key":"blueprints/product","path":"blueprints/product.yaml","required":true,"sha256":digest(PRODUCT_BLUEPRINT)}]},
        "documentation":{"setup_checklist":{"path":"setup/checklist.json","sha256":digest(checklist)}}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "setup/checklist.json", checklist);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_extension_requirement(required: bool) -> Vec<u8> {
    archive_with_extension_template(required, br#"{"endpoint":"TEMPLATE_VALUE_SENTINEL"}"#)
}

fn archive_with_extension_template(required: bool, template: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.extensions",
        "name": "Extension requirements",
        "version": "1.0.0",
        "description": "Extension requirement test",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "blueprints": [{
                "key": "blueprints/product",
                "path": "blueprints/product.yaml",
                "required": true,
                "sha256": digest(PRODUCT_BLUEPRINT)
            }]
        },
        "extensions": [{
            "key": "extensions/shopify",
            "id": "acme.shopify",
            "version": ">=2.1.0 <3.0.0",
            "required": required,
            "configuration_template": {
                "path": "extensions/shopify.json",
                "sha256": digest(template)
            }
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "extensions/shopify.json", template);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_blueprint_view_extensions() -> Vec<u8> {
    let blueprint = std::str::from_utf8(PRODUCT_BLUEPRINT)
        .unwrap()
        .replacen(
            "views:\n",
            r#"views:
  detail:
    type: stack
    extensions: [acme.layout/action, acme.later/assist]
"#,
            1,
        )
        .into_bytes();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.blueprint-layout",
        "name": "Blueprint extension layout",
        "version": "1.0.0",
        "description": "Record blueprint contribution defaults",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "blueprints": [{
                "key": "blueprints/product",
                "path": "blueprints/product.yaml",
                "required": true,
                "sha256": digest(&blueprint)
            }]
        },
        "extensions": [{
            "key": "extensions/layout",
            "id": "acme.layout",
            "version": "^1.0",
            "required": true
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", &blueprint);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_extension_layout() -> Vec<u8> {
    let layout = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": [{
            "contribution": "acme.layout:nav",
            "outlet": "navigation",
            "promoted": true,
            "required": true,
        }],
    }))
    .unwrap();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.extension-layout",
        "name": "Extension layout",
        "version": "1.0.0",
        "description": "Extension contribution defaults",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "workspace_settings": [{
                "key": "workspace/extension-layout",
                "path": "workspace/extension-layout.json",
                "required": true,
                "sha256": digest(&layout)
            }]
        },
        "extensions": [{
            "key": "extensions/layout",
            "id": "acme.layout",
            "version": "^1.0",
            "required": true
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "workspace/extension-layout.json", &layout);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_both_workspace_settings(extension_layout_first: bool) -> Vec<u8> {
    let navigation = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "explore_navigation",
        "entries": [{"blueprint": "blueprints/product"}],
    }))
    .unwrap();
    let layout = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "extension_layout",
        "entries": [{
            "contribution": "acme.layout:nav",
            "outlet": "navigation",
            "required": true,
        }],
    }))
    .unwrap();
    let navigation_resource = json!({
        "key": "workspace/explore-navigation",
        "path": "workspace/explore-navigation.json",
        "required": true,
        "sha256": digest(&navigation),
    });
    let layout_resource = json!({
        "key": "workspace/extension-layout",
        "path": "workspace/extension-layout.json",
        "required": true,
        "sha256": digest(&layout),
    });
    let workspace_settings = if extension_layout_first {
        vec![layout_resource, navigation_resource]
    } else {
        vec![navigation_resource, layout_resource]
    };
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.both-settings",
        "name": "Both settings",
        "version": "1.0.0",
        "description": "Both bounded workspace settings",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "blueprints": [{
                "key": "blueprints/product",
                "path": "blueprints/product.yaml",
                "required": true,
                "sha256": digest(PRODUCT_BLUEPRINT)
            }],
            "workspace_settings": workspace_settings
        },
        "extensions": [{
            "key": "extensions/layout",
            "id": "acme.layout",
            "version": "^1.0",
            "required": true
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "workspace/explore-navigation.json", &navigation);
        append_file(&mut tar, "workspace/extension-layout.json", &layout);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

pub(crate) fn archive_with_explore_navigation() -> Vec<u8> {
    archive_with_explore_navigation_roles(&[])
}

fn archive_with_explore_navigation_roles(role_codes: &[&str]) -> Vec<u8> {
    archive_with_navigation_document(json!({
        "format_version": 1,
        "kind": "explore_navigation",
        "entries": [{
            "blueprint": "blueprints/product",
            "visible_to_role_codes": role_codes,
        }],
    }))
}

fn archive_with_navigation_document(navigation: Value) -> Vec<u8> {
    let navigation = serde_json::to_vec(&navigation).unwrap();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.navigation",
        "name": "Navigation",
        "version": "1.0.0",
        "description": "Explore navigation defaults",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "blueprints": [{
                "key": "blueprints/product",
                "path": "blueprints/product.yaml",
                "required": true,
                "sha256": digest(PRODUCT_BLUEPRINT)
            }],
            "workspace_settings": [{
                "key": "workspace/explore-navigation",
                "path": "workspace/explore-navigation.json",
                "required": true,
                "sha256": digest(&navigation)
            }]
        }
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "blueprints/product.yaml", PRODUCT_BLUEPRINT);
        append_file(&mut tar, "workspace/explore-navigation.json", &navigation);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn archive_with_options(product_blueprint: &[u8]) -> Vec<u8> {
    archive_with_pack_id(product_blueprint, "attricat.ecommerce")
}

pub(crate) fn archive_with_pack_id(product_blueprint: &[u8], pack_id: &str) -> Vec<u8> {
    release_archive(
        pack_id,
        "1.2.0",
        &[("blueprints/product", product_blueprint)],
    )
}

fn release_archive(pack_id: &str, version: &str, blueprints: &[(&str, &[u8])]) -> Vec<u8> {
    let resources = blueprints
        .iter()
        .map(|(key, definition)| {
            json!({
                "key": key,
                "path": format!("{key}.yaml"),
                "required": true,
                "sha256": digest(definition),
            })
        })
        .collect::<Vec<_>>();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": pack_id,
        "name": "Release test pack",
        "version": version,
        "description": "Later-release fixture",
        "attricat": {"host_api": ">=1.0.0, <2.0.0"},
        "resources": {"blueprints": resources},
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        for (key, definition) in blueprints {
            append_file(&mut tar, &format!("{key}.yaml"), definition);
        }
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

async fn install_layout_extension(pool: &PgPool) -> Uuid {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let release_id = Uuid::new_v4();
    let extension_manifest = json!({
        "manifest_version": 1,
        "name": "Layout extension",
        "version": "1.0.0",
        "description": "Layout extension test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.layout", "host_api": "^1.0"},
        "permissions": [],
        "artifacts": [{"id":"client","kind":"client_frame","path":"client.js"}],
        "ui": [
            {
                "id": "nav",
                "version": 1,
                "kind": "embedded",
                "artifact": "client",
                "outlet": "navigation"
            },
            {
                "id": "action",
                "version": 1,
                "kind": "action",
                "outlet": "record_action", "view": "detail",
                "title": "Act",
                "invoke": {"command": "act"}
            }
        ]
    });
    sqlx::query("INSERT INTO installed_extension_releases (id,workspace_id,extension_id,version,manifest,manifest_sha256,source) VALUES ($1,$2,'acme.layout','1.0.0',$3,$4,'side_load')")
        .bind(release_id)
        .bind(workspace_id)
        .bind(extension_manifest)
        .bind("2".repeat(64))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO extension_installations (id,workspace_id,extension_id,installed_release_id,state,configuration) VALUES ($1,$2,'acme.layout',$3,'disabled','{}'::jsonb)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(release_id)
        .execute(pool)
        .await
        .unwrap();
    release_id
}

fn bearer_client(secret: &str) -> Client {
    Client::builder()
        .default_headers({
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                "authorization",
                reqwest::header::HeaderValue::from_str(&format!("Bearer {secret}")).unwrap(),
            );
            headers
        })
        .build()
        .unwrap()
}

fn session_cookies(response: &reqwest::Response) -> (String, String) {
    let cookies: Vec<_> = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| {
            value
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect();
    (cookies[0].clone(), cookies[1].clone())
}

fn principal_client(user_id: Uuid) -> Client {
    Client::builder()
        .default_headers({
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                "x-attricat-user-id",
                reqwest::header::HeaderValue::from_str(&user_id.to_string()).unwrap(),
            );
            headers.insert(
                "x-attricat-workspace-id",
                reqwest::header::HeaderValue::from_static(BOOTSTRAP_WORKSPACE_ID),
            );
            headers
        })
        .build()
        .unwrap()
}

async fn create_principal_with_role(pool: &PgPool, email: &str, role_id: &str) -> Uuid {
    let user_id = Uuid::new_v4();
    let membership_id = Uuid::new_v4();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(user_id)
        .bind(email)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4::uuid, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(membership_id)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
    user_id
}

async fn create_pat(client: &Client, base_url: &str, permissions: &[&str]) -> String {
    let response = client
        .post(format!("{base_url}/personal-access-tokens"))
        .json(&json!({"label": Uuid::new_v4().to_string(), "permissions": permissions}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json::<Value>().await.unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn inspect(client: &Client, base_url: &str, archive: Vec<u8>) -> reqwest::Response {
    client
        .post(format!("{base_url}/solution-packs/inspect"))
        .header("content-type", "application/zstd")
        .body(archive)
        .send()
        .await
        .unwrap()
}

async fn create_plan(
    client: &Client,
    base_url: &str,
    archive: Vec<u8>,
    prefix: &str,
) -> reqwest::Response {
    create_plan_with_publication(client, base_url, archive, prefix, "draft").await
}

async fn create_plan_with_publication(
    client: &Client,
    base_url: &str,
    archive: Vec<u8>,
    prefix: &str,
    publication: &str,
) -> reqwest::Response {
    client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix={prefix}&blueprint_publication={publication}"
        ))
        .header("content-type", "application/zstd")
        .body(archive)
        .send()
        .await
        .unwrap()
}

async fn create_plan_with_maps(
    client: &Client,
    base_url: &str,
    archive: Vec<u8>,
    prefix: &str,
    publication: &str,
    mappings: &[(&str, &str)],
) -> reqwest::Response {
    let archive = reqwest::multipart::Part::bytes(archive)
        .file_name("pack.tar.zst")
        .mime_str("application/zstd")
        .unwrap();
    let mut form = reqwest::multipart::Form::new().part("archive", archive);
    for (key, code) in mappings {
        form = form.text(
            "blueprint_map",
            json!({"key": key, "code": code}).to_string(),
        );
    }
    client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix={prefix}&blueprint_publication={publication}"
        ))
        .multipart(form)
        .send()
        .await
        .unwrap()
}

async fn apply_plan(client: &Client, base_url: &str, plan_id: &str) -> reqwest::Response {
    client
        .post(format!("{base_url}/solution-packs/plans/{plan_id}/apply"))
        .send()
        .await
        .unwrap()
}

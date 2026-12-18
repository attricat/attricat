use crate::support;

use api::extensions::UiOutlet;
use api::states::{ExtensionState, HttpDeliveryState};
use api::value_type::ValueType;
use std::{io::Cursor, path::Path, sync::Arc};

use api::task_worker::TaskHandler;
use api::{
    agent_tools::execute_read,
    extension_installer::{ExtensionInstaller, installed_artifact_key},
    extensions::RenderingMode,
    model::{CreateBlueprint, NewAttributeValue},
    repository::{
        AttricatRepository, ExtensionAttricatBatch, ExtensionAttricatIntent,
        ExtensionAttricatIntentStatus,
    },
    storage::{FakeObjectStore, ObjectStore},
};
use async_trait::async_trait;
use support::{
    METRICS_TOKEN, Value, append_file, authenticated_client, bootstrap_workspace_id,
    build_test_component, is_published, json, publish_in_channel, start_server_with_config,
    start_server_with_object_store,
};
use uuid::Uuid;

mod allowlist;
mod artifacts_transfers;
mod attricat_data;
mod client_contributions;
mod lifecycle;
mod operations;
mod storage;

const ARTIFACT_BYTES: &[u8] = b"server bytes";
const SYNC_BLUEPRINT: &str = r#"
format_version: 1
code: extension_sync_item
name: Extension sync item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [external_id]
attributes:
  - code: external_id
    value_type: string
  - code: title
    value_type: string
"#;

#[derive(Clone, Copy)]
enum ArtifactUploadFault {
    FailUpload,
    DeleteMetadataBeforeCompletion,
}

struct FaultingArtifactStore {
    inner: Arc<FakeObjectStore>,
    pool: sqlx::PgPool,
    fault: tokio::sync::Mutex<ArtifactUploadFault>,
}

impl FaultingArtifactStore {
    fn new(inner: Arc<FakeObjectStore>, pool: sqlx::PgPool, fault: ArtifactUploadFault) -> Self {
        Self {
            inner,
            pool,
            fault: tokio::sync::Mutex::new(fault),
        }
    }

    async fn set_fault(&self, fault: ArtifactUploadFault) {
        *self.fault.lock().await = fault;
    }
}

#[async_trait]
impl ObjectStore for FaultingArtifactStore {
    async fn put(
        &self,
        key: &str,
        object: api::storage::StoredObject,
    ) -> Result<(), api::storage::ObjectStoreError> {
        self.inner.put(key, object).await
    }
    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        content_type: Option<&str>,
    ) -> Result<(), api::storage::ObjectStoreError> {
        match *self.fault.lock().await {
            ArtifactUploadFault::FailUpload => {
                Err(api::storage::ObjectStoreError::Operation("fault"))
            }
            ArtifactUploadFault::DeleteMetadataBeforeCompletion => {
                self.inner.put_file(key, path, content_type).await?;
                let id = key
                    .rsplit('/')
                    .next()
                    .and_then(|id| id.parse::<Uuid>().ok())
                    .expect("output key ends in artifact UUID");
                sqlx::query("DELETE FROM extension_operation_artifacts WHERE id=$1")
                    .bind(id)
                    .execute(&self.pool)
                    .await
                    .map_err(|_| api::storage::ObjectStoreError::Operation("fault"))?;
                Ok(())
            }
        }
    }
    async fn get(
        &self,
        key: &str,
    ) -> Result<api::storage::StoredObject, api::storage::ObjectStoreError> {
        self.inner.get(key).await
    }
    async fn get_stream(
        &self,
        key: &str,
    ) -> Result<api::storage::StoredObjectStream, api::storage::ObjectStoreError> {
        self.inner.get_stream(key).await
    }
    async fn get_range(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<api::storage::StoredObject, api::storage::ObjectStoreError> {
        self.inner.get_range(key, range).await
    }
    async fn get_range_stream(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<api::storage::StoredObjectStream, api::storage::ObjectStoreError> {
        self.inner.get_range_stream(key, range).await
    }
    async fn delete(&self, key: &str) -> Result<(), api::storage::ObjectStoreError> {
        self.inner.delete(key).await
    }
    async fn readiness(&self) -> Result<(), api::storage::ObjectStoreError> {
        self.inner.readiness().await
    }
}

fn release_archive(version: &str, dependencies: Value, artifact_bytes: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Acme extension",
        "version": version,
        "description": "extension integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.extension", "host_api": "^1.0"},
        "permissions": ["network.request"],
        "host_permissions": [{
            "id": "api-read",
            "matches": ["https://api.acme.example/v1/*"],
            "methods": ["GET"]
        }],
        "artifacts": [{
            "id": "server",
            "kind": "server_wasm",
            "path": "server.wasm"
        }],
        "configuration": {
            "version": 1,
            "schema": {"type": "object", "required": ["endpoint"], "properties": {"endpoint": {"type": "string"}}, "additionalProperties": false}
        },
        "dependencies": dependencies
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "server.wasm", artifact_bytes);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn artifact_stream_component() -> Vec<u8> {
    build_test_component(
        "attricat-artifact-test-component",
        "artifact-stream-test.component.wasm",
    )
}

fn transfer_test_component() -> Vec<u8> {
    build_test_component(
        "attricat-extension-transfer-test-component",
        "transfer-test.component.wasm",
    )
}

fn transfer_test_archive(component: &[u8]) -> Vec<u8> {
    let operations: Vec<Value> = ["probe", "redirect", "fetch", "deliver"]
        .iter().map(|id| json!({"id":id,"handler":id,"request_schema":{"type":"object"},"max_request_bytes":1024,"max_checkpoint_bytes":1024}))
        .collect();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version":1,"name":"Transfer probe","version":"1.0.0",
        "description":"Real host transfer policy fixture","icons":{"48":"icon.png"},
        "attricat":{"id":"acme.transfer-probe","host_api":">=1.0.0, <2.0.0"},
        "permissions":["network.request","artifacts.read","artifacts.write"],
        "host_permissions":[
            {"id":"api","matches":["https://api.example.com/v1/*"],"methods":["GET"],"max_transfer_bytes":16777216},
            {"id":"redirect","matches":["https://httpbin.org/redirect/*"],"methods":["GET"],"max_transfer_bytes":16777216,"timeout_ms":30000},
            {"id":"source","matches":["https://httpbin.org/bytes/*"],"methods":["GET"],"max_transfer_bytes":16777216,"timeout_ms":30000},
            {"id":"target","matches":["https://httpbin.org/*"],"methods":["PUT"],"max_transfer_bytes":16777216,"timeout_ms":30000}
        ],
        "artifacts":[{"id":"server","kind":"server_wasm","path":"server.wasm"}],
        "configuration":{"version":1,"schema":{"type":"object","additionalProperties":false}},
        "server":{"operations":operations}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "server.wasm", component);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn artifact_operation_release_archive(extension_id: &str, component: &[u8]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Artifact operation extension",
        "version": "1.0.0",
        "description": "artifact WIT runtime integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": ">=1.0.0, <2.0.0"},
        "permissions": ["artifacts.read", "artifacts.write"],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "server": {"operations": [{
            "id": "copy", "handler": "copy", "request_schema": {"type": "object"},
            "max_request_bytes": 1024, "max_checkpoint_bytes": 1024
        }]}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "server.wasm", component);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn operation_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Operation extension",
        "version": "1.0.0",
        "description": "durable operation integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": ">=1.0.0, <2.0.0"},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "server": {"operations": [{
            "id": "import", "handler": "import", "request_schema": {"type": "object"},
            "max_request_bytes": 1024, "max_checkpoint_bytes": 1024
        }]}
    })).unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn event_contract_release_archive(extension_id: &str, producer: bool) -> Vec<u8> {
    let contracts = if producer {
        json!({"exports": [{"id": "inventory", "version": "1.0.0", "event_type": "plugin.acme.producer.inventory_changed.v1", "schema": {"type": "object"}, "max_payload_bytes": 1024}], "consumes": []})
    } else {
        json!({"exports": [], "consumes": [{"provider": "acme.producer", "contract": "inventory", "version": "^1.0"}]})
    };
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Event contract extension",
        "version": "1.0.0",
        "description": "extension event contract integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": if producer { json!(["events.emit"]) } else { json!(["events.subscribe"]) },
        "event_contracts": contracts,
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": if producer { json!({"event_handlers": []}) } else { json!({"event_handlers": [{"id": "consume-inventory", "event_types": ["plugin.acme.producer.inventory_changed.v1"], "handler": "handle-event"}]})}
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn storage_client_release_archive(version: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Storage client extension",
        "version": version,
        "description": "extension storage integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.storage", "host_api": "^1.0"},
        "permissions": ["storage.extension"],
        "optional_permissions": ["client.record_tab"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [{"id": "panel", "version": 1, "kind": "tab", "artifact": "client", "outlet": "record_tab", "view": "detail", "title": "Panel"}]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "client.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn client_release_archive_for_outlet(
    extension_id: &str,
    contribution_id: &str,
    outlet: &str,
) -> Vec<u8> {
    // Record tabs are titled tabs; every other frame outlet is embedded.
    let record_tab = outlet == "record_tab";
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Client extension",
        "version": "1.0.0",
        "description": "client runtime integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["configuration.read"],
        "optional_permissions": match outlet {
            "record_tab" => vec!["client.record_tab"],
            "blueprint_attribute_configuration" => vec!["client.blueprint_configuration"],
            _ => vec![],
        },
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "attribute_types": [{
            "id": "money", "version": "1.0.0", "primitive": "number",
            "value_schema": {"minimum": 0},
            "configuration_schema": {"type": "object", "properties": {"currency": {"type": "string"}}, "required": ["currency"]}
        }],
        "artifacts": [{
            "id": "client",
            "kind": "client_frame",
            "path": "client.js"
        }],
        "ui": [{
            "id": contribution_id,
            "version": 1,
            "kind": if record_tab { "tab" } else { "embedded" },
            "artifact": "client",
            "outlet": outlet,
            "view": record_tab.then_some("detail"),
            "title": record_tab.then_some("Panel")
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "client.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

/// A release whose only UI is an Explorer table cell; the cell names no artifact.
fn cell_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Cell extension",
        "version": "1.0.0",
        "description": "declarative table cell integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": [],
        "optional_permissions": ["client.explorer_table_cell"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [{
            "id": format!("{extension_id}.amount"),
            "version": 1,
            "kind": "cell",
            "outlet": "explorer_table_cell",
            "cell": {
                "value_types": ["number"],
                "props": {
                    "precision": {"type": "integer", "minimum": 0, "maximum": 4},
                    "unit": {"type": "string", "max_length": 8}
                },
                "display": {"type": "number", "precision": {"prop": "precision"}, "unit": {"prop": "unit"}}
            }
        }]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "client.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

fn client_release_archive(extension_id: &str) -> Vec<u8> {
    client_release_archive_for_outlet(extension_id, "panel", "record_tab")
}

fn client_release_archive_with_navigation(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Navigable client extension",
        "version": "1.0.0",
        "description": "client runtime integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [
            {"id": "workbench", "version": 1, "kind": "route", "artifact": "client", "title": "Workbench"},
            {"id": "workbench-nav", "version": 1, "kind": "navigation", "route": "workbench", "title": "Workbench"}
        ]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "client.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

const KEYED_SYNC_BLUEPRINT: &str = r#"
format_version: 1
code: extension_keyed_item
name: Extension keyed item
kind: record
unique_keys:
  - code: external_id
    attributes: [external_id]
views:
  dropdown_option:
    type: dropdown_option
    fields: [external_id]
attributes:
  - code: external_id
    value_type: string
  - code: title
    value_type: string
"#;

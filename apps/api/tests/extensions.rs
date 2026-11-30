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

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attricat_upsert_create_writes_declared_relationships(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002))
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: r#"
format_version: 1
code: extension_linked_item
name: Extension linked item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [external_id]
attributes:
  - code: external_id
    value_type: string
  - code: related
    value_type: relationship
    target_blueprint: extension_linked_item
"#
            .into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let external_id = blueprint
        .attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let upsert = |key: &str, related: Vec<Uuid>| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: key.into(),
            relationships: vec![api::model::RelationshipTargets {
                attribute_id: None,
                attribute_code: Some("related".into()),
                context_id: None,
                target_record_ids: related,
            }],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: Some(external_id),
                attribute_code: None,
                context_id: None,
                value: json!(key),
            }],
        }],
    };
    let target = repository
        .execute_extension_attricat_batch(upsert("target", Vec::new()))
        .await
        .unwrap()[0]
        .record_id
        .unwrap();
    let created = repository
        .execute_extension_attricat_batch(upsert("source", vec![target, target]))
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let targets: Vec<Uuid> = sqlx::query_scalar(
        "SELECT relationship_target_record_id FROM attribute_values WHERE record_id = $1 AND active AND relationship_target_record_id IS NOT NULL",
    )
    .bind(created[0].record_id.unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(targets, vec![target]);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attricat_upsert_is_idempotent_and_emits_a_change_feed(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002))
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let attributes = &blueprint.attributes;
    let external_id = attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let batch = |key: &str, title: &str| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item-1".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: "external-1".into(),
            relationships: vec![],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![
                NewAttributeValue::Scalar {
                    attribute_id: Some(external_id),
                    attribute_code: None,
                    context_id: None,
                    value: json!("external-1"),
                },
                NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some("title".into()),
                    context_id: None,
                    value: json!(title),
                },
            ],
        }],
    };
    let created = repository
        .execute_extension_attricat_batch(batch("batch-1", "first"))
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let record_id = created[0].record_id.unwrap();
    let replay = repository
        .execute_extension_attricat_batch(batch("batch-1", "first"))
        .await
        .unwrap();
    assert_eq!(
        replay[0].status,
        ExtensionAttricatIntentStatus::AlreadyApplied
    );
    assert_eq!(replay[0].record_id, Some(record_id));
    let updated = repository
        .execute_extension_attricat_batch(batch("batch-2", "second"))
        .await
        .unwrap();
    assert_eq!(updated[0].record_id, Some(record_id));

    let record_version = repository
        .get_record(record_id)
        .await
        .unwrap()
        .unwrap()
        .blueprint_version;
    let snapshot = repository
        .extension_attricat_page(api::repository::ExtensionAttricatPageRequest {
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: record_version,
            context_id: None,
            publication_context_id: None,
            cursor: None,
            limit: 1,
        })
        .await
        .unwrap();
    assert_eq!(snapshot.records.len(), 1);
    // An export filter must never include withdrawn approvals. A channel is
    // only exportable while explicitly enabled by the workspace.
    let channel = repository
        .create_context(api::model::CreateAttributeContext {
            code: format!("export_{}", Uuid::new_v4().simple()),
            data: json!({}),
            parent_id: None,
        })
        .await
        .unwrap();
    let channel_id = channel.id;
    let workspace_id = Uuid::from_u128(0x00000000000040008000000000000002);
    let page_for_channel = || {
        repository.extension_attricat_page(api::repository::ExtensionAttricatPageRequest {
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: record_version,
            context_id: Some(channel_id),
            publication_context_id: Some(channel_id),
            cursor: None,
            limit: 10,
        })
    };
    assert!(
        page_for_channel().await.is_err(),
        "unconfigured channel must be rejected"
    );
    sqlx::query(
        "INSERT INTO publication_channels(workspace_id,context_id,enabled) VALUES($1,$2,true)",
    )
    .bind(workspace_id)
    .bind(channel_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(page_for_channel().await.unwrap().records.is_empty());
    let publisher_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,email) VALUES($1,$2)")
        .bind(publisher_id)
        .bind(format!("{publisher_id}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO record_channel_publications(workspace_id,record_id,context_id,published_at,published_by_user_id) VALUES($1,$2,$3,now(),$4)")
        .bind(workspace_id).bind(record_id).bind(channel_id).bind(publisher_id).execute(&pool).await.unwrap();
    assert_eq!(page_for_channel().await.unwrap().records.len(), 1);
    sqlx::query("UPDATE record_channel_publications SET published_at=NULL,published_by_user_id=NULL WHERE workspace_id=$1 AND record_id=$2 AND context_id=$3")
        .bind(workspace_id).bind(record_id).bind(channel_id).execute(&pool).await.unwrap();
    assert!(page_for_channel().await.unwrap().records.is_empty());
    sqlx::query(
        "UPDATE publication_channels SET enabled=false WHERE workspace_id=$1 AND context_id=$2",
    )
    .bind(workspace_id)
    .bind(channel_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        page_for_channel().await.is_err(),
        "disabled channel must be rejected"
    );
    let changes = repository
        .extension_attricat_changes(blueprint.blueprint.id, record_version, None, 1)
        .await
        .unwrap();
    assert_eq!(changes.events.len(), 1);
    assert_eq!(changes.events[0].aggregate_id, record_id);
    let cursor = changes
        .next_cursor
        .expect("the initial create and update are paged");
    repository
        .execute_extension_attricat_batch(batch("batch-3", "third"))
        .await
        .unwrap();
    let stable_tail = repository
        .extension_attricat_changes(blueprint.blueprint.id, record_version, Some(cursor), 1)
        .await
        .unwrap();
    assert_eq!(stable_tail.events.len(), 1);
    assert!(
        stable_tail.next_cursor.is_none(),
        "new events cannot enter an established cursor"
    );
    assert_eq!(
        repository
            .extension_attricat_changes(blueprint.blueprint.id, record_version, None, 10)
            .await
            .unwrap()
            .events
            .len(),
        3
    );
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

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_intents_use_unique_keys_and_withdraw_publications(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: KEYED_SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let external_id = blueprint
        .attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let upsert = |key: &str, lookup: &str, title: &str| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: lookup.into(),
            relationships: vec![],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: None,
                attribute_code: Some("title".into()),
                context_id: None,
                value: json!(title),
            }],
        }],
    };
    // The first upsert creates; it must write the key value itself.
    let mut first = upsert("u1", "EXT-1", "first");
    if let ExtensionAttricatIntent::Upsert { values, .. } = &mut first.intents[0] {
        values.push(NewAttributeValue::Scalar {
            attribute_id: Some(external_id),
            attribute_code: None,
            context_id: None,
            value: json!("EXT-1"),
        });
    }
    let created = repository
        .execute_extension_attricat_batch(first)
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let record_id = created[0].record_id.unwrap();

    // Publish the record in a channel; any later content change withdraws it.
    let channel = repository
        .create_context(api::model::CreateAttributeContext {
            code: format!("export_{}", Uuid::new_v4().simple()),
            data: json!({}),
            parent_id: None,
        })
        .await
        .unwrap();
    publish_in_channel(&pool, record_id, channel.id).await;
    assert!(is_published(&pool, record_id).await);

    // The declared key resolves the lookup with its normalization, so a
    // differently cased and spaced value updates the same record.
    let updated = repository
        .execute_extension_attricat_batch(upsert("u2", "  ext-1 ", "second"))
        .await
        .unwrap();
    assert_eq!(
        updated[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        updated[0].error
    );
    assert_eq!(updated[0].record_id, Some(record_id));
    assert!(
        !is_published(&pool, record_id).await,
        "an extension update withdraws publication"
    );
    let title: String = sqlx::query_scalar(
        "SELECT v.value_text FROM attribute_values v JOIN attributes a ON a.id=v.attribute_id WHERE v.record_id=$1 AND a.code='title' AND v.active",
    )
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(title, "second");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sideload_installs_a_validated_local_archive(pool: sqlx::PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool, store.clone()).await;
    let response = authenticated_client()
        .post(format!("{base}/extensions/sideload"))
        .header("content-type", "application/zstd")
        .body(release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::CREATED);
    let installation: Value = response.json().await.unwrap();
    assert_eq!(installation["extension_id"], "acme.extension");
    assert_eq!(installation["state"], "disabled");
    assert_eq!(store.object_count().await, 1);
    let client = authenticated_client();
    let listed: Value = client
        .get(format!("{base}/extensions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(installation, listed[0]);
    assert_eq!(installation["version"], "1.0.0");
    assert_eq!(installation["source"], "sideload");
    assert_eq!(installation["manifest"]["version"], "1.0.0");
    assert_eq!(installation["manifest_sha256"].as_str().unwrap().len(), 64);

    let upgraded: Value = client
        .post(format!("{base}/extensions/acme.extension/upgrade-archive"))
        .header("content-type", "application/zstd")
        .body(release_archive("1.1.0", json!([]), ARTIFACT_BYTES))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(upgraded["version"], "1.1.0");
    assert_eq!(upgraded["manifest"]["version"], "1.1.0");

    let quarantined: Value = client
        .post(format!("{base}/extensions/acme.extension/quarantine"))
        .json(&json!({"diagnostic_code": "manual_review"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(quarantined["state"], "quarantined");
    assert_eq!(quarantined["version"], "1.1.0");
    assert_eq!(quarantined["source"], "sideload");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabled_event_types_follow_authorized_consumption_contracts(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &event_contract_release_archive("acme.producer", true),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.producer", "capability", "events.emit")
        .await
        .unwrap();
    repository
        .grant_extension("acme.producer", "event_publish", "inventory")
        .await
        .unwrap();
    let producer = repository.enable_extension("acme.producer").await.unwrap();

    installer
        .install(
            "test",
            &event_contract_release_archive("acme.consumer", false),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.consumer", "capability", "events.subscribe")
        .await
        .unwrap();
    repository
        .grant_extension(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    repository.enable_extension("acme.consumer").await.unwrap();

    let event_types = repository.enabled_extension_event_types().await.unwrap();
    assert_eq!(
        event_types,
        vec!["plugin.acme.producer.inventory_changed.v1"]
    );
    repository
        .ensure_event_consumer("attricat.extensions.wasm")
        .await
        .unwrap();
    let producer_installation = repository
        .runtime_extension_installation("acme.producer", producer.installed_release_id)
        .await
        .unwrap()
        .expect("the producer is enabled");
    repository
        .emit_extension_event_with(
            &producer_installation,
            "inventory",
            "inventory_item",
            Uuid::new_v4(),
            json!({}),
        )
        .await
        .unwrap();
    repository
        .materialize_event_delivery_tasks("attricat.extensions.wasm", &event_types)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM event_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );

    repository.disable_extension("acme.consumer").await.unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .revoke_extension_grant(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .grant_extension(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    repository.enable_extension("acme.consumer").await.unwrap();
    repository
        .quarantine_extension("acme.consumer", "test")
        .await
        .unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_extension_without_configuration_runs_once_enabled(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let mut archive = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Unconfigured extension",
        "version": "1.0.0",
        "description": "extension integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.unconfigured", "host_api": "^1.0"},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {}
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &archive);
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    archive = zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap();
    installer.install("test", &archive).await.unwrap();

    let enabled = repository
        .enable_extension("acme.unconfigured")
        .await
        .unwrap();

    let runtime = repository
        .runtime_extension_installation("acme.unconfigured", enabled.installed_release_id)
        .await
        .unwrap();
    assert!(runtime.is_some());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabling_refuses_a_configuration_that_does_not_fit_its_schema(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();

    // The schema requires `endpoint`, which nobody has set yet.
    assert!(matches!(
        repository.enable_extension("acme.extension").await,
        Err(api::repository::RepositoryError::InvalidExtension(_))
    ));

    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://api.acme.example"}),
        )
        .await
        .unwrap();
    repository.enable_extension("acme.extension").await.unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn navigation_contributions_target_same_release_routes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &client_release_archive_with_navigation("acme.navigation"),
        )
        .await
        .unwrap();
    repository
        .enable_extension("acme.navigation")
        .await
        .unwrap();

    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let navigation = contributions
        .iter()
        .find(|item| item.id == "workbench-nav")
        .unwrap();
    assert_eq!(navigation.route.as_deref(), Some("workbench"));
    assert_eq!(
        navigation.outlet,
        Some(api::extensions::UiOutlet::Navigation)
    );
    assert_eq!(navigation.navigation_group.as_deref(), Some("grouped"));
    assert_eq!(navigation.artifact_key, None);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabled_client_contributions_are_hidden_after_state_changes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));

    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive_for_outlet(
                "acme.client",
                "panel",
                "blueprint_attribute_configuration",
            ),
        )
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );

    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(contributions.len(), 1);
    assert_eq!(contributions[0].id, "panel");
    assert_eq!(
        contributions[0].artifact_key,
        Some(format!(
            "extensions/v1/{}/client",
            contributions[0].installed_release_id
        ))
    );
    assert_eq!(contributions[0].contribution_key, "acme.client:panel");

    // Layout hides are evaluated after the enabled/grant runtime gate. The
    // stored key survives removal so toggling visibility restores the same
    // contribution without an installation-time ordering contract.
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": [],
                    "hidden": ["acme.client:panel"]
                }
            }
        }))
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": { "order": [], "hidden": [] }
            }
        }))
        .await
        .unwrap();
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .len(),
        1
    );

    repository.disable_extension("acme.client").await.unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    repository.enable_extension("acme.client").await.unwrap();
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()[0]
            .contribution_key,
        "acme.client:panel"
    );
    repository
        .quarantine_extension("acme.client", "test")
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspace_extension_settings_audit_once_with_the_request_actor(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let actor = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'extension-admin@example.test')")
        .bind(actor)
        .execute(&pool)
        .await
        .unwrap();
    let request_id = Uuid::new_v4();
    let repository = AttricatRepository::new(pool.clone(), workspace).with_audit_context(
        api::repository::AuditContext {
            actor_user_id: Some(actor),
            actor_token_id: None,
            request_id,
            correlation_id: Uuid::new_v4(),
            action: "attricat.workspace.update".into(),
            authorization_scope: json!({"permission": "extensions.manage"}),
            target: json!({"type": "workspace"}),
            metadata: json!({"method": "PUT"}),
            agent: None,
        },
    );
    repository
        .update_workspace_extension_layout(json!({"version":1,"outlets":{}}))
        .await
        .unwrap();
    repository
        .set_workspace_extensions_enabled(true)
        .await
        .unwrap();

    let audits: Vec<(String, Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT action, actor_user_id, metadata FROM audit_events WHERE request_id = $1 ORDER BY occurred_at, action",
    )
    .bind(request_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let actions: Vec<_> = audits.iter().map(|(action, ..)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "workspace.extension_layout.set",
            "workspace.extensions_mode.set",
        ]
    );
    assert!(
        audits
            .iter()
            .all(|(_, actor_user_id, _)| *actor_user_id == Some(actor))
    );
    assert!(
        audits
            .iter()
            .all(|(.., metadata)| metadata["method"] == "PUT")
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_layout_replacement_rejects_non_object_roots_and_repairs_malformed_layout(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::new(pool.clone(), workspace);
    for malformed in [json!("scalar"), json!([])] {
        sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
            .bind(workspace)
            .bind(malformed.clone())
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            repository
                .update_workspace_extension_layout(json!({"version":1,"outlets":{}}))
                .await
                .is_err()
        );
        let stored: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
            .bind(workspace)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, malformed);
    }
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id=$1 AND action='workspace.extension_layout.set'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 0);

    sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
        .bind(workspace)
        .bind(json!({"theme":"dark","extension_layout":{"malformed":true}}))
        .execute(&pool)
        .await
        .unwrap();
    let replacement = json!({
        "version":1,
        "outlets": {
            "navigation": {"order":[],"hidden":[],"promoted":[]}
        }
    });
    repository
        .update_workspace_extension_layout(replacement.clone())
        .await
        .unwrap();
    let repaired: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(repaired["theme"], "dark");
    assert_eq!(repaired["extension_layout"], replacement);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id=$1 AND action='workspace.extension_layout.set'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_layout_order_is_stable_and_host_owned(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    for extension_id in ["acme.zebra", "acme.alpha"] {
        installer
            .install(
                "test",
                &client_release_archive_for_outlet(
                    extension_id,
                    "panel",
                    "blueprint_attribute_configuration",
                ),
            )
            .await
            .unwrap();
        repository
            .grant_extension(extension_id, "capability", "configuration.read")
            .await
            .unwrap();
        repository.enable_extension(extension_id).await.unwrap();
    }
    let keys = || async {
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .into_iter()
            .map(|item| item.contribution_key)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys().await, ["acme.alpha:panel", "acme.zebra:panel"]);
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": ["acme.zebra:panel"],
                    "hidden": []
                }
            }
        }))
        .await
        .unwrap();
    assert_eq!(keys().await, ["acme.zebra:panel", "acme.alpha:panel"]);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND action = 'workspace.extension_layout.set' AND metadata ? 'extension_layout'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    for invalid in [
        // Blueprint views place record and Explorer contributions.
        json!({
            "version": 1,
            "outlets": {
                "record_tab": {"order": ["acme.zebra:panel"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_tab": {
                    "order": ["acme.alpha:panel"],
                    "hidden": ["acme.alpha:panel"]
                }
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {"order": [], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_action": {"order": ["malformed"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_action": {"order": ["acme.shared:item"], "hidden": []},
                "record_tab": {"order": ["acme.shared:item"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": [],
                    "hidden": [],
                    "promoted": ["acme.shared:item"]
                }
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": [],
                    "hidden": [],
                    "promoted": ["acme.shared:item"]
                },
                "record_action": {
                    "order": ["acme.shared:item"],
                    "hidden": []
                }
            }
        }),
    ] {
        assert!(
            repository
                .update_workspace_extension_layout(invalid)
                .await
                .is_err()
        );
    }
}

/// A release with a record tab, a record action and an Explorer bulk action,
/// each placed by the blueprint view it declares; both actions open a dialog.
fn placed_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Placed extension",
        "version": "1.0.0",
        "description": "view placement integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["configuration.read", "client.record_tab", "client.record_action",
            "client.explorer_bulk_action", "client.action_dialog"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [
            {"id": "panel", "version": 1, "kind": "tab", "artifact": "client", "outlet": "record_tab", "view": "detail", "title": "Panel"},
            {"id": "dialog", "version": 1, "kind": "dialog", "artifact": "client", "outlet": "action_dialog", "title": "Dialog"},
            {"id": "recalc", "version": 1, "kind": "action", "outlet": "record_action", "view": "detail", "title": "Recalculate", "invoke": {"dialog": "dialog"}},
            {"id": "bulk", "version": 1, "kind": "action", "outlet": "explorer_bulk_action", "view": "table", "title": "Issue", "invoke": {"dialog": "dialog"}}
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

/// A record blueprint whose detail and table views list `detail` and `table`.
fn placing_blueprint(detail: &str, table: &str) -> String {
    let table = if table.is_empty() {
        String::new()
    } else {
        format!("\n  table:\n    type: table\n    extensions: [{table}]")
    };
    format!(
        r#"
format_version: 1
code: placing_product
name: Placing product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    extensions: [{detail}]{table}
attributes:
  - code: title
    value_type: string
"#
    )
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn blueprint_views_place_record_and_explorer_contributions(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    for extension_id in ["acme.alpha", "acme.zebra"] {
        installer
            .install("test", &placed_release_archive(extension_id))
            .await
            .unwrap();
        for capability in [
            "configuration.read",
            "client.record_tab",
            "client.record_action",
            "client.explorer_bulk_action",
            "client.action_dialog",
        ] {
            repository
                .grant_extension(extension_id, "capability", capability)
                .await
                .unwrap();
        }
        repository.enable_extension(extension_id).await.unwrap();
    }
    installer
        .install(
            "test",
            &client_release_archive_for_outlet("acme.navigation", "entry", "navigation"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.navigation", "capability", "configuration.read")
        .await
        .unwrap();
    repository
        .enable_extension("acme.navigation")
        .await
        .unwrap();
    // The workspace layout keeps arranging shared outlets such as navigation,
    // and no longer accepts the outlets blueprint views place.
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": ["acme.navigation:entry"],
                    "hidden": [],
                    "promoted": ["acme.navigation:entry"]
                }
            }
        }))
        .await
        .unwrap();
    for outlet in ["record_tab", "record_action", "explorer_bulk_action"] {
        assert!(
            repository
                .update_workspace_extension_layout(json!({
                    "version": 1,
                    "outlets": {outlet: {"order": ["acme.alpha:panel"], "hidden": []}}
                }))
                .await
                .is_err(),
            "{outlet}"
        );
    }

    // Revision 1 lists zebra's tab and alpha's actions. alpha's bulk action
    // targets the table view, so listing it in detail places nothing; an
    // extension that is not installed is ignored.
    let created = repository
        .create_blueprint(CreateBlueprint {
            definition: placing_blueprint(
                "acme.zebra/panel, acme.alpha/recalc, acme.alpha/bulk, acme.later/tab",
                "acme.alpha/bulk",
            ),
        })
        .await
        .unwrap();
    let blueprint_id = created.blueprint.id;
    repository
        .publish_blueprint_revision(blueprint_id, 1)
        .await
        .unwrap();
    let placed = |version: i64| {
        let repository = repository.clone();
        async move {
            repository
                .client_extension_contributions_for_blueprint(Some((blueprint_id, version)))
                .await
                .unwrap()
        }
    };
    let keys = |contributions: &[api::repository::ClientExtensionContribution],
                outlet: UiOutlet| {
        contributions
            .iter()
            .filter(|item| item.outlet.as_ref() == Some(&outlet))
            .map(|item| item.contribution_key.clone())
            .collect::<Vec<_>>()
    };
    let first = placed(1).await;
    assert_eq!(keys(&first, UiOutlet::RecordTab), ["acme.zebra:panel"]);
    assert_eq!(keys(&first, UiOutlet::RecordAction), ["acme.alpha:recalc"]);
    assert_eq!(
        keys(&first, UiOutlet::ExplorerBulkAction),
        ["acme.alpha:bulk"]
    );
    // Shared outlets are not placed by views.
    assert_eq!(
        keys(&first, UiOutlet::ActionDialog),
        ["acme.alpha:dialog", "acme.zebra:dialog"]
    );
    assert!(
        first
            .iter()
            .any(|item| item.contribution_key == "acme.navigation:entry")
    );

    // Revision 2 orders both tabs and drops the record action.
    let next = repository
        .create_blueprint_revision(
            blueprint_id,
            CreateBlueprint {
                definition: placing_blueprint("acme.zebra/panel, acme.alpha/panel", ""),
            },
        )
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint_id, next.blueprint.version)
        .await
        .unwrap();
    let second = placed(next.blueprint.version).await;
    assert_eq!(
        keys(&second, UiOutlet::RecordTab),
        ["acme.zebra:panel", "acme.alpha:panel"]
    );
    assert!(keys(&second, UiOutlet::RecordAction).is_empty());
    assert!(keys(&second, UiOutlet::ExplorerBulkAction).is_empty());
    // Records still on revision 1 keep what it lists.
    assert_eq!(
        keys(&placed(1).await, UiOutlet::RecordAction),
        ["acme.alpha:recalc"]
    );

    // Without a revision the runtime lists everything, for the native runtime.
    let all = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(
        keys(&all, UiOutlet::RecordTab),
        ["acme.alpha:panel", "acme.zebra:panel"]
    );
    assert_eq!(
        all.iter()
            .find(|item| item.contribution_key == "acme.navigation:entry")
            .unwrap()
            .navigation_group
            .as_deref(),
        Some("promoted")
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_runs_keep_a_batch_key_across_crash_reclaim_and_fence_stale_checkpoints(
    pool: sqlx::PgPool,
) {
    use api::repository::StartExtensionOperation;
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.operations"))
        .await
        .unwrap();
    repository
        .enable_extension("acme.operations")
        .await
        .unwrap();
    let request = StartExtensionOperation {
        extension_id: "acme.operations".into(),
        expected_release_id: repository
            .installed_extension("acme.operations")
            .await
            .unwrap()
            .installed_release_id,
        operation_id: "import".into(),
        input: json!({}),
        source_reference: json!({"token": "hidden"}),
        destination_reference: json!({}),
        idempotency_key: "same-request".into(),
        schedule_id: None,

        configuration_snapshot: None,
    };
    let run_id = repository
        .start_extension_operation(request.clone())
        .await
        .unwrap();
    assert_eq!(
        run_id,
        repository.start_extension_operation(request).await.unwrap()
    );
    let (page, has_more) = repository
        .extension_operation_runs_page(Some("acme.operations"), None, 1, 0)
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, run_id);
    assert!(!has_more);
    assert!(
        repository
            .extension_operation_run(run_id)
            .await
            .unwrap()
            .is_some()
    );
    let (_, server) = support::start_server(pool.clone()).await;
    let owner = support::BOOTSTRAP_OWNER_ID.parse().unwrap();
    let diagnostics = execute_read(
        &repository,
        owner,
        workspace,
        "list_extension_operation_runs",
        json!({"extension_id":"acme.operations","limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(diagnostics["items"][0]["id"], run_id.to_string());
    assert!(!diagnostics.to_string().contains("hidden"));
    assert!(diagnostics["items"][0].get("checkpoint").is_none());
    let run = execute_read(
        &repository,
        owner,
        workspace,
        "get_extension_operation_run",
        json!({"run_id":run_id}),
    )
    .await
    .unwrap();
    assert_eq!(run["id"], run_id.to_string());
    server.abort();

    let first = repository
        .claim_task_for_kinds(
            "first",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let first_run = repository
        .begin_extension_operation_task(&first)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first_run.batch_key, format!("{run_id}:0"));
    // Simulate a process crash before its checkpoint transaction. Reclaiming
    // must reissue the same batch key so a prior domain commit is safe.
    sqlx::query("UPDATE tasks SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(first.id)
        .execute(&pool)
        .await
        .unwrap();
    let second = repository
        .claim_task_for_kinds(
            "second",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let second_run = repository
        .begin_extension_operation_task(&second)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second_run.batch_key, first_run.batch_key);
    repository
        .checkpoint_extension_operation_task(
            &second,
            &second_run,
            // `{}` is a valid durable extension checkpoint. Lifecycle state
            // must be explicit rather than inferring that this is unstarted.
            json!({}),
            json!({"written": 1}),
            false,
        )
        .await
        .unwrap();
    assert!(
        repository
            .checkpoint_extension_operation_task(
                &first,
                &first_run,
                json!({"cursor": 99}),
                json!({}),
                false
            )
            .await
            .is_err()
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT lifecycle_started FROM extension_operation_runs WHERE id=$1"
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    );

    // A cancellation which races a normal checkpoint cannot make the run
    // terminal until the worker has durably recorded the WIT cancel callback.
    // The first checkpoint returns it to pending rather than silently marking
    // it cancelled; the next lease records delivery before terminalizing it.
    repository
        .reschedule_task_at(
            second.id,
            &second.lease_owner,
            second.lease_token,
            // Keep the immediate-reclaim assertion independent of small host
            // and database-container clock skew.
            chrono::Utc::now() - chrono::Duration::seconds(1),
        )
        .await
        .unwrap();
    sqlx::query("UPDATE extension_operation_runs SET cancellation_requested=true WHERE id=$1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();
    let third = repository
        .claim_task_for_kinds(
            "third",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let third_run = repository
        .begin_extension_operation_task(&third)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !repository
            .checkpoint_extension_operation_task(&third, &third_run, json!({}), json!({}), true)
            .await
            .unwrap()
    );
    repository
        .reschedule_task_at(
            third.id,
            &third.lease_owner,
            third.lease_token,
            chrono::Utc::now() - chrono::Duration::seconds(1),
        )
        .await
        .unwrap();
    let fourth = repository
        .claim_task_for_kinds(
            "fourth",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let fourth_run = repository
        .begin_extension_operation_task(&fourth)
        .await
        .unwrap()
        .unwrap();
    repository
        .mark_extension_operation_cancellation_delivered(&fourth)
        .await
        .unwrap();
    assert!(
        repository
            .checkpoint_extension_operation_task(&fourth, &fourth_run, json!({}), json!({}), true)
            .await
            .unwrap()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM extension_operation_runs WHERE id=$1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        "cancelled"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_http_routes_start_list_and_cancel_without_exposing_input(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.operation-http"))
        .await
        .unwrap();
    repository
        .enable_extension("acme.operation-http")
        .await
        .unwrap();

    let (base, server) =
        start_server_with_object_store(pool, Arc::new(FakeObjectStore::available())).await;
    let response = authenticated_client()
        .post(format!("{base}/extensions/acme.operation-http/operations"))
        .json(&json!({
            "operation_id": "import",
            "input": {"safe": "value", "token": "not-returned"},
            "source_reference": {"token": "redacted"},
            "destination_reference": {},
            "idempotency_key": "operation-http-1"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::ACCEPTED);
    let id = response.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = authenticated_client()
        .get(format!("{base}/extension-operation-runs"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let runs = response.json::<Value>().await.unwrap();
    assert_eq!(runs[0]["id"].as_str(), Some(id.as_str()));
    assert!(runs[0].get("input").is_none());
    assert!(runs[0].get("checkpoint").is_none());

    let response = authenticated_client()
        .post(format!("{base}/extension-operation-runs/{id}/cancel"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::NO_CONTENT);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attribute_types_are_pinned_and_survive_provider_disable(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &client_release_archive("acme.client"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    let definition = r#"
format_version: 1
code: extension_type_product
name: Extension type product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [price]
attributes:
  - code: price
    extension_type: 'acme.client:money@^1'
    extension_configuration: '{"currency":"USD"}'
"#;
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: definition.to_owned(),
        })
        .await
        .unwrap();
    let attribute = &blueprint.attributes[0];
    assert_eq!(attribute.value_type, ValueType::Number);
    assert_eq!(attribute.value_schema.as_ref().unwrap()["minimum"], 0);
    assert_eq!(
        attribute.extension_type.as_ref().unwrap()["provider"],
        "acme.client"
    );
    assert_eq!(
        attribute.extension_type.as_ref().unwrap()["primitive"],
        "number"
    );
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, 1)
        .await
        .unwrap();
    repository.disable_extension("acme.client").await.unwrap();
    let stored = repository
        .get_blueprint_revision(blueprint.blueprint.id, 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.attributes[0].value_type, ValueType::Number);
    assert_eq!(
        stored.attributes[0].extension_type.as_ref().unwrap()["type"],
        "money"
    );
    assert_eq!(
        stored.attributes[0].extension_type.as_ref().unwrap()["available"],
        false
    );
    let unavailable = repository
        .create_blueprint(CreateBlueprint {
            definition: definition.replace("extension_type_product", "unavailable_extension_type"),
        })
        .await;
    assert!(unavailable.is_err());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn hidden_contributions_remain_authorized(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &client_release_archive_for_outlet(
                "acme.client",
                "panel",
                "blueprint_attribute_configuration",
            ),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": [],
                    "hidden": ["acme.client:panel"]
                }
            }
        }))
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    let contribution = repository
        .client_extension_contribution("acme.client", "panel")
        .await
        .unwrap();
    assert!(
        contribution
            .artifact_key
            .as_deref()
            .is_some_and(|key| key.ends_with("/client"))
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspace_safe_mode_blocks_runtime_descriptors_and_storage_without_mutating_installations(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();

    repository
        .set_workspace_extensions_enabled(false)
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        repository
            .runtime_extension_installation("acme.storage", installed.installed_release_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await
            .is_err()
    );
    assert_eq!(
        repository
            .installed_extension("acme.storage")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );

    repository
        .set_workspace_extensions_enabled(true)
        .await
        .unwrap();
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_storage_enforces_cas_bounds_quota_and_workspace_namespace(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();

    let first = repository
        .extension_storage_set(
            "acme.storage",
            installed.installed_release_id,
            "state",
            json!({"enabled": true}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(first, 1);
    assert_eq!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await
            .unwrap()
            .unwrap()
            .value,
        json!({"enabled": true})
    );
    assert_eq!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "state",
                json!(2),
                Some(first)
            )
            .await
            .unwrap(),
        2
    );
    assert!(matches!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "state",
                json!(3),
                Some(first)
            )
            .await,
        Err(api::repository::ExtensionStorageError::Conflict)
    ));
    assert!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                &"x".repeat(257),
                json!(null),
                None
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "large",
                json!("x".repeat(65_535)),
                None
            )
            .await
            .is_err()
    );

    // The quota fits destination reference data (taxonomies, product types):
    // 65,536 keys and 256 MiB. Fill all but three maximal entries directly;
    // the earlier small entries take part of the third.
    sqlx::query("INSERT INTO extension_storage_entries (workspace_id, extension_id, key, value, revision, byte_size) SELECT $1, 'acme.storage', 'filler-' || n, 'null'::jsonb, 1, 65536 FROM generate_series(1, 4093) AS n")
        .bind(workspace)
        .execute(&pool)
        .await
        .unwrap();
    let quota_value = json!("x".repeat(65_534));
    for index in 0..2 {
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                &format!("quota-{index}"),
                quota_value.clone(),
                None,
            )
            .await
            .unwrap();
    }
    assert!(matches!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "quota-overflow",
                quota_value,
                None
            )
            .await,
        Err(api::repository::ExtensionStorageError::QuotaExceeded)
    ));
    let page = repository
        .extension_storage_list(
            "acme.storage",
            installed.installed_release_id,
            Some("quota-"),
            None,
            1,
        )
        .await
        .unwrap();
    assert_eq!(page.entries.len(), 1);
    assert!(page.cursor.is_some());
    repository.disable_extension("acme.storage").await.unwrap();
    assert!(matches!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await,
        Err(api::repository::ExtensionStorageError::Denied)
    ));
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_storage_list_treats_like_characters_as_literal_prefixes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000009);
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'extension-prefix', 'Extension prefix', 'extension-prefix.local')")
        .bind(workspace)
        .execute(&pool)
        .await
        .unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();
    for key in ["literal%key", "literal_key", "literalXkey"] {
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                key,
                json!(true),
                None,
            )
            .await
            .unwrap();
    }

    let page = repository
        .extension_storage_list(
            "acme.storage",
            installed.installed_release_id,
            Some("literal%"),
            None,
            10,
        )
        .await
        .unwrap();
    assert_eq!(
        page.entries
            .into_iter()
            .map(|entry| entry.key)
            .collect::<Vec<_>>(),
        vec!["literal%key"]
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn lifecycle_installs_validated_archive_artifacts_and_retains_history(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());

    assert!(
        installer
            .install("github:acme/extension@v1.0.0", b"not a zstd archive")
            .await
            .is_err()
    );
    assert_eq!(store.object_count().await, 0);

    let installed = installer
        .install(
            "github:acme/extension@v1.0.0",
            &release_archive("1.0.0", json!([]), ARTIFACT_BYTES),
        )
        .await
        .unwrap();
    assert_eq!(installed.state, ExtensionState::Disabled);
    assert_eq!(
        store
            .get(&installed_artifact_key(
                installed.installed_release_id,
                "server"
            ))
            .await
            .unwrap()
            .bytes
            .as_ref(),
        ARTIFACT_BYTES
    );

    // A repository failure after S3 staging cleans up the newly staged object.
    assert!(
        installer
            .install(
                "github:acme/extension@v1.0.0",
                &release_archive("1.0.0", json!([]), ARTIFACT_BYTES),
            )
            .await
            .is_err()
    );
    assert_eq!(store.object_count().await, 1);

    assert!(repository.enable_extension("acme.extension").await.is_err());
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://api.acme.example"}),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();
    assert_eq!(
        repository
            .enable_extension("acme.extension")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );

    // A runtime candidate is not authorization: the invocation-time lookup
    // must observe configuration and release changes made after selection.
    let authorized = repository
        .runtime_extension_installation("acme.extension", installed.installed_release_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        authorized.configuration["endpoint"],
        "https://api.acme.example"
    );
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://changed.acme.example"}),
        )
        .await
        .unwrap();
    let refreshed = repository
        .runtime_extension_installation("acme.extension", installed.installed_release_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        refreshed.configuration["endpoint"],
        "https://changed.acme.example"
    );
    let upgraded = installer
        .upgrade(
            "github:acme/extension@v2.0.0",
            &release_archive("2.0.0", json!([]), ARTIFACT_BYTES),
        )
        .await
        .unwrap();
    assert_ne!(
        upgraded.installed_release_id,
        installed.installed_release_id
    );
    assert!(
        repository
            .runtime_extension_installation("acme.extension", installed.installed_release_id)
            .await
            .unwrap()
            .is_none()
    );
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://upgraded.acme.example"}),
        )
        .await
        .unwrap();

    assert_eq!(
        repository
            .quarantine_extension("acme.extension", "timeout")
            .await
            .unwrap()
            .state,
        ExtensionState::Quarantined
    );
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();
    assert_eq!(
        repository
            .enable_extension("acme.extension")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );
    repository
        .disable_extension("acme.extension")
        .await
        .unwrap();
    repository.remove_extension("acme.extension").await.unwrap();

    let history = repository
        .extension_lifecycle_history("acme.extension")
        .await
        .unwrap();
    assert_eq!(history.last().unwrap().operation, "remove");
    // Pages run newest first and continue where the last one stopped.
    let mut paged = Vec::new();
    let mut before = None;
    loop {
        let page = repository
            .extension_lifecycle_page("acme.extension", before, 2)
            .await
            .unwrap();
        let Some(last) = page.last() else { break };
        before = Some((last.created_at, last.id));
        paged.extend(page.into_iter().map(|record| record.id));
    }
    assert_eq!(
        paged,
        history
            .iter()
            .rev()
            .map(|record| record.id)
            .collect::<Vec<_>>()
    );
    assert!(
        history
            .iter()
            .any(|record| record.operation == "quarantine")
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND target->>'type' = 'extension'",
        )
        .bind(workspace)
        .fetch_one(&pool)
        .await
        .unwrap(),
        history.len() as i64
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM extension_installations")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_artifacts_are_run_scoped_quota_bound_cleaned_and_downloadable(
    pool: sqlx::PgPool,
) {
    use api::{
        repository::{MAX_OPERATION_ARTIFACT_BYTES, StartExtensionOperation},
        storage::StoredObject,
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &operation_release_archive("acme.artifact-operation"),
        )
        .await
        .unwrap();
    repository
        .enable_extension("acme.artifact-operation")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-operation")
        .await
        .unwrap()
        .installed_release_id;

    // Durable operation creation, not component JSON, attaches the only
    // approved input source. The file key remains a server-only field.
    let file_id = Uuid::new_v4();
    // It is deliberately larger than the JSON/WIT chunk bound; only metadata
    // crosses operation creation and the component reads it incrementally.
    let input = vec![b'x'; 64 * 1024 + 1];
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'input.csv','input.csv','text/csv',$3,$4,'files/approved-input','ready')")
        .bind(file_id).bind(workspace).bind(input.len() as i64).bind(hex::encode(Sha256::digest(&input))).execute(&pool).await.unwrap();
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-operation".into(),
            expected_release_id: release_id,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({"input_file_id": file_id}),
            destination_reference: json!({}),
            idempotency_key: "artifact-input".into(),
            schedule_id: None,

            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let claimed = repository
        .claim_task_for_kinds(
            "artifact-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&claimed)
        .await
        .unwrap()
        .unwrap();
    let input_artifact = repository
        .extension_operation_input_artifact(run_id, "acme.artifact-operation", release_id, "source")
        .await
        .unwrap();
    assert_eq!(input_artifact.content_length, input.len() as i64);
    assert!(input_artifact.content_length > 64 * 1024);
    assert_eq!(
        input_artifact.object_key.as_deref(),
        Some("files/approved-input")
    );
    // A worker restart reclaims the run and still resolves the durable input
    // attachment; it never relies on an in-memory handle or file key.
    sqlx::query("UPDATE tasks SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(claimed.id)
        .execute(&pool)
        .await
        .unwrap();
    let restarted = repository
        .claim_task_for_kinds(
            "artifact-restarted",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&restarted)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        repository
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                "source"
            )
            .await
            .unwrap()
            .id,
        input_artifact.id
    );

    // A foreign workspace, random selector, and mismatched release cannot
    // reuse a valid opaque handle or metadata record.
    let foreign_workspace = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,slug,name,login_identifier) VALUES($1,$2,'Foreign',$3)")
        .bind(foreign_workspace)
        .bind(format!(
            "foreign-{}",
            &foreign_workspace.simple().to_string()[..8]
        ))
        .bind(format!(
            "foreign-{}.local",
            &foreign_workspace.simple().to_string()[..8]
        ))
        .execute(&pool)
        .await
        .unwrap();
    let foreign = AttricatRepository::system(pool.clone()).for_workspace(foreign_workspace);
    assert!(
        foreign
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                "source"
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                &Uuid::new_v4().to_string()
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .create_extension_operation_output_artifact(
                run_id,
                "forged.extension",
                release_id,
                "text/csv"
            )
            .await
            .is_err()
    );

    let output = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    // Quotas are enforced against persisted bytes rather than caller claims.
    sqlx::query("UPDATE extension_operation_artifacts SET content_length=$2 WHERE id=$1")
        .bind(output.id)
        .bind(MAX_OPERATION_ARTIFACT_BYTES)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        repository
            .reserve_extension_operation_artifact_bytes(output.id, run_id, 1)
            .await
            .is_err()
    );
    assert!(
        repository
            .complete_extension_operation_artifact(
                output.id,
                run_id,
                "not-a-checksum",
                "private/key"
            )
            .await
            .is_err()
    );

    // Interrupted output is terminalized by cleanup, while completed output is
    // excluded even when old enough to be swept.
    assert!(
        repository
            .abort_extension_operation_artifact(output.id, run_id)
            .await
            .unwrap()
    );
    let completed = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    let body = b"completed export";
    repository
        .reserve_extension_operation_artifact_bytes(completed.id, run_id, body.len() as i64)
        .await
        .unwrap();
    let checksum = hex::encode(Sha256::digest(body));
    let key = format!("extension-operation-artifacts/v1/{}", completed.id);
    store
        .put(
            &key,
            StoredObject {
                bytes: body.to_vec().into(),
                content_type: Some("text/csv".into()),
            },
        )
        .await
        .unwrap();
    repository
        .complete_extension_operation_artifact(completed.id, run_id, &checksum, &key)
        .await
        .unwrap();
    // Completion is immutable: neither a different checksum nor an object key
    // can replace a committed output.
    assert!(
        repository
            .complete_extension_operation_artifact(
                completed.id,
                run_id,
                &checksum,
                "replacement-key"
            )
            .await
            .is_err()
    );
    assert!(
        foreign
            .completed_extension_operation_artifact(run_id, completed.id)
            .await
            .is_err()
    );
    sqlx::query("UPDATE extension_operation_artifacts SET updated_at=clock_timestamp()-interval '2 hours' WHERE id=$1")
        .bind(completed.id).execute(&pool).await.unwrap();
    assert!(
        repository
            .abort_stale_extension_operation_artifacts()
            .await
            .unwrap()
            .is_empty()
    );

    let (base, server) = start_server_with_object_store(pool.clone(), store).await;
    let response = authenticated_client()
        .get(format!(
            "{base}/extension-operation-runs/{run_id}/artifacts/{}/download",
            completed.id
        ))
        .send()
        .await
        .unwrap();
    // Finalized bytes remain invisible until the run itself completes.
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
    assert_eq!(
        authenticated_client()
            .get(format!(
                "{base}/extension-operation-runs/{run_id}/artifacts/{}/download",
                Uuid::new_v4()
            ))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::NOT_FOUND
    );

    // Cancellation leaves a temporary output non-downloadable until the
    // resource/trap cleanup path aborts it; completed output above remains.
    let interrupted = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    assert!(repository.cancel_extension_operation(run_id).await.unwrap());
    assert!(
        repository
            .abort_extension_operation_artifact(interrupted.id, run_id)
            .await
            .unwrap()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM extension_operation_artifacts WHERE id=$1"
        )
        .bind(interrupted.id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        "aborted"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn artifact_wit_component_copies_a_large_approved_input_in_bounded_chunks(
    pool: sqlx::PgPool,
) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        storage::StoredObject,
        task_worker::{TaskHandler, TaskOutcome},
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let component = artifact_stream_component();
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &artifact_operation_release_archive("acme.artifact-wit", &component),
        )
        .await
        .unwrap();
    for capability in ["artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.artifact-wit", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.artifact-wit")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-wit")
        .await
        .unwrap()
        .installed_release_id;

    // The guest calls read with 64 KiB, so this 128 KiB + 17-byte input requires
    // multiple bounded host calls and is never sent through operation JSON.
    let input = (0..(128 * 1024 + 17))
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let file_id = Uuid::new_v4();
    let source_key = "files/artifact-wit-input";
    store
        .put(
            source_key,
            StoredObject {
                bytes: input.clone().into(),
                content_type: Some("application/octet-stream".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'large.bin','large.bin','application/octet-stream',$3,$4,$5,'ready')")
        .bind(file_id)
        .bind(workspace)
        .bind(input.len() as i64)
        .bind(hex::encode(Sha256::digest(&input)))
        .bind(source_key)
        .execute(&pool)
        .await
        .unwrap();
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-wit".into(),
            expected_release_id: release_id,
            operation_id: "copy".into(),
            input: json!({}),
            source_reference: json!({"input_file_id": file_id}),
            destination_reference: json!({}),
            idempotency_key: "copy-large-input".into(),
            schedule_id: None,

            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "artifact-wit-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    // Hashing 128 KiB in the guest takes about the whole default 10M fuel
    // budget per batch. This test covers bounded chunking, not the fuel limit.
    let runtime = ExtensionRuntime::new(
        store.clone(),
        ExtensionRuntimeConfig {
            fuel: 50_000_000,
            ..ExtensionRuntimeConfig::default()
        },
    )
    .unwrap();
    let handler = ExtensionOperationTaskHandler::new(repository.clone(), runtime);
    assert!(matches!(
        handler.handle(task).await.unwrap(),
        TaskOutcome::Complete
    ));

    let (artifact_id, key, checksum, length): (Uuid, String, String, i64) = sqlx::query_as(
        "SELECT id,object_key,checksum_sha256,content_length FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output' AND state='completed'",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(length, input.len() as i64);
    assert_eq!(checksum, hex::encode(Sha256::digest(&input)));
    assert_eq!(
        store.get(&key).await.unwrap().bytes.as_ref(),
        input.as_slice()
    );
    assert!(
        repository
            .completed_extension_operation_artifact(run_id, artifact_id)
            .await
            .is_ok()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_transfer_import_rejects_ssrf_without_network_io(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &transfer_test_archive(&transfer_test_component()))
        .await
        .unwrap();
    for cap in ["network.request", "artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.transfer-probe", "capability", cap)
            .await
            .unwrap();
    }
    for host in ["api", "redirect", "source", "target"] {
        repository
            .grant_extension("acme.transfer-probe", "host_permission", host)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.transfer-probe")
        .await
        .unwrap();
    let release = repository
        .installed_extension("acme.transfer-probe")
        .await
        .unwrap()
        .installed_release_id;
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.transfer-probe".into(),
            expected_release_id: release,
            operation_id: "probe".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "unsafe-url".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "transfer-test",
            Duration::from_secs(60),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let runtime = ExtensionRuntime::new(store, ExtensionRuntimeConfig::default()).unwrap();
    ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task)
        .await
        .unwrap();
    let (status, progress): (String, Value) =
        sqlx::query_as("SELECT status,progress FROM extension_operation_runs WHERE id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(progress["unsafe_url_denied"], true);
}

// Opt in only when public HTTPS is reachable. No local/private address is
// allowed by the broker, so a loopback test server cannot exercise this path.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_public_http_transfer_and_redirect_policy(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    if std::env::var("ATTRICAT_PUBLIC_HTTP_TRANSFER_TEST").as_deref() != Ok("1") {
        return;
    }
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &transfer_test_archive(&transfer_test_component()))
        .await
        .unwrap();
    for cap in ["network.request", "artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.transfer-probe", "capability", cap)
            .await
            .unwrap();
    }
    for host in ["api", "redirect", "source", "target"] {
        repository
            .grant_extension("acme.transfer-probe", "host_permission", host)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.transfer-probe")
        .await
        .unwrap();
    let release = repository
        .installed_extension("acme.transfer-probe")
        .await
        .unwrap()
        .installed_release_id;
    for operation in ["redirect", "fetch", "deliver"] {
        let run = repository
            .start_extension_operation(StartExtensionOperation {
                extension_id: "acme.transfer-probe".into(),
                expected_release_id: release,
                operation_id: operation.into(),
                input: json!({}),
                source_reference: json!({}),
                destination_reference: json!({}),
                idempotency_key: format!("public-{operation}"),
                schedule_id: None,
                configuration_snapshot: None,
            })
            .await
            .unwrap();
        let task = repository
            .claim_task_for_kinds(
                "public-http",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, run);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task)
            .await
            .unwrap();
        let (status, progress): (String, Value) =
            sqlx::query_as("SELECT status,progress FROM extension_operation_runs WHERE id=$1")
                .bind(run)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "completed", "{operation}: {progress}");
        match operation {
            "redirect" => assert_eq!(progress["redirect_denied"], true),
            "fetch" => assert_eq!(progress["source_bytes"], 32),
            "deliver" => {
                let deliveries = repository
                    .list_extension_http_deliveries(run)
                    .await
                    .unwrap();
                assert_eq!(deliveries.len(), 1);
                assert_eq!(progress["delivery_outcome"], deliveries[0].state.as_str());
            }
            _ => unreachable!(),
        }
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn delivery_attempt_is_uncertain_until_confirmed_and_never_auto_resends(pool: sqlx::PgPool) {
    use api::repository::{DeliveryState, StartExtensionOperation};
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.delivery"))
        .await
        .unwrap();
    repository.enable_extension("acme.delivery").await.unwrap();
    let release = repository
        .installed_extension("acme.delivery")
        .await
        .unwrap()
        .installed_release_id;
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.delivery".into(),
            expected_release_id: release,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "delivery-test".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "delivery",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&task)
        .await
        .unwrap();
    let scoped = repository.for_task(&task);
    let artifact = scoped
        .create_extension_operation_output_artifact(run, "acme.delivery", release, "text/plain")
        .await
        .unwrap();
    scoped
        .reserve_extension_operation_artifact_bytes(artifact.id, run, 3)
        .await
        .unwrap();
    scoped
        .complete_extension_operation_artifact(
            artifact.id,
            run,
            &"a".repeat(64),
            "extension-operation-artifacts/v1/test",
        )
        .await
        .unwrap();
    let digest = "b".repeat(64);
    let attempt = scoped
        .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
        .await
        .unwrap();
    let DeliveryState::Send(id) = attempt else {
        panic!("first delivery must send");
    };
    assert!(matches!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
            .await
            .unwrap(),
        DeliveryState::Uncertain
    ));
    assert_eq!(
        scoped.list_extension_http_deliveries(run).await.unwrap()[0].state,
        HttpDeliveryState::Uncertain
    );
    assert!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &"c".repeat(64))
            .await
            .is_err()
    );
    scoped
        .complete_extension_http_delivery(id, 204)
        .await
        .unwrap();
    assert_eq!(
        scoped.list_extension_http_deliveries(run).await.unwrap()[0].state,
        HttpDeliveryState::Succeeded
    );
    assert!(matches!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
            .await
            .unwrap(),
        DeliveryState::Succeeded(204)
    ));
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_schedules_are_workspace_scoped_and_occurrences_deduplicated(pool: sqlx::PgPool) {
    use api::repository::CreateExtensionOperationSchedule;
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &operation_release_archive("acme.schedule"))
        .await
        .unwrap();
    repository.enable_extension("acme.schedule").await.unwrap();
    let release = repository
        .installed_extension("acme.schedule")
        .await
        .unwrap()
        .installed_release_id;
    let schedule = repository
        .create_extension_operation_schedule(CreateExtensionOperationSchedule {
            extension_id: "acme.schedule".into(),
            release_id: release,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            interval_seconds: 60,
        })
        .await
        .unwrap();
    assert!(schedule.enabled);
    let (base, server) = start_server_with_object_store(pool.clone(), store).await;
    let response = authenticated_client()
        .get(format!("{base}/extension-operation-schedules"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body[0]["id"], schedule.id.to_string());
    assert!(body[0].get("input").is_none());
    let created = authenticated_client()
        .post(format!(
            "{base}/extensions/acme.schedule/operation-schedules"
        ))
        .json(&json!({"operation_id":"import","input":{},"interval_seconds":120}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), reqwest::StatusCode::CREATED);
    let second_id: Uuid = created.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let disabled = authenticated_client()
        .patch(format!("{base}/extension-operation-schedules/{second_id}"))
        .json(&json!({"enabled":false,"interval_seconds":120}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), reqwest::StatusCode::OK);
    assert_eq!(disabled.json::<Value>().await.unwrap()["enabled"], false);
    assert!(
        reqwest::Client::new()
            .get(format!("{base}/extension-operation-schedules"))
            .send()
            .await
            .unwrap()
            .status()
            .is_client_error()
    );
    server.abort();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    let (first, second) = tokio::join!(
        repository.produce_due_extension_operation_schedules(),
        repository.produce_due_extension_operation_schedules()
    );
    assert_eq!(first.unwrap() + second.unwrap(), 1);
    let occurrences: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(occurrences, 1);
    // Overlap is skipped, never queued as a second task.
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    assert_eq!(
        repository
            .produce_due_extension_operation_schedules()
            .await
            .unwrap(),
        1
    );
    let occurrences: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(occurrences, 1);
    let foreign_id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,slug,name,login_identifier) VALUES($1,$2,'Foreign',$3)")
        .bind(foreign_id)
        .bind(format!("foreign-{}", &foreign_id.simple().to_string()[..8]))
        .bind(format!(
            "foreign-{}.local",
            &foreign_id.simple().to_string()[..8]
        ))
        .execute(&pool)
        .await
        .unwrap();
    let foreign = AttricatRepository::system(pool.clone()).for_workspace(foreign_id);
    assert!(
        foreign
            .list_extension_operation_schedules()
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        foreign
            .update_extension_operation_schedule(schedule.id, false, 60)
            .await
            .unwrap()
            .is_none()
    );
    repository
        .update_extension_operation_schedule(schedule.id, false, 60)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    assert_eq!(
        repository
            .produce_due_extension_operation_schedules()
            .await
            .unwrap(),
        0
    );
    let run: Uuid =
        sqlx::query_scalar("SELECT id FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(repository.cancel_extension_operation(run).await.unwrap());
    repository
        .update_extension_operation_schedule(schedule.id, true, 60)
        .await
        .unwrap();
    repository.disable_extension("acme.schedule").await.unwrap();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    repository
        .produce_due_extension_operation_schedules()
        .await
        .unwrap();
    let paused: Option<String> =
        sqlx::query_scalar("SELECT paused_reason FROM extension_operation_schedules WHERE id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(paused.as_deref(), Some("release_or_source_unavailable"));
}

/// Packaged component integration, enabled by pointing at the sibling archive.
/// This exercises the actual WIT linker, snapshot page, staging, worker and S3
/// abstraction rather than a mock component implementation.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_csv_connector_exports_through_the_real_host(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let Ok(path) = std::env::var("ATTRICAT_CONNECTOR_CSV_ARCHIVE") else {
        return;
    };
    let archive = std::fs::read(path).unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let context = repository
        .get_context_by_code("default")
        .await
        .unwrap()
        .unwrap();
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &archive)
        .await
        .unwrap();
    for capability in support::CSV_CONNECTOR_CAPABILITIES {
        repository
            .grant_extension("attricat-connector-csv", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("attricat-connector-csv")
        .await
        .unwrap();
    let release = repository
        .installed_extension("attricat-connector-csv")
        .await
        .unwrap()
        .installed_release_id;
    let profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"columns":[{"header":"ID","attribute":"external_id","kind":"string"}]});
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "export".into(),
            input: json!({"profile": profile}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "csv-export".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "csv-integration",
            Duration::from_secs(60),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let runtime = ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
    ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task)
        .await
        .unwrap();
    let status: String =
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    let debug: (String, Option<String>, i32) = sqlx::query_as(
        "SELECT status,last_error_message,batch_number FROM extension_operation_runs WHERE id=$1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "completed", "{debug:?}");
    let (artifact_id, key): (Uuid,String) = sqlx::query_as("SELECT id,object_key FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output' AND state='completed'")
        .bind(run).fetch_one(&pool).await.unwrap();
    repository
        .completed_extension_operation_artifact(run, artifact_id)
        .await
        .unwrap();
    assert_eq!(store.get(&key).await.unwrap().bytes.as_ref(), b"ID\n");
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let outputs: Value = authenticated_client()
        .get(format!("{base}/extension-operation-runs/{run}/artifacts"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(outputs[0]["id"], artifact_id.to_string());
    assert!(outputs[0].get("object_key").is_none());
    server.abort();

    // A real packaged import spans two worker leases (the connector writes 40
    // rows a batch), reopens the durable input, and commits two independently
    // deduplicated Attricat upsert batches.
    use api::{storage::StoredObject, task_worker::TaskOutcome};
    use sha2::{Digest, Sha256};
    let csv = format!(
        "ID,Title\n{}",
        (1..=41)
            .map(|n| format!("SKU-{n},Name {n}\n"))
            .collect::<String>()
    );
    let file_id = Uuid::new_v4();
    let input_key = format!("files/{file_id}");
    store
        .put(
            &input_key,
            StoredObject {
                bytes: csv.as_bytes().to_vec().into(),
                content_type: Some("text/csv".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'input.csv','input.csv','text/csv',$3,$4,$5,'ready')")
        .bind(file_id).bind(Uuid::from_u128(0x00000000000040008000000000000002))
        .bind(csv.len() as i64).bind(hex::encode(Sha256::digest(csv.as_bytes()))).bind(&input_key)
        .execute(&pool).await.unwrap();
    let import_profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"business_key":"external_id","columns":[{"header":"ID","attribute":"external_id","kind":"string"},{"header":"Title","attribute":"title","kind":"string"}]});
    let import_run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "import".into(),
            input: json!({"profile":import_profile}),
            source_reference: json!({"input_file_id":file_id}),
            destination_reference: json!({}),
            idempotency_key: "csv-import".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    for batch in 0..2 {
        let task = repository
            .claim_task_for_kinds(
                "csv-restart",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, import_run);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        let result = ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task.clone())
            .await
            .unwrap();
        if batch == 0 {
            assert!(matches!(result, TaskOutcome::Reschedule { .. }));
            repository
                .reschedule_task_at(
                    task.id,
                    &task.lease_owner,
                    task.lease_token,
                    // The database clock may trail the host's; back-date so the
                    // immediate reclaim below sees the task as available.
                    chrono::Utc::now() - chrono::Duration::seconds(1),
                )
                .await
                .unwrap();
        }
    }
    let (status, batches): (String, i32) =
        sqlx::query_as("SELECT status,batch_number FROM extension_operation_runs WHERE id=$1")
            .bind(import_run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(batches, 2);
    let created: i64 = sqlx::query_scalar("SELECT count(*) FROM records WHERE workspace_id=$1 AND blueprint_id=$2 AND deleted_at IS NULL")
        .bind(Uuid::from_u128(0x00000000000040008000000000000002)).bind(blueprint.blueprint.id).fetch_one(&pool).await.unwrap();
    assert_eq!(created, 41);
    let second_profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"columns":[{"header":"ID","attribute":"external_id","kind":"string"}]});
    let paged_export = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "export".into(),
            input: json!({"profile":second_profile}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "csv-export-after-import".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    for batch in 0..3 {
        let task = repository
            .claim_task_for_kinds(
                "csv-export-restart",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, paged_export);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        let result = ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task.clone())
            .await
            .unwrap();
        if batch < 2 {
            assert!(matches!(result, TaskOutcome::Reschedule { .. }));
        }
        if batch == 0 {
            // The next page must read values as of the first page's cursor,
            // even if a Attricat write lands between worker leases.
            let key_attribute = blueprint
                .attributes
                .iter()
                .find(|a| a.code == "external_id")
                .unwrap()
                .id;
            let last = repository
                .extension_attricat_lookup(
                    blueprint.blueprint.id,
                    blueprint.blueprint.version,
                    key_attribute,
                    "SKU-41",
                )
                .await
                .unwrap()
                .unwrap();
            repository
                .append_values(
                    last.id,
                    api::model::AppendAttributeValues {
                        expected_updated_at: None,
                        values: vec![NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("external_id".into()),
                            context_id: Some(context.id),
                            value: json!("SKU-41-CHANGED"),
                        }],
                    },
                )
                .await
                .unwrap();
        }
        if batch < 2 {
            repository
                .reschedule_task_at(
                    task.id,
                    &task.lease_owner,
                    task.lease_token,
                    // The database clock may trail the host's; back-date so the
                    // immediate reclaim below sees the task as available.
                    chrono::Utc::now() - chrono::Duration::seconds(1),
                )
                .await
                .unwrap();
        }
    }
    let (status, batches): (String, i32) =
        sqlx::query_as("SELECT status,batch_number FROM extension_operation_runs WHERE id=$1")
            .bind(paged_export)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(batches, 3);
    let paged_key: String = sqlx::query_scalar("SELECT object_key FROM extension_operation_artifacts WHERE operation_run_id=$1 AND state='completed' AND direction='output'")
        .bind(paged_export).fetch_one(&pool).await.unwrap();
    let csv = String::from_utf8(store.get(&paged_key).await.unwrap().bytes.to_vec()).unwrap();
    assert_eq!(csv.lines().count(), 42);
    assert!(csv.starts_with("ID\n"));
    assert!(csv.lines().any(|line| line == "SKU-41"));
    assert!(!csv.contains("SKU-41-CHANGED"));
    sqlx::query("UPDATE extension_operation_runs SET completed_at=clock_timestamp()-interval '31 days' WHERE id=$1")
        .bind(run).execute(&pool).await.unwrap();
    repository
        .expire_extension_operation_storage()
        .await
        .unwrap();
    assert!(
        repository
            .completed_extension_operation_artifact(run, artifact_id)
            .await
            .is_err()
    );
    for key in repository
        .pending_extension_operation_object_deletions()
        .await
        .unwrap()
    {
        store.delete(&key).await.unwrap();
        repository
            .confirm_extension_operation_object_deletion(&key)
            .await
            .unwrap();
    }
    assert!(store.get(&key).await.is_err());

    // Retention then removes the expired run's rows; the unexpired export stays.
    sqlx::query("UPDATE extension_operation_runs SET created_at=clock_timestamp()-interval '31 days' WHERE id=$1")
        .bind(run).execute(&pool).await.unwrap();
    assert_eq!(
        AttricatRepository::system(pool.clone())
            .purge_extension_operation_runs_batch("30".parse().unwrap(), 1000)
            .await
            .unwrap(),
        1
    );
    let (runs, artifacts, tasks): (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM extension_operation_runs WHERE id=$1), (SELECT count(*) FROM extension_operation_artifacts WHERE operation_run_id=$1), (SELECT count(*) FROM tasks WHERE subject_id=$1)")
        .bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!((runs, artifacts, tasks), (0, 0, 0));
    let exported: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE id=$1")
            .bind(paged_export)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(exported, 1);
    assert!(store.get(&paged_key).await.is_ok());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn artifact_completion_faults_abort_metadata_and_delete_orphans(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        storage::StoredObject,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let inner = Arc::new(FakeObjectStore::available());
    let store = Arc::new(FaultingArtifactStore::new(
        inner.clone(),
        pool.clone(),
        ArtifactUploadFault::FailUpload,
    ));
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &artifact_operation_release_archive(
                "acme.artifact-fault",
                &artifact_stream_component(),
            ),
        )
        .await
        .unwrap();
    for capability in ["artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.artifact-fault", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.artifact-fault")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-fault")
        .await
        .unwrap()
        .installed_release_id;
    let input = vec![9_u8; 64 * 1024 + 1];
    let file_id = Uuid::new_v4();
    inner
        .put(
            "files/fault-input",
            StoredObject {
                bytes: input.clone().into(),
                content_type: Some("application/octet-stream".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'fault.bin','fault.bin','application/octet-stream',$3,$4,'files/fault-input','ready')")
        .bind(file_id).bind(workspace).bind(input.len() as i64).bind(hex::encode(Sha256::digest(&input))).execute(&pool).await.unwrap();

    let retained_before_failures = inner.object_count().await;
    for (idempotency_key, fault) in [
        ("upload-failure", ArtifactUploadFault::FailUpload),
        (
            "database-failure",
            ArtifactUploadFault::DeleteMetadataBeforeCompletion,
        ),
    ] {
        store.set_fault(fault).await;
        let run_id = repository
            .start_extension_operation(StartExtensionOperation {
                extension_id: "acme.artifact-fault".into(),
                expected_release_id: release_id,
                operation_id: "copy".into(),
                input: json!({}),
                source_reference: json!({"input_file_id": file_id}),
                destination_reference: json!({}),
                idempotency_key: idempotency_key.into(),
                schedule_id: None,

                configuration_snapshot: None,
            })
            .await
            .unwrap();
        let task = repository
            .claim_task_for_kinds(
                idempotency_key,
                Duration::from_secs(30),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task)
            .await
            .unwrap();
        let states: Vec<String> = sqlx::query_scalar("SELECT state FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output'")
            .bind(run_id).fetch_all(&pool).await.unwrap();
        if matches!(fault, ArtifactUploadFault::FailUpload) {
            assert_eq!(states, ["aborted"]);
        } else {
            // The injected delete simulates a database completion failure after
            // object upload. Runtime compensation removes the orphan object.
            assert!(states.is_empty());
        }
    }
    assert_eq!(
        inner.object_count().await,
        retained_before_failures,
        "failed outputs are never retained"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn client_artifacts_revalidate_against_the_installed_release(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive("acme.client"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    let release = repository
        .installed_extension("acme.client")
        .await
        .unwrap()
        .installed_release_id;
    let (base, server) = start_server_with_object_store(pool, store).await;
    let client = authenticated_client();
    let url = format!("{base}/extensions/acme.client/panel/artifact");
    let response = client.get(&url).send().await.unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-cache");
    let etag = response.headers()["etag"].clone();
    assert_eq!(etag, format!("\"{release}/panel\"").as_str());
    assert_eq!(response.bytes().await.unwrap().as_ref(), b"export {}");

    let revalidated = client
        .get(&url)
        .header("if-none-match", etag)
        .send()
        .await
        .unwrap();
    assert_eq!(revalidated.status(), reqwest::StatusCode::NOT_MODIFIED);
    let stale = client
        .get(&url)
        .header("if-none-match", "\"previous-release/panel\"")
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), reqwest::StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn frame_failures_are_counted_only_for_enabled_contributions(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive("acme.client"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    let (base, server) = start_server_with_object_store(pool, store).await;
    let client = authenticated_client();
    let report = |contribution: &str, kind: &str| {
        client
            .post(format!(
                "{base}/extensions/acme.client/{contribution}/frame-failures"
            ))
            .json(&json!({ "kind": kind }))
            .send()
    };
    // A disabled extension's frame never runs, so it is not counted.
    let disabled = report("panel", "start_failed").await.unwrap();
    assert_eq!(disabled.status(), reqwest::StatusCode::NOT_FOUND);

    repository.enable_extension("acme.client").await.unwrap();
    for kind in ["start_failed", "stopped_working"] {
        assert_eq!(
            report("panel", kind).await.unwrap().status(),
            reqwest::StatusCode::NO_CONTENT
        );
    }
    let unknown = report("unknown", "start_failed").await.unwrap();
    assert_eq!(unknown.status(), reqwest::StatusCode::NOT_FOUND);
    let invalid = report("panel", "exploded").await.unwrap();
    assert!(invalid.status().is_client_error());

    let metrics = reqwest::Client::new()
        .get(format!("{base}/metrics"))
        .bearer_auth(METRICS_TOKEN)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for kind in ["start_failed", "stopped_working"] {
        assert!(metrics.contains(&format!(
            "attricat_extension_frame_failures_total{{extension=\"acme.client\",contribution=\"panel\",kind=\"{kind}\"}}"
        )));
    }
    assert!(!metrics.contains("contribution=\"unknown\""));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_lookup_resolves_like_an_upsert(pool: sqlx::PgPool) {
    let workspace_id = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(workspace_id)
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: KEYED_SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let attribute = |code: &str| {
        blueprint
            .attributes
            .iter()
            .find(|attribute| attribute.code == code)
            .unwrap()
            .id
    };
    let mut created = Vec::new();
    for external_id in ["EXT-9", "EXT-10"] {
        created.push(
            repository
                .create_record_with_values(
                    blueprint.blueprint.id,
                    blueprint.blueprint.version,
                    vec![
                        NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("external_id".into()),
                            context_id: None,
                            value: json!(external_id),
                        },
                        NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("title".into()),
                            context_id: None,
                            value: json!("shared title"),
                        },
                    ],
                    vec![],
                    json!({}),
                )
                .await
                .unwrap(),
        );
    }
    let lookup = |attribute_id, value: &'static str| {
        repository.extension_attricat_lookup(
            blueprint.blueprint.id,
            blueprint.blueprint.version,
            attribute_id,
            value,
        )
    };
    // The declared key is case-insensitive, as the upsert resolves it.
    assert_eq!(
        lookup(attribute("external_id"), "ext-9")
            .await
            .unwrap()
            .unwrap()
            .id,
        created[0].id
    );
    // A value shared by several records names none of them.
    assert!(lookup(attribute("title"), "shared title").await.is_err());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_installation_from_an_older_manifest_contract_can_be_disabled_and_removed(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive("acme.client"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    // The stored release declares an outlet this host no longer has.
    sqlx::query("UPDATE installed_extension_releases SET manifest = jsonb_set(manifest, '{ui,0,outlet}', '\"retired_outlet\"') WHERE extension_id = 'acme.client'")
        .execute(&pool)
        .await
        .unwrap();

    repository.disable_extension("acme.client").await.unwrap();
    repository.remove_extension("acme.client").await.unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn declarative_cells_reach_the_runtime_and_check_column_props(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &cell_release_archive("acme.cells"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.cells", "capability", "client.explorer_table_cell")
        .await
        .unwrap();
    repository.enable_extension("acme.cells").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let cell = contributions
        .iter()
        .find(|item| item.contribution_key == "acme.cells:acme.cells.amount")
        .unwrap();
    assert!(cell.artifact_key.is_none());
    assert_eq!(
        serde_json::to_value(cell.cell.as_ref().unwrap()).unwrap()["display"],
        json!({"type": "number", "precision": {"prop": "precision"}, "unit": {"prop": "unit"}})
    );

    let definition = |code: &str, field: &str, props: &str| {
        format!(
            r#"
format_version: 1
code: {code}
name: Cells
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - field: {field}
        renderer:
          id: acme.cells.amount
          version: 1
          props: {props}
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#
        )
    };
    repository
        .create_blueprint(CreateBlueprint {
            definition: definition("cells_valid", "price", "{precision: 2, unit: EUR}"),
        })
        .await
        .unwrap();
    for (code, field, props, problem) in [
        (
            "cells_precision",
            "price",
            "{precision: 9}",
            "prop 'precision'",
        ),
        (
            "cells_unknown",
            "price",
            "{currency: EUR}",
            "prop 'currency'",
        ),
        ("cells_string", "title", "{}", "not declared for string"),
    ] {
        let error = repository
            .create_blueprint(CreateBlueprint {
                definition: definition(code, field, props),
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(problem), "{code}: {error}");
    }
}

/// A release whose upgrades differ only in what each test changes.
fn upgrade_release_archive(version: &str, manifest_changes: Value) -> Vec<u8> {
    let mut manifest = json!({
        "manifest_version": 1,
        "name": "Upgrade extension",
        "version": version,
        "description": "upgrade integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.upgrade", "host_api": "^1.0"},
        "permissions": ["network.request", "configuration.write"],
        "host_permissions": [{
            "id": "api",
            "matches": ["https://api.acme.example/v1/*"],
            "methods": ["GET"]
        }],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "configuration": {
            "version": 1,
            "schema": {"type": "object", "required": ["endpoint"], "properties": {"endpoint": {"type": "string"}}}
        },
        "scoped_configuration": {
            "version": 1,
            "scopes": ["attribute", "blueprint"],
            "schema": {"type": "object"}
        },
        "server": {"operations": [{
            "id": "sync", "handler": "sync", "request_schema": {"type": "object"},
            "max_request_bytes": 1024, "max_checkpoint_bytes": 1024
        }]}
    });
    for (key, value) in manifest_changes.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(
            &mut tar,
            "manifest.json",
            &serde_json::to_vec(&manifest).unwrap(),
        );
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_upgrade_keeps_what_the_new_release_leaves_unchanged(pool: sqlx::PgPool) {
    const ID: &str = "acme.upgrade";
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());
    let v1 = installer
        .install("test", &upgrade_release_archive("1.0.0", json!({})))
        .await
        .unwrap()
        .installed_release_id;
    let endpoint = json!({"endpoint": "https://api.acme.example"});
    repository
        .configure_extension(ID, endpoint.clone())
        .await
        .unwrap();
    let grant_all = async |repository: &AttricatRepository| {
        for capability in ["network.request", "configuration.write"] {
            repository
                .grant_extension(ID, "capability", capability)
                .await
                .unwrap();
        }
        repository
            .grant_extension(ID, "host_permission", "api")
            .await
            .unwrap();
    };
    grant_all(&repository).await;
    repository.enable_extension(ID).await.unwrap();
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    let scope = api::repository::ExtensionConfigurationScope {
        kind: api::extensions::ConfigurationScope::Attribute,
        blueprint_id: blueprint.blueprint.id,
        blueprint_version: blueprint.blueprint.version,
        attribute_id: Some(blueprint.attributes[0].id),
    };
    repository
        .extension_scoped_configuration_set(ID, v1, &scope, json!({"rounding": 2}))
        .await
        .unwrap();
    let blueprint_scope = api::repository::ExtensionConfigurationScope {
        kind: api::extensions::ConfigurationScope::Blueprint,
        blueprint_id: blueprint.blueprint.id,
        blueprint_version: blueprint.blueprint.version,
        attribute_id: None,
    };
    repository
        .extension_scoped_configuration_set(ID, v1, &blueprint_scope, json!({"currency": "EUR"}))
        .await
        .unwrap();
    let schedule = repository
        .create_extension_operation_schedule(api::repository::CreateExtensionOperationSchedule {
            extension_id: ID.into(),
            release_id: v1,
            operation_id: "sync".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            interval_seconds: 60,
        })
        .await
        .unwrap();
    let start = |key: &'static str, release: Uuid| api::repository::StartExtensionOperation {
        extension_id: ID.into(),
        expected_release_id: release,
        operation_id: "sync".into(),
        input: json!({}),
        source_reference: json!({}),
        destination_reference: json!({}),
        idempotency_key: key.into(),
        schedule_id: None,
        configuration_snapshot: None,
    };
    let queued = repository
        .start_extension_operation(start("queued", v1))
        .await
        .unwrap();
    let schedule_release = async |pool: &sqlx::PgPool| -> Uuid {
        sqlx::query_scalar(
            "SELECT installed_release_id FROM extension_operation_schedules WHERE id = $1",
        )
        .bind(schedule.id)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let run_status = async |pool: &sqlx::PgPool, run: Uuid| -> String {
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id = $1")
            .bind(run)
            .fetch_one(pool)
            .await
            .unwrap()
    };

    // Nothing to review: it stays enabled with its settings, and the run
    // that can never resume on the old release ends.
    let upgraded = installer
        .upgrade("test", &upgrade_release_archive("1.1.0", json!({})))
        .await
        .unwrap();
    assert_eq!(upgraded.state, ExtensionState::Enabled);
    assert_eq!(upgraded.configuration, endpoint);
    let v2 = upgraded.installed_release_id;
    assert_eq!(
        repository
            .extension_scoped_configuration_get(ID, v2, &scope)
            .await
            .unwrap(),
        Some(json!({"rounding": 2}))
    );
    assert_eq!(
        repository
            .extension_scoped_configuration_get(ID, v2, &blueprint_scope)
            .await
            .unwrap(),
        Some(json!({"currency": "EUR"}))
    );
    assert_eq!(schedule_release(&pool).await, v2);
    assert_eq!(run_status(&pool, queued).await, "cancelled");

    // A run a worker already holds learns it was cancelled from that worker.
    let held = repository
        .start_extension_operation(start("held", v2))
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "upgrade-test",
            std::time::Duration::from_secs(30),
            &[api::task_queue::TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();

    // A rule with the same ID that reaches further is reviewed again.
    let widened = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.2.0",
                json!({"host_permissions": [{
                    "id": "api",
                    "matches": ["https://*.acme.example/*"],
                    "methods": ["GET", "POST"]
                }]}),
            ),
        )
        .await
        .unwrap();
    assert_eq!(widened.state, ExtensionState::Disabled);
    assert_eq!(widened.configuration, endpoint);
    let grants = repository.extension_grants(ID).await.unwrap();
    assert!(!grants.iter().any(|grant| grant.grant_id == "api"));
    assert!(
        grants
            .iter()
            .any(|grant| grant.grant_id == "network.request")
    );

    let runtime = api::extension_runtime::ExtensionRuntime::new(
        store.clone(),
        api::extension_runtime::ExtensionRuntimeConfig::default(),
    )
    .unwrap();
    api::extension_runtime::ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task)
        .await
        .unwrap();
    assert_eq!(run_status(&pool, held).await, "cancelled");

    // A new required permission is reviewed too, and the rest stay granted.
    grant_all(&repository).await;
    repository.enable_extension(ID).await.unwrap();
    let asking = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.3.0",
                json!({
                    "permissions": ["network.request", "configuration.write", "secrets.read"],
                    "host_permissions": [{
                        "id": "api",
                        "matches": ["https://*.acme.example/*"],
                        "methods": ["GET", "POST"]
                    }]
                }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(asking.state, ExtensionState::Disabled);
    assert!(
        repository
            .extension_grants(ID)
            .await
            .unwrap()
            .iter()
            .any(|grant| grant.grant_id == "api")
    );
    let schedule_before = schedule_release(&pool).await;

    // Configuration that no longer fits is cleared, and a schedule holding it
    // stays behind and pauses; a new scoped version leaves old values out.
    let changed = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.4.0",
                json!({
                    "configuration": {
                        "version": 2,
                        "schema": {"type": "object", "required": ["url"], "properties": {"url": {"type": "string"}}}
                    },
                    "scoped_configuration": {
                        "version": 2,
                        "scopes": ["attribute"],
                        "schema": {"type": "object"}
                    }
                }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(changed.configuration, json!({}));
    assert_eq!(changed.state, ExtensionState::Disabled);
    assert_eq!(schedule_release(&pool).await, schedule_before);
}

/// A release with native UI: a blueprint panel and a string attribute editor,
/// both drawn from one Worker bundle built against UI kit 1.0.0.
fn native_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Native extension",
        "version": "1.0.0",
        "description": "native UI integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["client.blueprint_panel", "client.attribute_editor"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [
            {"id": "ui", "kind": "client_native", "path": "ui.js", "ui_kit": "^1.0"},
            {"id": "page", "kind": "client_frame", "path": "page.js"}
        ],
        "ui": [
            {"id": "summary", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"},
            {"id": "page", "version": 1, "kind": "route", "artifact": "page", "title": "Page"},
            {
                "id": "formula",
                "version": 1,
                "kind": "editor",
                "artifact": "ui",
                "outlet": "attribute_editor",
                "title": "Formula",
                "editor": {
                    "value_types": ["string"],
                    "props": {"rows": {"type": "integer", "minimum": 1, "maximum": 8}}
                }
            }
        ]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "ui.js", b"export {}");
        append_file(&mut tar, "ui.js.build.json", br#"{"ui_kit":"1.0.0"}"#);
        append_file(&mut tar, "page.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn native_contributions_reach_the_runtime_and_editors_are_checked_on_publish(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &native_release_archive("acme.native"))
        .await
        .unwrap();
    for capability in ["client.blueprint_panel", "client.attribute_editor"] {
        repository
            .grant_extension("acme.native", "capability", capability)
            .await
            .unwrap();
    }
    repository.enable_extension("acme.native").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let find = |id: &str| {
        contributions
            .iter()
            .find(|item| item.contribution_key == format!("acme.native:{id}"))
            .unwrap()
            .clone()
    };
    let summary = find("summary");
    assert_eq!(summary.rendering, Some(RenderingMode::Native));
    assert_eq!(summary.ui_kit.as_deref(), Some("1.0.0"));
    let page = find("page");
    assert_eq!(page.rendering, Some(RenderingMode::Frame));
    assert_eq!(page.ui_kit, None);
    let editor = find("formula");
    assert_eq!(editor.editor.as_ref().unwrap().value_types, vec!["string"]);

    let definition = |code: &str, field: &str, props: &str| {
        format!(
            r#"
format_version: 1
code: {code}
name: Editors
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    children:
      - type: field
        field: {field}
        editor:
          extension_id: acme.native
          id: formula
          version: 1
          props: {props}
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#
        )
    };
    repository
        .create_blueprint(CreateBlueprint {
            definition: definition("editors_valid", "title", "{rows: 3}"),
        })
        .await
        .unwrap();
    for (code, field, props, problem) in [
        ("editors_rows", "title", "{rows: 9}", "prop 'rows'"),
        ("editors_unknown", "title", "{size: 1}", "prop 'size'"),
        ("editors_number", "price", "{}", "not declared for number"),
    ] {
        let error = repository
            .create_blueprint(CreateBlueprint {
                definition: definition(code, field, props),
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(problem), "{code}: {error}");
    }

    // Another extension's editor of the same ID does not satisfy the reference.
    let other_extension = definition("editors_other", "title", "{}")
        .replace("extension_id: acme.native", "extension_id: acme.other");
    let error = repository
        .create_blueprint(CreateBlueprint {
            definition: other_extension,
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("acme.other:formula@1"), "{error}");

    // A development build replaces only the native Worker, and only on a
    // server with developer tools.
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let upload = client
        .put(format!("{base}/extensions/acme.native/dev-artifact"))
        .body("export const dev = 1;")
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::NOT_FOUND);
    server.abort();
    let (base, server) = start_server_with_config(pool, |state| {
        state.devtools_enabled = true;
        state.object_store = store.clone();
    })
    .await;
    let upload = client
        .put(format!("{base}/extensions/acme.native/dev-artifact"))
        .body("export const dev = 1;")
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::NO_CONTENT);
    let runtime: Value = client
        .get(format!("{base}/extensions/runtime"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let revision_of = |id: &str| {
        runtime
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap()["artifact_revision"]
            .clone()
    };
    assert!(revision_of("summary").is_string());
    assert!(revision_of("page").is_null());
    let served = client
        .get(format!("{base}/extensions/acme.native/summary/artifact"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        served.bytes().await.unwrap().as_ref(),
        b"export const dev = 1;"
    );
    let frame = client
        .get(format!("{base}/extensions/acme.native/page/artifact"))
        .send()
        .await
        .unwrap();
    assert_eq!(frame.bytes().await.unwrap().as_ref(), b"export {}");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn changing_extension_storage_takes_record_write_authority(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    for capability in ["storage.extension", "client.record_tab"] {
        repository
            .grant_extension("acme.storage", "capability", capability)
            .await
            .unwrap();
    }
    repository.enable_extension("acme.storage").await.unwrap();
    let (viewer, viewer_membership) = support::add_workspace_user(&pool).await;
    support::grant_role(
        &pool,
        viewer_membership,
        support::VIEWER_ROLE_ID,
        support::GrantScope::Workspace,
    )
    .await;
    let (base_url, server) = start_server_with_config(pool.clone(), |_| {}).await;
    let path = format!(
        "{base_url}/extensions/acme.storage/panel/storage/{}",
        installed.installed_release_id
    );
    let set = json!({"operation": "set", "key": "state", "value": {"enabled": true}});
    let viewer = support::client_for(viewer);

    let owner_set = authenticated_client()
        .post(&path)
        .json(&set)
        .send()
        .await
        .unwrap();
    assert_eq!(owner_set.status(), reqwest::StatusCode::OK);
    for write in [set.clone(), json!({"operation": "delete", "key": "state"})] {
        let refused = viewer.post(&path).json(&write).send().await.unwrap();
        assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
    }
    let read = viewer
        .post(&path)
        .json(&json!({"operation": "get", "key": "state"}))
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), reqwest::StatusCode::OK);
    let entry: Value = read.json().await.unwrap();
    assert_eq!(entry["value"], json!({"enabled": true}));
    server.abort();
}

/// A later version can remove a manifest field, leaving an installed release
/// with a stored manifest it refuses to decode.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_unreadable_manifest_only_stops_its_own_extension(pool: sqlx::PgPool) {
    const BROKEN: &str = "acme.upgrade";
    const HEALTHY: &str = "acme.client";
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let store = Arc::new(FakeObjectStore::available());
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());

    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive(HEALTHY),
        )
        .await
        .unwrap();
    repository
        .grant_extension(HEALTHY, "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension(HEALTHY).await.unwrap();

    installer
        .install(
            "github:acme/upgrade@v1.0.0",
            &upgrade_release_archive("1.0.0", json!({})),
        )
        .await
        .unwrap();
    repository
        .configure_extension(BROKEN, json!({"endpoint": "https://api.acme.example/v1"}))
        .await
        .unwrap();
    for (kind, id) in [
        ("capability", "network.request"),
        ("capability", "configuration.write"),
        ("host_permission", "api"),
    ] {
        repository.grant_extension(BROKEN, kind, id).await.unwrap();
    }
    repository.enable_extension(BROKEN).await.unwrap();
    sqlx::query(
        "UPDATE installed_extension_releases SET manifest = jsonb_set(manifest, '{removed_field}', '[]') WHERE extension_id = $1",
    )
    .bind(BROKEN)
    .execute(&pool)
    .await
    .unwrap();

    // A new repository has not cached the manifest, like a restarted server.
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(contributions.len(), 1);
    assert_eq!(contributions[0].extension_id, HEALTHY);
    repository.enabled_extension_event_types().await.unwrap();
    repository.enabled_field_note_providers().await.unwrap();
    repository.enabled_export_destinations().await.unwrap();

    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let status = async |path: String| client.get(path).send().await.unwrap().status();
    assert_eq!(
        status(format!("{base}/extensions/runtime")).await,
        reqwest::StatusCode::OK
    );
    assert_eq!(
        status(format!(
            "{base}/extensions/{BROKEN}/host-permission-budgets"
        ))
        .await,
        reqwest::StatusCode::OK
    );
    let installations: Value = client
        .get(format!("{base}/extensions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let unreadable = |id: &str| {
        installations
            .as_array()
            .unwrap()
            .iter()
            .find(|installation| installation["extension_id"] == id)
            .unwrap()["manifest_unreadable"]
            .clone()
    };
    assert_eq!(unreadable(BROKEN), json!(true));
    assert_eq!(unreadable(HEALTHY), json!(false));
    server.abort();

    // Upgrading replaces it, for review: nothing says what the grants allowed.
    let installer = ExtensionInstaller::new(repository.clone(), store);
    let upgraded = installer
        .upgrade("test", &upgrade_release_archive("1.1.0", json!({})))
        .await
        .unwrap();
    assert_eq!(upgraded.state, ExtensionState::Disabled);
    assert!(
        repository
            .extension_grants(BROKEN)
            .await
            .unwrap()
            .is_empty()
    );
    for (kind, id) in [
        ("capability", "network.request"),
        ("capability", "configuration.write"),
        ("host_permission", "api"),
    ] {
        repository.grant_extension(BROKEN, kind, id).await.unwrap();
    }
    repository.enable_extension(BROKEN).await.unwrap();
    assert!(repository.enabled_extension_event_types().await.is_ok());
}

/// A run whose task ran out of failures has to end with it, or its schedule and
/// connector job would treat it as active forever and it could not be replayed.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_exhausted_operation_task_dead_letters_a_run_left_leased(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let component = artifact_stream_component();
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &artifact_operation_release_archive("acme.artifact-wit", &component),
        )
        .await
        .unwrap();
    for capability in ["artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.artifact-wit", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.artifact-wit")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-wit")
        .await
        .unwrap()
        .installed_release_id;
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-wit".into(),
            expected_release_id: release_id,
            operation_id: "copy".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "exhausted".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "exhausted-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        repository
            .begin_extension_operation_task(&task)
            .await
            .unwrap()
            .is_some()
    );

    let handler = ExtensionOperationTaskHandler::new(
        repository.clone(),
        ExtensionRuntime::new(store, ExtensionRuntimeConfig::default()).unwrap(),
    );
    assert!(handler.on_exhausted(&task, "gave up").await.unwrap());

    let run_status: String =
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let task_status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = $1")
        .bind(task.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (run_status.as_str(), task_status.as_str()),
        ("dead_letter", "dead_letter")
    );
}

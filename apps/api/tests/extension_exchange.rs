//! `transfer.exchange-v1` and `artifacts.publish-input` (host API 1.7)
//! against a render service on a private, configured host: a real HTTPS
//! server on `localhost` reached without the development egress overrides.
//! An operation sends an output, keeps the response as an input artifact,
//! publishes it as a run output and attaches it to a record, without the
//! component copying the bytes.

use crate::extension_private_destinations::{
    LARGE_RESPONSE_BYTES, RECEIVED, RENDERED_PREFIX, private_service,
};
use crate::support;

use std::sync::Arc;

use api::{
    repository::{AttricatRepository, StartExtensionOperation},
    storage::FakeObjectStore,
};
use support::*;

const EXTENSION: &str = "acme.exchange";
const PERMISSIONS: &[&str] = &[
    "network.request",
    "secrets.read",
    "artifacts.read",
    "artifacts.write",
    "attricat.write",
];
/// The response bytes the render rule keeps.
const MAX_TRANSFER_BYTES: usize = 1024;
/// The render rule's timeout, well below the slow endpoint's stall.
const TIMEOUT_MS: u64 = 1000;
/// The output the operation sends, and what the service answers.
const REQUEST_BODY: &str = "{\"template\":\"datasheet\"}";
/// The largest run's artifact quota (`MAX_OPERATION_RUN_ARTIFACT_BYTES`).
const RUN_ARTIFACT_QUOTA: i64 = 2 * 1024 * 1024 * 1024;
/// The largest single artifact (`MAX_OPERATION_ARTIFACT_BYTES`).
const ARTIFACT_QUOTA: i64 = 1024 * 1024 * 1024;

const BLUEPRINT: &str = r#"
format_version: 1
code: exchange_datasheet
name: Datasheet
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: document
    value_type: file
"#;

fn archive() -> Vec<u8> {
    let manifest = json!({
        "manifest_version": 1,
        "name": "Exchange fixture",
        "version": "1.0.0",
        "description": "transfer.exchange-v1 and artifacts.publish-input",
        "icons": {"48": "icon.png"},
        "attricat": {"id": EXTENSION, "host_api": "^1.7"},
        "permissions": PERMISSIONS,
        "configuration": {"version": 1, "schema": {
            "type": "object", "properties": {"render_url": {"type": "string"}}
        }},
        "host_permissions": [{
            "id": "render", "host_from": "render_url", "paths": ["/svc/*"],
            "private_destinations": true, "methods": ["POST", "PUT"],
            "idempotent_delivery": true, "max_transfer_bytes": MAX_TRANSFER_BYTES,
            "timeout_ms": TIMEOUT_MS, "response_headers": ["x-render-id"]
        }],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {
            "operations": [{"id": "transfer", "handler": "transfer", "request_schema": {"type": "object"}, "max_request_bytes": 65536, "max_checkpoint_bytes": 65536}]
        }
    });
    let component = build_test_component(
        "attricat-export-test-component",
        "export-test.component.wasm",
    );
    let manifest = serde_json::to_vec(&manifest).unwrap();
    tar_zst(&[("manifest.json", &manifest), ("server.wasm", &component)])
}

struct Fixture {
    repository: AttricatRepository,
    store: Arc<FakeObjectStore>,
    release: Uuid,
    base: String,
}

/// Installs the extension with its render service approved at
/// `https://localhost:<port>`.
async fn fixture(pool: &sqlx::PgPool) -> Fixture {
    let port = private_service();
    // Secrets are encrypted under a process-wide key.
    api::repository::use_extension_credential_key(TEST_CREDENTIAL_KEY);
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    let store = Arc::new(FakeObjectStore::available());
    api::extension_installer::ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &archive())
        .await
        .unwrap();
    let base = format!("https://localhost:{port}");
    repository
        .configure_extension(EXTENSION, json!({"render_url": base}))
        .await
        .unwrap();
    for capability in PERMISSIONS {
        repository
            .grant_extension(EXTENSION, "capability", capability)
            .await
            .unwrap();
    }
    repository
        .grant_extension_destination(
            EXTENSION,
            "host_permission",
            "render",
            Some(&format!("localhost:{port}")),
        )
        .await
        .unwrap();
    repository
        .put_extension_secret(EXTENSION, "render-token", "s3cret")
        .await
        .unwrap();
    repository.enable_extension(EXTENSION).await.unwrap();
    let release = repository
        .installed_extension(EXTENSION)
        .await
        .unwrap()
        .installed_release_id;
    Fixture {
        repository,
        store,
        release,
        base,
    }
}

/// An exchange of the run's output with `path`, under `key`.
fn exchange(base: &str, path: &str, key: &str) -> Value {
    json!({
        "host_permission_id": "render", "url": format!("{base}{path}"), "method": "POST",
        "exchange_key": key,
        "secret_headers": [{"secret": "render-token", "header": "authorization", "prefix": "Bearer "}]
    })
}

/// Starts a transfer run with `steps` (the output is added), optionally
/// filling its artifact quota first, runs it and returns its ID and
/// checkpoint.
async fn run(
    pool: &sqlx::PgPool,
    fixture: &Fixture,
    key: &str,
    mut steps: Value,
    quota_used: Option<i64>,
) -> (Uuid, Value) {
    steps["output"] = json!({"text": REQUEST_BODY, "media_type": "application/json"});
    let run = fixture
        .repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: EXTENSION.into(),
            expected_release_id: fixture.release,
            operation_id: "transfer".into(),
            input: json!({"transfer": steps}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: key.into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    if let Some(mut used) = quota_used {
        // Completed artifacts outside the host's object prefixes, which
        // count against the run's quota like any other.
        while used > 0 {
            let size = used.min(ARTIFACT_QUOTA);
            sqlx::query("INSERT INTO extension_operation_artifacts(id,workspace_id,extension_id,installed_release_id,operation_run_id,direction,state,content_length,checksum_sha256,object_key,completed_at) VALUES($1,$2,$3,$4,$5,'output','completed',$6,$7,$8,now())")
                .bind(Uuid::new_v4()).bind(bootstrap_workspace_id()).bind(EXTENSION).bind(fixture.release).bind(run)
                .bind(size).bind("0".repeat(64)).bind(format!("test/quota-{}", Uuid::new_v4()))
                .execute(pool).await.unwrap();
            used -= size;
        }
    }
    drain_extension_operations(&fixture.repository, fixture.store.clone()).await;
    let (status, checkpoint): (String, Value) =
        sqlx::query_as("SELECT status,checkpoint FROM extension_operation_runs WHERE id=$1")
            .bind(run)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(status, "completed", "{checkpoint}");
    (run, checkpoint["transfer"].clone())
}

fn received(path: &str) -> Vec<Value> {
    RECEIVED
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request["path"] == path)
        .cloned()
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_exchange_keeps_the_response_publishes_it_and_attaches_it(pool: sqlx::PgPool) {
    let fixture = fixture(&pool).await;
    let blueprint = published_blueprint(&fixture.repository, BLUEPRINT).await;
    let record = titled_record(&fixture.repository, blueprint, "Datasheet 3").await;
    let key = format!("render-{}", Uuid::new_v4());
    let path = format!("/svc/render/{key}");
    let render = exchange(&fixture.base, &path, &key);
    let (run, transfer) = run(
        &pool,
        &fixture,
        &key,
        json!({
            "exchange": render, "exchange_again": render,
            "publish": {"name": "datasheet-3.pdf"}, "publish_again": {"name": "datasheet-3.pdf"},
            "attach": {"record_id": record, "attribute_code": "document", "filename": "datasheet-3.pdf"}
        }),
        None,
    )
    .await;

    let expected = [RENDERED_PREFIX, REQUEST_BODY.as_bytes()].concat();
    let exchanged = &transfer["exchange"];
    let result = &exchanged["result"];
    assert_eq!(result["outcome"], "response", "{transfer}");
    assert_eq!(result["status"], 200);
    assert_eq!(result["replayed"], false);
    assert_eq!(result["headers"]["x-render-id"], "r-1");
    assert_eq!(result["headers"]["content-type"], "application/pdf");
    assert!(result["headers"].get("set-cookie").is_none());
    assert_eq!(exchanged["length"], expected.len());
    assert_eq!(exchanged["media_type"], "application/pdf");
    assert_eq!(exchanged["text"].as_str().unwrap().as_bytes(), expected);

    // The replay returns the same artifact and sends nothing.
    let again = &transfer["exchange_again"]["result"];
    assert_eq!(again["replayed"], true, "{transfer}");
    assert_eq!(again["artifact_id"], result["artifact_id"]);
    let requests = received(&path);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["idempotency_key"], format!("{run}:{key}"));
    assert_eq!(requests[0]["authorization"], "Bearer s3cret");

    // Published once, as a named run output with the response's bytes.
    let published = &transfer["publish"]["artifact_id"];
    assert!(published.is_string(), "{transfer}");
    assert_eq!(&transfer["publish_again"]["artifact_id"], published);
    let outputs = fixture
        .repository
        .list_completed_extension_operation_artifacts(run)
        .await
        .unwrap();
    let output = outputs
        .iter()
        .find(|output| json!(output.id.to_string()) == *published)
        .expect("the published input is a run output");
    assert_eq!(output.content_length, expected.len() as i64);
    assert_eq!(output.media_type, "application/pdf");
    let name: Option<String> =
        sqlx::query_scalar("SELECT output_name FROM extension_operation_artifacts WHERE id=$1")
            .bind(output.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(name.as_deref(), Some("datasheet-3.pdf"));

    // And attached to the record as a file of its own.
    let attached = &transfer["attach"];
    assert_eq!(attached["replayed"], false, "{transfer}");
    assert_eq!(attached["file"]["filename"], "datasheet-3.pdf");
    let files: Vec<String> = sqlx::query_scalar("SELECT f.mime_type FROM attribute_file_references r JOIN attribute_values v ON v.id=r.attribute_value_id JOIN files f ON f.id=r.file_id WHERE v.record_id=$1")
        .bind(record)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(files, ["application/pdf"]);

    // Operators see the exchange in the run's delivery history.
    let history = fixture
        .repository
        .list_extension_http_deliveries(run)
        .await
        .unwrap();
    assert!(
        history
            .iter()
            .any(|entry| entry.kind == "exchange" && entry.delivery_key == key)
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_exchange_that_stalls_after_the_response_began_is_uncertain_and_never_resent(
    pool: sqlx::PgPool,
) {
    let fixture = fixture(&pool).await;
    let key = format!("slow-{}", Uuid::new_v4());
    let path = format!("/svc/slow/{key}");
    let slow = exchange(&fixture.base, &path, &key);
    let (_, transfer) = run(
        &pool,
        &fixture,
        &key,
        json!({"exchange": slow, "exchange_again": slow}),
        None,
    )
    .await;
    assert_eq!(
        transfer["exchange"]["result"]["outcome"], "uncertain",
        "{transfer}"
    );
    assert_eq!(transfer["exchange_again"]["result"]["outcome"], "uncertain");
    assert_eq!(transfer["exchange_again"]["result"]["replayed"], true);
    assert_eq!(received(&path).len(), 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_oversized_response_is_not_kept_and_a_changed_request_is_refused(pool: sqlx::PgPool) {
    const { assert!(LARGE_RESPONSE_BYTES > MAX_TRANSFER_BYTES) };
    let fixture = fixture(&pool).await;
    let key = format!("large-{}", Uuid::new_v4());
    // With a length the response is refused before it is read; without,
    // once it grows past the limit.
    for (endpoint, step) in [
        ("/svc/large", "exchange"),
        ("/svc/large-stream", "exchange"),
    ] {
        let path = format!("{endpoint}/{key}");
        let (_, transfer) = run(
            &pool,
            &fixture,
            &format!("{key}{endpoint}"),
            json!({
                step: exchange(&fixture.base, &path, &key),
                // The same key with another request is refused.
                "exchange_again": exchange(&fixture.base, &format!("{path}/other"), &key),
            }),
            None,
        )
        .await;
        let result = &transfer["exchange"]["result"];
        assert_eq!(result["outcome"], "uncertain", "{transfer}");
        assert_eq!(result["reason"], "response_too_large");
        assert_eq!(result["status"], 200);
        assert!(transfer["exchange_again"]["result"]["error"].is_string());
        assert_eq!(received(&path).len(), 1);
        assert!(received(&format!("{path}/other")).is_empty());
    }
    // Nothing was kept: no completed input holds a partial body.
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM extension_operation_artifacts WHERE direction='input' AND state='completed'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 0);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_an_input_counts_against_the_run_quota(pool: sqlx::PgPool) {
    let fixture = fixture(&pool).await;
    let key = format!("quota-{}", Uuid::new_v4());
    let path = format!("/svc/render/{key}");
    let response = (RENDERED_PREFIX.len() + REQUEST_BODY.len()) as i64;
    // Room for the output and the response, but not for publishing the
    // response a second time.
    let used = RUN_ARTIFACT_QUOTA - REQUEST_BODY.len() as i64 - 2 * response + 1;
    let (_, transfer) = run(
        &pool,
        &fixture,
        &key,
        json!({"exchange": exchange(&fixture.base, &path, &key), "publish": {"name": "too-much.pdf"}}),
        Some(used),
    )
    .await;
    assert_eq!(
        transfer["exchange"]["result"]["outcome"], "response",
        "{transfer}"
    );
    assert!(
        transfer["publish"]["error"]
            .as_str()
            .is_some_and(|error| error.contains("quota")),
        "{transfer}"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_exchange_to_a_configured_host_changed_after_approval_is_refused(pool: sqlx::PgPool) {
    let fixture = fixture(&pool).await;
    let moved = fixture.base.replace("localhost", "127.0.0.1");
    fixture
        .repository
        .configure_extension(EXTENSION, json!({"render_url": moved}))
        .await
        .unwrap();
    let key = format!("moved-{}", Uuid::new_v4());
    let path = format!("/svc/render/{key}");
    let (_, transfer) = run(
        &pool,
        &fixture,
        &key,
        json!({"exchange": exchange(&moved, &path, &key)}),
        None,
    )
    .await;
    assert!(
        transfer["exchange"]["result"]["error"]
            .as_str()
            .is_some_and(|error| error.contains("not granted")),
        "{transfer}"
    );
    assert!(received(&path).is_empty());
}

//! The `blueprint-records` host interface: what an import run may read, find
//! and write in its blueprint.

use std::sync::Arc;

use api::{
    extensions::InteractiveScope,
    repository::{
        AttricatRepository, AuthorizationActor, BlueprintRecordEffect, BlueprintRecordOutcome,
        ExtensionAttricatIntentStatus as Status, InteractiveRunScope, InteractiveRunStatus,
    },
    storage::FakeObjectStore,
};

use crate::record_imports::{CATEGORY, PRODUCT, category};
use crate::support;
use support::*;

const EXTENSION: &str = "acme.records";
const PERMISSIONS: &[&str] = &[
    "attricat.read",
    "attricat.write",
    "client.explorer_action",
    "client.operations.start",
];

fn system(pool: &PgPool) -> AttricatRepository {
    AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id())
}

fn scope(blueprint: (Uuid, i64), user_id: Uuid) -> InteractiveRunScope {
    InteractiveRunScope {
        actor: AuthorizationActor {
            user_id,
            token_id: None,
        },
        scope: InteractiveScope::Blueprint,
        record_ids: Vec::new(),
        blueprint_id: blueprint.0,
        blueprint_version: blueprint.1,
        context_id: None,
    }
}

fn owner_id() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

fn value(code: &str, value: impl Into<Value>) -> Value {
    json!({"attribute_code": code, "value": value.into()})
}

async fn write(
    repository: &AttricatRepository,
    scope: &InteractiveRunScope,
    request: Value,
) -> Vec<BlueprintRecordOutcome> {
    repository
        .for_interactive_run(EXTENSION, Uuid::new_v4(), scope)
        .write_blueprint_records(scope, serde_json::from_value(request).unwrap())
        .await
        .unwrap()
}

async fn live_records(pool: &PgPool, blueprint: (Uuid, i64)) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM records WHERE blueprint_id = $1 AND deleted_at IS NULL",
    )
    .bind(blueprint.0)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn rows_create_or_update_by_unique_key_once_per_batch(pool: PgPool) {
    // Starting a server gives the bootstrap owner their membership.
    let (_, server) = start_server(pool.clone()).await;
    let repository = system(&pool);
    published_blueprint(&repository, CATEGORY).await;
    let product = published_blueprint(&repository, PRODUCT).await;
    let scope = scope(product, owner_id());

    let first = json!({
        "batch_key": "run:0", "update_key": "sku",
        "rows": [
            {"key": "2", "values": [value("sku", "A-1"), value("name", "Lamp"), value("price", 10)]},
            {"key": "3", "values": [value("sku", "A-2"), value("price", "not a number")]},
            {"key": "4", "values": [value("sku", "A-3"), value("name", "Desk")]},
        ]
    });
    // A dry run reports the same rows and writes nothing.
    let mut dry = first.clone();
    dry["dry_run"] = json!(true);
    let checked = write(&repository, &scope, dry).await;
    assert_eq!(checked[0].status, Status::Validated);
    assert_eq!(checked[0].effect, Some(BlueprintRecordEffect::Create));
    assert_eq!(checked[0].record_id, None);
    assert_eq!(checked[1].status, Status::Rejected);
    assert_eq!(live_records(&pool, product).await, 0);

    let applied = write(&repository, &scope, first.clone()).await;
    let statuses: Vec<Status> = applied.iter().map(|row| row.status.clone()).collect();
    assert_eq!(
        statuses,
        [Status::Applied, Status::Rejected, Status::Applied]
    );
    // A rejection carries the code an API error would.
    let error = applied[1].error.as_ref().unwrap();
    assert!(!error.code.is_empty() && !error.message.is_empty());
    assert_ne!(error.code, "internal_error");
    assert_eq!(live_records(&pool, product).await, 2);

    // Running the batch again reports what it did, and writes nothing.
    let replayed = write(&repository, &scope, first).await;
    assert_eq!(replayed[0].status, Status::AlreadyApplied);
    assert_eq!(replayed[0].record_id, applied[0].record_id);
    assert_eq!(live_records(&pool, product).await, 2);

    // The key matches as unique keys compare: without case or outer spaces.
    let updated = write(
        &repository,
        &scope,
        json!({
            "batch_key": "run:1", "update_key": "sku",
            "rows": [{"key": "2", "values": [value("sku", " a-1 "), value("price", 12)]}]
        }),
    )
    .await;
    assert_eq!(updated[0].status, Status::Applied, "{:?}", updated[0].error);
    assert_eq!(updated[0].effect, Some(BlueprintRecordEffect::Update));
    assert_eq!(updated[0].record_id, applied[0].record_id);
    assert_eq!(live_records(&pool, product).await, 2);

    // Without an update key, a taken key value is a rejection.
    let taken = write(
        &repository,
        &scope,
        json!({"batch_key": "run:2", "rows": [{"key": "2", "values": [value("sku", "A-1")]}]}),
    )
    .await;
    assert_eq!(taken[0].status, Status::Rejected);

    // A row key cannot come back with other values.
    let reused = repository
        .for_interactive_run(EXTENSION, Uuid::new_v4(), &scope)
        .write_blueprint_records(
            &scope,
            serde_json::from_value(json!({
                "batch_key": "run:1", "update_key": "sku",
                "rows": [{"key": "2", "values": [value("sku", "A-1"), value("price", 99)]}]
            }))
            .unwrap(),
        )
        .await;
    assert!(reused.is_err());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn links_reach_only_records_the_initiator_can_read(pool: PgPool) {
    let repository = system(&pool);
    let categories = published_blueprint(&repository, CATEGORY).await;
    let product = published_blueprint(&repository, PRODUCT).await;
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let tools = record_id(&category(&owner, &base, "tools", "Tools").await);
    category(&owner, &base, "other", "tools").await;
    let garden = record_id(&category(&owner, &base, "garden", "Garden").await);

    let owner_scope = scope(product, owner_id());
    let resolve = |scope: InteractiveRunScope, matching: &'static str, texts: Value| {
        let repository = repository.clone();
        async move {
            let found = repository
                .resolve_blueprint_records(
                    &scope,
                    serde_json::from_value(
                        json!({"attribute_code": "category", "match": matching, "texts": texts}),
                    )
                    .unwrap(),
                )
                .await
                .unwrap();
            found
                .matches
                .into_iter()
                .map(|found| found.record_ids)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(
        resolve(owner_scope.clone(), "key", json!(["TOOLS", "missing"])).await,
        [vec![tools], vec![]]
    );
    let by_label = resolve(owner_scope.clone(), "label", json!(["Tools", "garden"])).await;
    assert_eq!(by_label[0].len(), 2, "both labels are named Tools");
    assert_eq!(by_label[1], [garden]);

    let shape = repository
        .blueprint_record_shape(&owner_scope)
        .await
        .unwrap();
    let shape = serde_json::to_value(shape).unwrap();
    assert_eq!(shape["unique_keys"][0]["code"], "sku");
    let attribute = |code: &str| {
        shape["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|attribute| attribute["code"] == code)
            .cloned()
            .unwrap()
    };
    assert_eq!(attribute("category")["matches"], json!(["key", "label"]));
    assert_eq!(attribute("size")["choices"][0]["code"], "s");
    assert_eq!(attribute("name")["contextual"], true);

    // Someone who reads one category finds and links only that one.
    let (reader, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(garden),
    )
    .await;
    let reader_scope = scope(product, reader);
    assert_eq!(
        resolve(reader_scope.clone(), "key", json!(["tools", "garden"])).await,
        [vec![], vec![garden]]
    );
    let row = |key: &str, target: Uuid| {
        json!({"key": key, "values": [value("sku", key)],
               "links": [{"attribute_code": "category", "record_ids": [target]}]})
    };
    // It cannot create records either.
    let refused = repository
        .for_interactive_run(EXTENSION, Uuid::new_v4(), &reader_scope)
        .write_blueprint_records(
            &reader_scope,
            serde_json::from_value(json!({"batch_key": "r:0", "rows": [row("1", garden)]}))
                .unwrap(),
        )
        .await;
    assert!(refused.is_err());

    let linked = write(
        &repository,
        &owner_scope,
        json!({"batch_key": "o:0", "rows": [row("1", tools), row("2", Uuid::new_v4())]}),
    )
    .await;
    assert_eq!(linked[0].status, Status::Applied, "{:?}", linked[0].error);
    assert_eq!(linked[1].status, Status::Rejected);
    let targets: Vec<Uuid> = sqlx::query_scalar(
        "SELECT relationship_target_record_id FROM attribute_values WHERE record_id = $1 AND relationship_target_record_id IS NOT NULL",
    )
    .bind(linked[0].record_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(targets, [tools]);
    assert_eq!(live_records(&pool, categories).await, 3);
    server.abort();
}

fn record_id(record: &Value) -> Uuid {
    record["id"]
        .as_str()
        .or_else(|| record["record"]["id"].as_str())
        .unwrap()
        .parse()
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_component_writes_through_the_interface_in_a_blueprint_run(pool: PgPool) {
    let repository = system(&pool);
    published_blueprint(&repository, CATEGORY).await;
    let placed = PRODUCT.replacen(
        "  table:\n    type: table\n",
        "  table:\n    type: table\n    extensions: [acme.records/import]\n",
        1,
    );
    let product = published_blueprint(&repository, &placed).await;
    let input = json!({"calls": [
        {"call": "describe"},
        {"call": "write", "request": {"update_key": "sku", "rows": [
            {"key": "2", "values": [value("sku", "W-1"), value("name", "Chair")]}
        ]}},
        // A batch key of another batch is refused.
        {"call": "write", "request": {"batch_key": "elsewhere", "rows": [
            {"key": "2", "values": [value("sku", "W-2")]}
        ]}}
    ]});
    let server_wasm = build_test_component(
        "attricat-interactive-test-component",
        "interactive-test.component.wasm",
    );
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1, "name": "Records", "version": "1.0.0",
        "description": "blueprint-records integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": EXTENSION, "host_api": "^1.9"},
        "permissions": PERMISSIONS,
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {"operations": [{
            "id": "records", "handler": "records", "request_schema": {"type": "object"},
            "interactive": {"version": 1, "scope": "blueprint"}
        }]},
        "ui": [{"id": "import", "version": 1, "kind": "action", "outlet": "explorer_action",
                "view": "table", "title": "Import",
                "invoke": {"operation": {"id": "records", "input": input}}}]
    }))
    .unwrap();
    let store = Arc::new(FakeObjectStore::available());
    let release = install_extension(
        &repository,
        store.clone(),
        EXTENSION,
        &tar_zst(&[("manifest.json", &manifest), ("server.wasm", &server_wasm)]),
        PERMISSIONS,
    )
    .await;
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let started = expect_status(
        authenticated_client()
            .post(format!("{base}/extensions/{EXTENSION}/import/operations"))
            .json(&json!({
                "release_id": release, "operation_id": "records", "input": input,
                "idempotency_key": "records-1",
                "selection": {"blueprint_id": product.0, "blueprint_version": product.1,
                              "context_id": null, "record_ids": []}
            }))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let run_id: Uuid = started["run_id"].as_str().unwrap().parse().unwrap();
    drain_extension_operations(&repository, store).await;

    let run = repository
        .interactive_extension_run(run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.status, InteractiveRunStatus::Completed, "{run:?}");
    let checkpoint: Value =
        sqlx::query_scalar("SELECT checkpoint FROM extension_operation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let answers = &checkpoint["answers"];
    assert_eq!(
        answers[0]["ok"]["blueprint_code"], "ci_product",
        "{answers}"
    );
    assert_eq!(answers[1]["ok"][0]["status"], "applied", "{answers}");
    assert!(answers[2]["error"].is_string(), "{answers}");
    assert_eq!(live_records(&pool, product).await, 1);
    server.abort();
}

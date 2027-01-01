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

use crate::support;
use support::*;

const EXTENSION: &str = "acme.records";
const PERMISSIONS: &[&str] = &[
    "attricat.read",
    "attricat.write",
    "client.explorer_action",
    "client.operations.start",
];

pub(crate) const CATEGORY: &str = r#"
format_version: 1
code: ci_category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - {field: code}
      - {field: title}
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    name: Code
    value_type: string
  - code: title
    name: Title
    value_type: string
"#;

pub(crate) const PRODUCT: &str = r#"
format_version: 1
code: ci_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: sku}
      - {field: name}
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    name: SKU
    value_type: string
    context_editable: default
  - code: name
    name: Product name
    value_type: string
    value_schema: '{"type":"string","maxLength":40}'
  - code: price
    name: Price
    value_type: number
    context_editable: default
  - code: active
    name: Active
    value_type: boolean
    context_editable: default
  - code: released
    name: Released
    value_type: date
    context_editable: default
  - code: size
    name: Size
    value_type: string
    context_editable: default
    value_schema: '{"type":"string","enum":["s","l"],"x-attricat-enum-labels":{"s":"Small","l":"Large"}}'
  - code: notes
    name: Notes
    value_type: string
    context_editable: default
  - code: category
    name: Category
    value_type: relationship
    target_blueprint: ci_category
    cardinality: one
    context_editable: default
  - code: related
    name: Related categories
    value_type: relationship
    target_blueprint: ci_category
    cardinality: many
    context_editable: default
"#;

pub(crate) async fn category(client: &Client, base: &str, code: &str, title: &str) -> Value {
    create_record_with(
        client,
        base,
        "ci_category",
        json!([scalar("code", code), scalar("title", title)]),
    )
    .await
}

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

async fn count(pool: &PgPool, query: &'static str) -> i64 {
    sqlx::query_scalar(query).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_refused_row_leaves_no_audit_events_or_usage(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    let repository = system(&pool);
    published_blueprint(&repository, CATEGORY).await;
    let product = published_blueprint(&repository, PRODUCT).await;
    let scope = scope(product, owner_id());
    let named = |key: &str, sku: &str, name: &str| json!({"key": key, "values": [value("sku", sku), value("name", name)]});
    write(
        &repository,
        &scope,
        json!({"batch_key": "run:0", "rows": [named("2", "A-1", "Old name")]}),
    )
    .await;
    // Room for exactly the two new rows: a refused row still counted would
    // refuse the last one.
    repository
        .set_usage_limits(api::repository::UsageLimits {
            records: Some(3),
            file_bytes: None,
        })
        .await
        .unwrap();
    let created = "SELECT count(*) FROM domain_events WHERE event_type = 'record.created.v1'";
    let audited = "SELECT count(DISTINCT c.record_id) FROM audit_event_changes c JOIN audit_events e ON e.id = c.audit_event_id WHERE e.action = 'attricat.extensions.operations.write'";
    let before = (count(&pool, created).await, count(&pool, audited).await);

    // The second row creates a second A-1, which its unique key refuses only
    // once its values are written.
    let outcomes = write(
        &repository,
        &scope,
        json!({"batch_key": "run:1", "rows": [
            named("2", "B-2", "Second"), named("3", "A-1", "Again"), named("4", "C-3", "Third"),
        ]}),
    )
    .await;
    let statuses: Vec<Status> = outcomes.iter().map(|row| row.status.clone()).collect();
    assert_eq!(
        statuses,
        [Status::Applied, Status::Rejected, Status::Applied]
    );
    assert_eq!(
        outcomes[1].error.as_ref().unwrap().code,
        "unique_key_conflict"
    );
    assert_eq!(count(&pool, created).await - before.0, 2);
    assert_eq!(count(&pool, audited).await - before.1, 2);
    assert_eq!(repository.workspace_usage().await.unwrap().records.used, 3);

    // Past the limit, rows still update records but create none.
    let outcomes = write(
        &repository,
        &scope,
        json!({"batch_key": "run:2", "update_key": "sku", "rows": [
            named("2", "A-1", "New name"), named("3", "D-4", "Fresh"),
        ]}),
    )
    .await;
    assert_eq!(outcomes[0].effect, Some(BlueprintRecordEffect::Update));
    assert_eq!(outcomes[0].status, Status::Applied);
    assert_eq!(
        outcomes[1].error.as_ref().unwrap().code,
        "record_limit_reached"
    );
    assert_eq!(live_records(&pool, product).await, 3);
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
        .blueprint_record_shape(&owner_scope, Uuid::new_v4())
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

/// An extension whose one toolbar action makes `input`'s calls in a run of
/// `scope`.
fn records_archive(scope: &str, input: &Value) -> Vec<u8> {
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
            "interactive": {"version": 1, "scope": scope}
        }]},
        "ui": [{"id": "import", "version": 1, "kind": "action", "outlet": "explorer_action",
                "view": "table", "title": "Import", "placement": "every_blueprint",
                "invoke": {"operation": {"id": "records", "input": input}}}]
    }))
    .unwrap();
    tar_zst(&[("manifest.json", &manifest), ("server.wasm", &server_wasm)])
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_component_reads_what_a_search_found(pool: PgPool) {
    let repository = system(&pool);
    published_blueprint(&repository, CATEGORY).await;
    // No view lists the action: its manifest places it on every blueprint.
    let product = published_blueprint(&repository, PRODUCT).await;
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let tools = record_id(&category(&owner, &base, "tools", "Tools").await);
    let rows: Vec<Value> = ["C-3", "C-1", "C-2", "X-9"]
        .iter()
        .map(|sku| {
            json!({"key": sku, "values": [value("sku", *sku), value("name", "=Lamp"), value("price", 12.5)],
                   "links": [{"attribute_code": "category", "record_ids": [tools]}]})
        })
        .collect();
    let written = write(
        &repository,
        &scope(product, owner_id()),
        json!({"batch_key": "seed", "rows": rows}),
    )
    .await;
    assert!(written.iter().all(|row| row.status == Status::Applied));

    let input = json!({"calls": [
        {"call": "describe"},
        {"call": "page", "request": {"cursor": "", "limit": 2}},
        {"call": "page", "request": {"cursor": "2", "limit": 2}},
        {"call": "write", "request": {"rows": [{"key": "1", "values": []}]}}
    ]});
    let store = Arc::new(FakeObjectStore::available());
    let release = install_extension(
        &repository,
        store.clone(),
        EXTENSION,
        &records_archive("search", &input),
        PERMISSIONS,
    )
    .await;
    // Someone who may read two of the three records found, and no category.
    let (reader, membership) = add_workspace_user(&pool).await;
    for index in [0, 1] {
        let record = written[index].record_id.unwrap();
        grant_role(
            &pool,
            membership,
            VIEWER_ROLE_ID,
            GrantScope::Record(record),
        )
        .await;
    }
    let body = |key: &str, search: Value| {
        json!({
            "release_id": release, "operation_id": "records", "input": input,
            "idempotency_key": key,
            "selection": {"blueprint_id": product.0, "blueprint_version": product.1,
                          "context_id": null, "record_ids": [], "search": search}
        })
    };
    let search = json!({
        "blueprint": {"code": "ci_product"}, "query": "C-",
        "sort": {"field": "sku", "direction": "asc"}
    });
    let url = format!("{base}/extensions/{EXTENSION}/import/operations");
    let run_as = |client: Client, key: &'static str| {
        let (url, body) = (url.clone(), body(key, search.clone()));
        let (pool, repository, store) = (pool.clone(), repository.clone(), store.clone());
        async move {
            let started = expect_status(
                client.post(url).json(&body).send().await.unwrap(),
                StatusCode::ACCEPTED,
            )
            .await;
            let run_id: Uuid = started["run_id"].as_str().unwrap().parse().unwrap();
            drain_extension_operations(&repository, store).await;
            let checkpoint: Value =
                sqlx::query_scalar("SELECT checkpoint FROM extension_operation_runs WHERE id = $1")
                    .bind(run_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            (run_id, checkpoint["answers"].clone())
        }
    };

    let (_, answers) = run_as(owner.clone(), "all").await;
    assert_eq!(answers[0]["ok"]["record_count"], 3, "{answers}");
    let skus = |page: &Value| -> Vec<String> {
        page["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|record| {
                record["values"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|value| value["attribute_code"] == "sku")
                    .unwrap()["value"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    };
    assert_eq!(skus(&answers[1]["ok"]), ["C-1", "C-2"]);
    assert_eq!(answers[1]["ok"]["next_cursor"], "2");
    assert_eq!(skus(&answers[2]["ok"]), ["C-3"]);
    assert_eq!(answers[2]["ok"]["next_cursor"], Value::Null);
    let first = &answers[1]["ok"]["records"][0];
    assert_eq!(first["links"][0]["names"], json!(["tools"]), "{first}");
    assert!(answers[3]["error"].is_string(), "a search run cannot write");

    // The reader's run holds only what they can read, without hidden names.
    let (run_id, answers) = run_as(client_for(reader), "readable").await;
    assert_eq!(answers[0]["ok"]["record_count"], 2, "{answers}");
    assert_eq!(skus(&answers[1]["ok"]), ["C-1", "C-3"]);
    assert_eq!(
        answers[1]["ok"]["records"][0]["links"][0]["names"],
        json!([])
    );
    // Losing one of the records later does not take the finished run away.
    sqlx::query("UPDATE records SET deleted_at = now() WHERE id = $1")
        .bind(written[0].record_id)
        .execute(&pool)
        .await
        .unwrap();
    let detail = client_for(reader)
        .get(format!("{base}/extension-runs/{run_id}?scope=own"))
        .send()
        .await
        .unwrap();
    assert_eq!(detail.status(), StatusCode::OK);

    // The runtime offers it for the blueprint, and says what it runs on.
    let runtime: Value = owner
        .get(format!(
            "{base}/extensions/runtime?blueprint_id={}&blueprint_version={}",
            product.0, product.1
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(runtime["items"][0]["id"], "import", "{runtime}");
    assert_eq!(runtime["items"][0]["operation_scope"], "search");

    // A search operation needs a search.
    let refused = owner
        .post(&url)
        .json(&body("none", Value::Null))
        .send()
        .await
        .unwrap();
    assert!(refused.status().is_client_error());
    server.abort();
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
    let store = Arc::new(FakeObjectStore::available());
    let release = install_extension(
        &repository,
        store.clone(),
        EXTENSION,
        &records_archive("blueprint", &input),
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

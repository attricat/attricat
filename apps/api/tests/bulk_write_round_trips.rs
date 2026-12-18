//! Database round trips of bulk record writes: record batches and CSV
//! imports. A batch loads what its operations share once, so its cost per
//! record stays bounded however many records it writes.
//!
//! Counts come from the SQL timing layer (one per completed statement,
//! including `BEGIN`, `COMMIT` and savepoints), in a round-trip scope around
//! the calls `POST /v1/records/batch` and the import worker make. Run with
//! `--nocapture` to see them.

use std::time::Duration;

use api::{
    attricat_service::AttricatMutationService,
    model::RecordBatchRequest,
    record_import_worker::RecordImportTaskHandler,
    repository::{AttricatRepository, AuditContext, WorkspaceGenerations},
    round_trips,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskOutcome},
    telemetry::{LogFormat, init_tracing},
};

use crate::support;
use support::*;

const CATEGORY: &str = r#"
format_version: 1
code: bw_category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: parent
    value_type: relationship
    target_blueprint: bw_category
    tree: true
    context_editable: default
"#;

const ITEM: &str = r#"
format_version: 1
code: bw_item
name: Item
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
      - {field: category.name}
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    name: SKU
    value_type: string
    context_editable: default
  - code: name
    name: Name
    value_type: string
  - code: description
    name: Description
    value_type: string
  - code: brand
    name: Brand
    value_type: string
  - code: price
    name: Price
    value_type: number
  - code: category
    value_type: relationship
    target_blueprint: bw_category
    cardinality: one
  - code: on_hand
    value_type: number
    balance: {min: 0}
"#;

const RECEIPT: &str = r#"
format_version: 1
code: bw_receipt
name: Goods receipt
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: lines
    value_type: owned_records
    blueprint: bw_receipt_line
    back_link: receipt
"#;

const LINE: &str = r#"
format_version: 1
code: bw_receipt_line
name: Goods receipt line
kind: record
record_schema: '{"type": "object", "required": ["receipt"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
attributes:
  - code: receipt
    value_type: relationship
    target_blueprint: bw_receipt
    cardinality: one
    context_editable: default
  - code: sku
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: item
    value_type: relationship
    target_blueprint: bw_item
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target:
      relationship: item
      blueprint: bw_item
      balance: on_hand
      key: sku
      values: {sku: sku}
"#;

/// A plain blueprint a CSV import fills.
const PLAIN: &str = r#"
format_version: 1
code: bw_plain
name: Plain
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    name: Code
    value_type: string
  - code: name
    name: Name
    value_type: string
  - code: price
    name: Price
    value_type: number
"#;

const WORKFLOW: &str = r#"format_version: 1
code: bw_tag_new_items
name: Tag new items
triggers:
  - event_type: record.created.v1
    blueprints: [bw_item]
actions:
  - type: system_tags_add
    tags: [bw-new]
"#;

const BATCH: usize = 50;
const LINES_PER_RECEIPT: usize = 4;

/// The most round trips a record may cost in a 50-operation batch of each
/// kind. A batch that rereads per-record metadata costs far more.
/// Before batches shared their reads these were about 45, 31, 79 and 37.
/// A receipt line's movement also updates its own item, so a line costs
/// two record writes.
const MAX_ITEM_CREATE_ROUND_TRIPS: f64 = 11.0;
const MAX_ITEM_UPDATE_ROUND_TRIPS: f64 = 13.0;
const MAX_RECEIPT_ROUND_TRIPS: f64 = 34.0;
const MAX_IMPORT_ROUND_TRIPS: f64 = 11.0;

/// The owner writing with a personal API token, as the load test does.
struct Writer {
    pool: PgPool,
    repository: AttricatRepository,
    user_id: Uuid,
    token_id: Uuid,
}

impl Writer {
    /// Authorizes and applies a batch as `POST /v1/records/batch` does, and
    /// returns its operations and statement count.
    async fn batch(&self, operations: Vec<Value>) -> (Vec<Value>, u64) {
        // A request's authentication reads the workspace's generations,
        // which generation-keyed caches use.
        let generations: WorkspaceGenerations = sqlx::query_as(
            "SELECT attricat_generation, contexts_generation, extensions_generation, access_generation FROM workspaces WHERE id = $1",
        )
        .bind(bootstrap_workspace_id())
        .fetch_one(&self.pool)
        .await
        .unwrap();
        let repository = self.repository.clone().with_generations(Some(generations));
        // Marks the batch's statements in a `BULK_WRITE_LOG` trace.
        tracing::info!(target: "bulk_write_round_trips", "=== BATCH START");
        let request: RecordBatchRequest =
            serde_json::from_value(json!({ "operations": operations })).unwrap();
        let (response, statements) = round_trips::measure("test:record_batch", async {
            assert!(
                repository
                    .is_authorized_for_record_batch(
                        self.user_id,
                        bootstrap_workspace_id(),
                        Some(self.token_id),
                        &request,
                    )
                    .await
                    .unwrap()
            );
            let response = AttricatMutationService::new(&repository)
                .apply_record_batch(request, Some(self.user_id))
                .await
                .unwrap();
            (response, round_trips::current_round_trips().unwrap())
        })
        .await;
        tracing::info!(target: "bulk_write_round_trips", "=== BATCH END");
        let response = serde_json::to_value(response).unwrap();
        (
            response["operations"].as_array().unwrap().clone(),
            statements,
        )
    }
}

fn create(blueprint: &str, values: Vec<Value>) -> Value {
    json!({ "op": "create", "blueprint": { "code": blueprint }, "values": values })
}

fn link(code: &str, id: &Value) -> Value {
    json!({ "kind": "relationship", "attribute_code": code, "target_record_id": id })
}

fn item(index: usize, category: &Value) -> Value {
    let mut values = vec![
        scalar("sku", format!("SKU-{index:07}")),
        scalar("name", format!("Item {index}")),
        scalar("brand", "Northwind"),
        scalar("price", index as f64 / 4.0),
        link("category", category),
    ];
    if !index.is_multiple_of(10) {
        values.push(scalar("description", format!("Item {index} for loading")));
    }
    create("bw_item", values)
}

async fn writer(client: &Client, base_url: &str, pool: &PgPool) -> Writer {
    let permissions: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT permission_code FROM role_permissions WHERE role_id = $1 ORDER BY 1",
    )
    .bind(OWNER_ROLE_ID)
    .fetch_all(pool)
    .await
    .unwrap();
    let token = expect_status(
        client
            .post(format!("{base_url}/personal-access-tokens"))
            .json(&json!({ "label": "bulk writes", "permissions": permissions }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let user_id: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let token_id: Uuid = token["id"].as_str().unwrap().parse().unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .with_authorization_actor(api::repository::AuthorizationActor {
            user_id,
            token_id: Some(token_id),
        })
        .with_audit_context(AuditContext {
            actor_user_id: Some(user_id),
            actor_token_id: Some(token_id),
            request_id: Uuid::new_v4(),
            correlation_id: Uuid::new_v4(),
            action: "attricat.record.batch".to_owned(),
            authorization_scope: json!({ "permission": "records.write" }),
            target: json!({ "type": "record_batch" }),
            metadata: json!({}),
            agent: None,
        });
    Writer {
        pool: pool.clone(),
        repository,
        user_id,
        token_id,
    }
}

async fn enable_workflow(client: &Client, base_url: &str) {
    let workflow = expect_status(
        client
            .post(format!("{base_url}/workflows"))
            .json(&json!({ "definition": WORKFLOW }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let id = workflow["id"].as_str().unwrap();
    for step in ["publish", "enable"] {
        client
            .post(format!("{base_url}/workflows/{id}/versions/1/{step}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
}

/// Runs queued import tasks as the worker would, and returns the
/// statements they issued.
async fn run_import_tasks(pool: &PgPool) -> u64 {
    let repository = AttricatRepository::system(pool.clone());
    let handler = RecordImportTaskHandler::new(repository.clone());
    let mut statements = 0;
    while let Some(task) = repository
        .claim_task_for_kinds(
            "bulk-write-round-trips",
            Duration::from_secs(30),
            &[TaskKind::RecordImportV1],
        )
        .await
        .unwrap()
    {
        let (outcome, count) = round_trips::measure("test:record_import", async {
            let outcome = handler.handle(task.clone()).await.unwrap();
            (outcome, round_trips::current_round_trips().unwrap())
        })
        .await;
        assert!(matches!(outcome, TaskOutcome::Complete));
        statements += count;
        repository
            .complete_task(task.id, &task.lease_owner, task.lease_token)
            .await
            .unwrap();
    }
    statements
}

/// Uploads, previews and imports `csv`, and returns the statements the
/// import phase issued.
async fn import(client: &Client, base_url: &str, pool: &PgPool, csv: String) -> u64 {
    let upload = expect_status(
        client
            .post(format!("{base_url}/v1/record-imports"))
            .query(&[("blueprint", "bw_plain"), ("file_name", "plain.csv")])
            .body(csv)
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let id = upload["id"].as_str().unwrap();
    expect_status(
        client
            .post(format!("{base_url}/v1/record-imports/{id}/preview"))
            .json(&json!({ "mapping": upload["suggested_mapping"] }))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    run_import_tasks(pool).await;
    expect_status(
        client
            .post(format!("{base_url}/v1/record-imports/{id}/start"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let statements = run_import_tasks(pool).await;
    let done = get_json(client, format!("{base_url}/v1/record-imports/{id}")).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["created_count"], BATCH, "{done}");
    statements
}

fn plain_csv(first: usize) -> String {
    let mut csv = "Code,Name,Price\n".to_owned();
    for index in first..first + BATCH {
        csv.push_str(&format!("P-{index},Plain {index},{}\n", index as f64 / 2.0));
    }
    csv
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn bulk_writes_cost_a_bounded_number_of_round_trips_per_record(pool: PgPool) {
    // Statement counts come from the SQL timing layer. Logs stay off unless
    // `BULK_WRITE_LOG` asks for them
    // (`sqlx::query=debug,bulk_write_round_trips=info` lists every statement
    // between batch markers). Another test may have installed the layer
    // already.
    let filter = std::env::var("BULK_WRITE_LOG").unwrap_or_else(|_| "off".to_owned());
    let _ = init_tracing(
        "bulk-write-round-trips",
        Some(&filter),
        LogFormat::Text,
        None,
    );
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    for definition in [CATEGORY, ITEM, RECEIPT, LINE, PLAIN] {
        create_blueprint(&owner, &base_url, definition).await;
    }
    enable_workflow(&owner, &base_url).await;
    let writer = writer(&owner, &base_url, &pool).await;
    let (categories, _) = writer
        .batch(vec![create("bw_category", vec![scalar("name", "Tools")])])
        .await;
    let category = &categories[0]["record"]["id"];

    // The first batch warms caches; the second is measured.
    let mut item_ids = Vec::new();
    let mut create_round_trips = 0.0;
    for round in 0..2 {
        let operations = (0..BATCH)
            .map(|index| item(round * BATCH + index, category))
            .collect();
        let (created, queries) = writer.batch(operations).await;
        item_ids.extend(
            created
                .iter()
                .map(|operation| operation["record"]["id"].clone()),
        );
        create_round_trips = queries as f64 / BATCH as f64;
    }

    let updates = item_ids[..BATCH]
        .iter()
        .enumerate()
        .map(|(index, id)| {
            json!({
                "op": "update",
                "record_id": id,
                "values": [scalar("price", index as f64 + 0.5), scalar("brand", "Contoso")],
            })
        })
        .collect();
    let (_, queries) = writer.batch(updates).await;
    let update_round_trips = queries as f64 / BATCH as f64;

    // Receipts with owned lines, each line posting a movement to its item.
    let receipts = BATCH / (1 + LINES_PER_RECEIPT);
    let mut operations = Vec::new();
    for receipt in 0..receipts {
        let receipt_id = Uuid::new_v4();
        operations.push(json!({
            "op": "create",
            "record_id": receipt_id,
            "blueprint": { "code": "bw_receipt" },
            "values": [scalar("number", format!("GR-{receipt}"))],
        }));
        for line in 0..LINES_PER_RECEIPT {
            let sku = format!("SKU-{:07}", receipt * LINES_PER_RECEIPT + line);
            operations.push(create(
                "bw_receipt_line",
                vec![
                    link("receipt", &json!(receipt_id)),
                    scalar("sku", sku),
                    scalar("quantity", 3),
                ],
            ));
        }
    }
    let (_, queries) = writer.batch(operations).await;
    let receipt_round_trips = queries as f64 / BATCH as f64;
    let first = get_json(
        &owner,
        format!("{base_url}/v1/records/{}", item_ids[0].as_str().unwrap()),
    )
    .await;
    let on_hand = first["values"]
        .as_array()
        .unwrap()
        .iter()
        .find(|value| value["attribute_code"] == "on_hand")
        .map(|value| value["value"].as_f64().unwrap());
    assert_eq!(on_hand, Some(3.0), "{first}");

    import(&owner, &base_url, &pool, plain_csv(0)).await;
    let import_round_trips =
        import(&owner, &base_url, &pool, plain_csv(BATCH)).await as f64 / BATCH as f64;

    println!(
        "round trips per record in a {BATCH}-record batch: item create {create_round_trips:.1}, item update {update_round_trips:.1}, receipt with lines {receipt_round_trips:.1}, CSV import {import_round_trips:.1}"
    );
    assert!(
        create_round_trips <= MAX_ITEM_CREATE_ROUND_TRIPS,
        "item create: {create_round_trips:.1} round trips per record"
    );
    assert!(
        update_round_trips <= MAX_ITEM_UPDATE_ROUND_TRIPS,
        "item update: {update_round_trips:.1} round trips per record"
    );
    assert!(
        receipt_round_trips <= MAX_RECEIPT_ROUND_TRIPS,
        "receipt: {receipt_round_trips:.1} round trips per record"
    );
    assert!(
        import_round_trips <= MAX_IMPORT_ROUND_TRIPS,
        "CSV import: {import_round_trips:.1} round trips per record"
    );
    server.abort();
}

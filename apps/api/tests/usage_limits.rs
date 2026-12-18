//! Workspace usage: which records and files count, the operator's limits,
//! warnings at 80% and 100%, the grace period, and the block on creating
//! records and uploading files that applies on every creation path while
//! edits, reads and deletes keep working.
use crate::support;
use crate::workspace_isolation::{client as workspace_client, second_workspace};

use std::{io::Cursor, sync::Arc, time::Duration};

use api::{
    agent_tools::{execute_mutation, tool_error_payload},
    file_worker::{FileWorker, WorkerConfig},
    http::{AppState, OperatorToken},
    model::NewAttributeValue,
    repository::{
        AttricatRepository, ExtensionAttricatBatch, ExtensionAttricatIntent,
        ExtensionAttricatIntentStatus, UsageLimits,
    },
    storage::FakeObjectStore,
};
use image::{DynamicImage, ImageFormat, Rgba};
use reqwest::multipart::{Form, Part};
use support::*;

const OPERATOR_SECRET: &str = "usage-operator-token-with-enough-bytes";
const RECORD_LIMIT_REACHED: &str = "record_limit_reached";
const FILE_STORAGE_LIMIT_REACHED: &str = "file_storage_limit_reached";
const USAGE_NOTIFICATION: &str = "workspace.usage_limit";

/// A plain record, an order that owns its lines, a receipt line that posts
/// stock movements, and the stock item those movements create.
const ITEM: &str = r#"format_version: 1
code: usage_item
name: Item
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: external_id
    value_type: string
  - code: photo
    value_type: file
    cardinality: one
"#;

const ORDER: &str = r#"format_version: 1
code: usage_order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: lines
    value_type: owned_records
    blueprint: usage_line
    back_link: order
"#;

const LINE: &str = r#"format_version: 1
code: usage_line
name: Order line
kind: record
record_schema: '{"type":"object","required":["order"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: usage_order
    cardinality: one
    context_editable: default
  - code: note
    value_type: string
"#;

const STOCK_ITEM: &str = r#"format_version: 1
code: usage_stock
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
unique_keys:
  - code: item
    attributes: [item]
attributes:
  - code: item
    value_type: string
  - code: quantity
    value_type: number
    balance: {}
"#;

const RECEIPT: &str = r#"format_version: 1
code: usage_receipt
name: Receipt line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
movements:
  - code: receive
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: usage_stock
      balance: quantity
      key: item
      values: {item: item}
      create_missing: true
    apply_on: [{attribute: status, to: posted}]
attributes:
  - code: item
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: status
    value_type: string
    default_value: draft
    value_schema: '{"type":"string","enum":["draft","posted"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"posted","label":"Posted"}]}}'
  - code: stock_item
    value_type: relationship
    target_blueprint: usage_stock
    cardinality: one
"#;

fn with_operator_token(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

fn repository(pool: &PgPool) -> AttricatRepository {
    AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id())
}

/// Publishes the catalog and returns the item blueprint.
async fn publish_catalog(client: &Client, base_url: &str) -> Value {
    let item = expect_success(publish_response(client, base_url, ITEM).await).await;
    for definition in [LINE, ORDER, STOCK_ITEM, RECEIPT] {
        expect_success(publish_response(client, base_url, definition).await).await;
    }
    item
}

async fn usage(client: &Client, base_url: &str) -> Value {
    get_json(client, format!("{base_url}/workspace/usage")).await
}

async fn records_used(client: &Client, base_url: &str) -> i64 {
    usage(client, base_url).await["records"]["used"]
        .as_i64()
        .unwrap()
}

async fn item(client: &Client, base_url: &str, title: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "usage_item",
        json!([scalar("title", title)]),
    )
    .await
}

async fn set_limits(pool: &PgPool, records: Option<i64>, file_bytes: Option<i64>) {
    repository(pool)
        .set_usage_limits(UsageLimits {
            records,
            file_bytes,
        })
        .await
        .unwrap();
}

/// Whatever the maintenance worker would do now.
async fn refresh(pool: &PgPool) {
    repository(pool).refresh_usage().await.unwrap();
}

/// The `percent` of every usage warning `user` received, oldest first.
async fn warnings(pool: &PgPool, user: Uuid) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT data FROM user_notifications WHERE kind = $1 AND recipient_user_id = $2 ORDER BY created_at, data->>'percent'",
    )
    .bind(USAGE_NOTIFICATION)
    .bind(user)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Posts a draft receipt, which creates the stock item it moves.
async fn post_receipt(client: &Client, base_url: &str, receipt: &Value) {
    let id = receipt["id"].as_str().unwrap();
    let form = get_json(client, format!("{base_url}/v1/records/{id}")).await;
    expect_success(
        client
            .put(format!("{base_url}/v1/records/{id}"))
            .json(&json!({
                "expected_updated_at": form["record"]["updated_at"],
                "values": [scalar("status", "posted")],
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
}

fn owner() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

fn extension_create(blueprint: &Value, key: &str) -> ExtensionAttricatBatch {
    ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Create {
            intent_key: "item".into(),
            blueprint_id: blueprint["blueprint"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
            blueprint_version: blueprint["blueprint"]["version"].as_i64().unwrap(),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: None,
                attribute_code: Some("title".into()),
                context_id: None,
                value: json!(key),
            }],
            system_tags: vec![],
            system_metadata: json!({}),
        }],
    }
}

fn extension_import(blueprint: &Value, external_id: Uuid, key: &str) -> ExtensionAttricatBatch {
    ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item".into(),
            blueprint_id: blueprint["blueprint"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
            blueprint_version: blueprint["blueprint"]["version"].as_i64().unwrap(),
            lookup_attribute_id: external_id,
            lookup_value: key.into(),
            relationships: vec![],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: Some(external_id),
                attribute_code: None,
                context_id: None,
                value: json!(key),
            }],
        }],
    }
}

fn attribute_id(blueprint: &Value, code: &str) -> Uuid {
    blueprint["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|attribute| attribute["code"] == code)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn counts_catalog_records_but_not_owned_lines_movements_or_deleted_records(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    let fresh = usage(&client, &base_url).await;
    assert_eq!(fresh["records"]["used"], 0);
    assert_eq!(fresh["records"]["limit"], Value::Null);
    assert_eq!(fresh["records"]["state"], "ok");

    let kept = item(&client, &base_url, "Kept").await;
    let removed = item(&client, &base_url, "Removed").await;
    let order = create_record_with(
        &client,
        &base_url,
        "usage_order",
        json!([scalar("title", "Order")]),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "usage_line",
        json!([relationship("order", &order), scalar("note", "Line")]),
    )
    .await;
    let receipt = create_record_with(
        &client,
        &base_url,
        "usage_receipt",
        json!([scalar("item", "bolt"), scalar("quantity", 5)]),
    )
    .await;
    assert_eq!(records_used(&client, &base_url).await, 3);

    // Posting the receipt creates the stock item it moves, which counts.
    post_receipt(&client, &base_url, &receipt).await;
    assert_eq!(records_used(&client, &base_url).await, 4);

    expect_success(
        client
            .delete(format!(
                "{base_url}/records/{}",
                removed["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(records_used(&client, &base_url).await, 3);

    // A recount from the data agrees with the running count.
    repository(&pool).reconcile_usage().await.unwrap();
    let reconciled = usage(&client, &base_url).await;
    assert_eq!(reconciled["records"]["used"], 3);
    assert!(reconciled["reconciled_at"].is_string());
    let counted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM records r JOIN blueprints b ON b.id = r.blueprint_id AND b.version = r.blueprint_version WHERE r.workspace_id = $1 AND r.deleted_at IS NULL AND b.code IN ('usage_item', 'usage_order', 'usage_stock')",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counted, 3);
    assert!(kept["id"].is_string());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn usage_is_for_workspace_managers_and_shows_only_their_workspace(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    item(&client, &base_url, "Own").await;
    let other = second_workspace(&pool).await;
    assert_eq!(records_used(&client, &base_url).await, 1);
    assert_eq!(records_used(&workspace_client(other), &base_url).await, 0);

    let editor = member_with_role(&pool, EDITOR_ROLE_ID).await;
    expect_error(
        client_for(editor)
            .get(format!("{base_url}/workspace/usage"))
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operator_sets_limits_and_reads_usage_for_invoicing(pool: PgPool) {
    let (base_url, server) =
        start_configured_trusted_server(pool.clone(), with_operator_token).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    item(&client, &base_url, "One").await;
    let workspace = bootstrap_workspace_id();
    let limits_url = format!("{base_url}/operator/workspaces/{workspace}/usage-limits");
    let operator = Client::new();

    let updated = expect_success(
        operator
            .put(&limits_url)
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({"record_limit": 1000, "file_bytes_limit": 1_000_000}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(updated["usage"]["records"]["used"], 1);
    assert_eq!(updated["usage"]["records"]["limit"], 1000);
    assert_eq!(updated["usage"]["records"]["allowed"], 1100);
    assert_eq!(updated["usage"]["files"]["limit"], 1_000_000);

    let listed = expect_success(
        operator
            .get(format!("{base_url}/operator/workspaces"))
            .bearer_auth(OPERATOR_SECRET)
            .send()
            .await
            .unwrap(),
    )
    .await;
    let listed = listed
        .as_array()
        .or_else(|| listed["workspaces"].as_array())
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == workspace.to_string())
        .unwrap()
        .clone();
    assert_eq!(listed["usage"]["records"]["limit"], 1000);
    let read = expect_success(
        operator
            .get(format!("{base_url}/operator/workspaces/{workspace}"))
            .bearer_auth(OPERATOR_SECRET)
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(read["usage"]["records"]["used"], 1);

    // Repeating the same limits changes nothing and audits nothing.
    let audited = || async {
        count(
            &pool,
            "SELECT count(*) FROM audit_events WHERE action = 'workspace.usage_limits.update'",
        )
        .await
    };
    assert_eq!(audited().await, 1);
    expect_success(
        operator
            .put(&limits_url)
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({"record_limit": 1000, "file_bytes_limit": 1_000_000}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(audited().await, 1);

    expect_error(
        operator
            .put(&limits_url)
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({"record_limit": -1}))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    expect_status(
        operator
            .put(&limits_url)
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({"seat_limit": 3}))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    // A member, even the owner, cannot set limits.
    expect_status(
        client
            .put(&limits_url)
            .json(&json!({"record_limit": null}))
            .send()
            .await
            .unwrap(),
        StatusCode::UNAUTHORIZED,
    )
    .await;

    // Leaving a limit out removes it.
    let cleared = expect_success(
        operator
            .put(&limits_url)
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(cleared["usage"]["records"]["limit"], Value::Null);
    assert_eq!(cleared["usage"]["files"]["limit"], Value::Null);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn owners_and_admins_are_warned_once_at_eighty_and_one_hundred_percent(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    let admin = member_with_role(&pool, ADMIN_ROLE_ID).await;
    let editor = member_with_role(&pool, EDITOR_ROLE_ID).await;
    set_limits(&pool, Some(10), None).await;

    for index in 0..7 {
        item(&client, &base_url, &format!("Item {index}")).await;
    }
    refresh(&pool).await;
    assert!(warnings(&pool, owner()).await.is_empty());

    item(&client, &base_url, "Eighth").await;
    refresh(&pool).await;
    refresh(&pool).await;
    let warned = warnings(&pool, owner()).await;
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(
        warned[0],
        json!({"meter": "records", "percent": 80, "used": 8, "limit": 10})
    );
    assert_eq!(warnings(&pool, admin).await.len(), 1);
    assert!(warnings(&pool, editor).await.is_empty());
    assert_eq!(
        usage(&client, &base_url).await["records"]["state"],
        "warning"
    );

    for index in 0..2 {
        item(&client, &base_url, &format!("Full {index}")).await;
    }
    refresh(&pool).await;
    let warned = warnings(&pool, owner()).await;
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert_eq!(warned[1]["percent"], 100);
    assert!(warnings(&pool, editor).await.is_empty());

    // The notification is shown in the inbox.
    let inbox = get_json(&client, format!("{base_url}/notifications")).await;
    assert!(inbox.to_string().contains(USAGE_NOTIFICATION), "{inbox}");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn grace_allows_ten_percent_over_for_thirty_days_then_blocks_new_records(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    set_limits(&pool, Some(10), None).await;
    let mut items = Vec::new();
    for index in 0..10 {
        items.push(item(&client, &base_url, &format!("Item {index}")).await);
    }
    refresh(&pool).await;
    let full = usage(&client, &base_url).await;
    assert_eq!(full["records"]["state"], "warning");
    assert_eq!(full["records"]["exceeded_at"], Value::Null);

    // One more record is within the 10% grace allowance and starts the clock.
    items.push(item(&client, &base_url, "Over").await);
    refresh(&pool).await;
    let over = usage(&client, &base_url).await;
    assert_eq!(over["records"]["used"], 11);
    assert_eq!(over["records"]["allowed"], 11);
    assert_eq!(over["records"]["state"], "blocked");
    assert!(over["records"]["exceeded_at"].is_string());
    assert!(over["records"]["grace_ends_at"].is_string());
    let refused = expect_error(
        post_record(&client, &base_url, "usage_item", json!([])).await,
        StatusCode::CONFLICT,
        RECORD_LIMIT_REACHED,
    )
    .await;
    assert_eq!(refused["error"]["details"]["used"], 11);
    assert_eq!(refused["error"]["details"]["limit"], 10);
    assert_eq!(refused["error"]["details"]["allowed"], 11);
    assert!(refused["error"]["details"]["grace_ends_at"].is_string());

    // Deleting makes room again during the grace period.
    let deleted = items.pop().unwrap();
    expect_success(
        client
            .delete(format!(
                "{base_url}/records/{}",
                deleted["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        usage(&client, &base_url).await["records"]["state"],
        "warning"
    );
    items.push(item(&client, &base_url, "Again").await);
    assert_eq!(
        usage(&client, &base_url).await["records"]["state"],
        "blocked"
    );

    // Thirty days later the allowance is the limit itself.
    sqlx::query("UPDATE workspace_usage SET records_exceeded_at = now() - interval '31 days' WHERE workspace_id = $1")
        .bind(bootstrap_workspace_id())
        .execute(&pool)
        .await
        .unwrap();
    let ended = usage(&client, &base_url).await;
    assert_eq!(ended["records"]["allowed"], 10);
    for record in items.drain(..2) {
        expect_success(
            client
                .delete(format!(
                    "{base_url}/records/{}",
                    record["id"].as_str().unwrap()
                ))
                .send()
                .await
                .unwrap(),
        )
        .await;
    }
    item(&client, &base_url, "Last").await;
    expect_error(
        post_record(&client, &base_url, "usage_item", json!([])).await,
        StatusCode::CONFLICT,
        RECORD_LIMIT_REACHED,
    )
    .await;
    // The limit itself never changes on its own.
    assert_eq!(usage(&client, &base_url).await["records"]["limit"], 10);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_blocked_workspace_refuses_every_creation_path_but_keeps_editing(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = publish_catalog(&client, &base_url).await;
    let existing = item(&client, &base_url, "Existing").await;
    let other = item(&client, &base_url, "Other").await;
    let order = create_record_with(
        &client,
        &base_url,
        "usage_order",
        json!([scalar("title", "Order")]),
    )
    .await;
    let receipt = create_record_with(
        &client,
        &base_url,
        "usage_receipt",
        json!([scalar("item", "nut"), scalar("quantity", 2)]),
    )
    .await;
    set_limits(&pool, Some(0), None).await;
    assert_eq!(
        usage(&client, &base_url).await["records"]["state"],
        "blocked"
    );
    let used = records_used(&client, &base_url).await;

    // Forms and the API.
    expect_error(
        post_record(
            &client,
            &base_url,
            "usage_item",
            json!([scalar("title", "New")]),
        )
        .await,
        StatusCode::CONFLICT,
        RECORD_LIMIT_REACHED,
    )
    .await;
    // Batches.
    expect_error(
        client
            .post(format!("{base_url}/v1/records/batch"))
            .json(&json!({"operations": [
                {"op": "update", "record_id": existing["id"], "values": [scalar("title", "Batched")]},
                {"op": "create", "blueprint": {"code": "usage_item"}, "values": []},
            ]}))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        RECORD_LIMIT_REACHED,
    )
    .await;
    // Duplication.
    expect_error(
        client
            .post(format!(
                "{base_url}/v1/records/{}/duplicate",
                existing["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        RECORD_LIMIT_REACHED,
    )
    .await;
    // Agents.
    let refused = execute_mutation(
        &repository(&pool),
        owner(),
        "create_record",
        json!({"blueprint": {"code": "usage_item"}, "values": []}),
    )
    .await
    .unwrap_err();
    assert_eq!(tool_error_payload(&refused)["code"], RECORD_LIMIT_REACHED);
    // Extensions, and imports, which upsert through the same intents.
    let extension = repository(&pool).for_extension("acme.usage");
    let created = extension
        .execute_extension_attricat_batch(extension_create(&blueprint, "create-1"))
        .await
        .unwrap();
    assert_eq!(created[0].status, ExtensionAttricatIntentStatus::Rejected);
    let imported = extension
        .execute_extension_attricat_batch(extension_import(
            &blueprint,
            attribute_id(&blueprint, "external_id"),
            "import-1",
        ))
        .await
        .unwrap();
    assert_eq!(imported[0].status, ExtensionAttricatIntentStatus::Rejected);
    // An owned line is not counted, so an order can still get lines.
    create_record_with(
        &client,
        &base_url,
        "usage_line",
        json!([
            relationship("order", &order),
            scalar("note", "Still allowed")
        ]),
    )
    .await;
    assert_eq!(records_used(&client, &base_url).await, used);

    // Edits, reads, exports and deletes keep working.
    expect_success(
        client
            .put(format!(
                "{base_url}/v1/records/{}",
                existing["id"].as_str().unwrap()
            ))
            .json(&json!({"values": [scalar("title", "Edited")]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    expect_success(
        client
            .post(format!("{base_url}/v1/records/batch"))
            .json(&json!({"operations": [
                {"op": "update", "record_id": existing["id"], "values": [scalar("title", "Batched")]},
            ]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let updated = extension
        .execute_extension_attricat_batch(ExtensionAttricatBatch {
            batch_key: "update-1".into(),
            dry_run: false,
            intents: vec![ExtensionAttricatIntent::Update {
                intent_key: "item".into(),
                record_id: record_uuid(&existing),
                values: vec![NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some("title".into()),
                    context_id: None,
                    value: json!("From an extension"),
                }],
                relationships: vec![],
                remove_values: vec![],
            }],
        })
        .await
        .unwrap();
    assert_eq!(
        updated[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        updated[0].error
    );
    get_json(
        &client,
        format!("{base_url}/v1/records/{}", existing["id"].as_str().unwrap()),
    )
    .await;
    expect_success(
        client
            .post(format!("{base_url}/v1/records/search"))
            .json(&json!({"blueprint": {"code": "usage_item"}}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    // Posting the receipt creates its stock item: part of an edit, so it is
    // counted but not refused.
    post_receipt(&client, &base_url, &receipt).await;
    assert_eq!(records_used(&client, &base_url).await, used + 1);
    expect_success(
        client
            .delete(format!(
                "{base_url}/records/{}",
                other["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(records_used(&client, &base_url).await, used);
    server.abort();
}

fn png() -> Vec<u8> {
    let image =
        DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, Rgba([4, 5, 6, 255])));
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    bytes.into_inner()
}

async fn upload(client: &Client, base_url: &str, record: &Value) -> reqwest::Response {
    client
        .post(format!(
            "{base_url}/records/{}/file-attributes/photo/uploads",
            record["id"].as_str().unwrap()
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(png())
                    .file_name("photo.png")
                    .mime_str("image/png")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
}

async fn files_used(client: &Client, base_url: &str) -> i64 {
    usage(client, base_url).await["files"]["used"]
        .as_i64()
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn files_count_stored_bytes_until_purged_and_a_full_quota_blocks_uploads(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    publish_catalog(&client, &base_url).await;
    let record = item(&client, &base_url, "Photo").await;
    let uploaded = expect_success(upload(&client, &base_url, &record).await).await;
    let file_id: Uuid = uploaded["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(files_used(&client, &base_url).await, png().len() as i64);

    // Previews count with the original.
    let worker = FileWorker::new(
        pool.clone(),
        store.clone(),
        WorkerConfig {
            worker_id: "usage-test".into(),
            max_pixels: 40_000_000,
            max_attempts: 3,
            delete_grace: Duration::from_secs(60),
        },
    );
    while worker.run_once().await.unwrap() {}
    let stored: i64 = sqlx::query_scalar(
        "SELECT f.byte_size + coalesce((SELECT sum(v.byte_size) FROM file_variants v WHERE v.file_id = f.id), 0)::bigint FROM files f WHERE f.id = $1",
    )
    .bind(file_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stored > png().len() as i64, "no variants were stored");
    assert_eq!(files_used(&client, &base_url).await, stored);
    repository(&pool).reconcile_usage().await.unwrap();
    assert_eq!(files_used(&client, &base_url).await, stored);

    // A full quota refuses new uploads before anything is stored.
    set_limits(&pool, None, Some(stored)).await;
    let objects = store.object_count().await;
    let refused = expect_error(
        upload(&client, &base_url, &record).await,
        StatusCode::CONFLICT,
        FILE_STORAGE_LIMIT_REACHED,
    )
    .await;
    assert_eq!(refused["error"]["details"]["limit_bytes"], stored);
    assert_eq!(store.object_count().await, objects);
    // Records can still be created and edited.
    item(&client, &base_url, "No photo").await;

    // A deleted file counts until its stored copies are purged.
    sqlx::query("DELETE FROM attribute_file_references WHERE file_id = $1")
        .bind(file_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE files SET status = 'deleted', deleted_at = now(), purge_after = now() - interval '1 second' WHERE id = $1")
        .bind(file_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(files_used(&client, &base_url).await, stored);
    worker.reconcile().await.unwrap();
    while worker.run_once().await.unwrap() {}
    assert_eq!(files_used(&client, &base_url).await, 0);
    // Purging again changes nothing.
    assert!(
        !AttricatRepository::system(pool.clone())
            .mark_file_purged(bootstrap_workspace_id(), file_id)
            .await
            .unwrap()
    );
    repository(&pool).reconcile_usage().await.unwrap();
    assert_eq!(files_used(&client, &base_url).await, 0);
    expect_success(upload(&client, &base_url, &record).await).await;
    server.abort();
}

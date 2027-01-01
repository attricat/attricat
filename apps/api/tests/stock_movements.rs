use crate::support;

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use support::*;

const PRODUCT: &str = r#"
format_version: 1
code: sm_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;

const UNIT_CONVERSION: &str = r#"
format_version: 1
code: sm_unit_conversion
name: Unit conversion
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [unit]
unique_keys:
  - code: product_unit
    attributes: [product, unit]
attributes:
  - code: product
    value_type: relationship
    target_blueprint: sm_product
    cardinality: one
  - code: unit
    value_type: string
  - code: factor
    value_type: number
"#;

const STOCK_ITEM: &str = r#"
format_version: 1
code: sm_stock_item
name: Stock item
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [label]
unique_keys:
  - code: product
    attributes: [product]
attributes:
  - code: label
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: sm_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    balance: {min: 0}
"#;

const GOODS_ISSUE: &str = r#"
format_version: 1
code: sm_goods_issue
name: Goods issue
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: sm_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: conversion
    value_type: relationship
    target_blueprint: sm_unit_conversion
    cardinality: one
    context_editable: default
    target_scope: {attribute: product, equals: product}
  - code: stock_item
    value_type: relationship
    target_blueprint: sm_stock_item
    cardinality: one
  - code: base_quantity
    value_type: number
  - code: reverses
    value_type: relationship
    target_blueprint: sm_goods_issue
    cardinality: one
    context_editable: default
movements:
  - code: stock
    direction: out
    quantity: quantity
    factor: {relationship: conversion, attribute: factor}
    result: base_quantity
    target:
      relationship: stock_item
      blueprint: sm_stock_item
      balance: quantity
      key: product
      values: {product: product}
    reversal: {relationship: reverses}
"#;

const GOODS_RECEIPT: &str = r#"
format_version: 1
code: sm_goods_receipt
name: Goods receipt
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: sm_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: conversion
    value_type: relationship
    target_blueprint: sm_unit_conversion
    cardinality: one
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: sm_stock_item
    cardinality: one
  - code: base_quantity
    value_type: number
  - code: reverses
    value_type: relationship
    target_blueprint: sm_goods_receipt
    cardinality: one
    context_editable: default
movements:
  - code: stock
    direction: in
    quantity: quantity
    factor: {relationship: conversion, attribute: factor}
    result: base_quantity
    target:
      relationship: stock_item
      blueprint: sm_stock_item
      balance: quantity
      key: product
      values: {product: product}
      create_missing: true
    reversal: {relationship: reverses}
"#;

/// `GOODS_ISSUE` under another code, so each attempt is a new family.
fn goods_issue_as(code: &str) -> String {
    GOODS_ISSUE.replace("sm_goods_issue", code)
}

fn attribute<'a>(blueprint: &'a Value, code: &str) -> &'a Value {
    blueprint["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|attribute| attribute["code"] == code)
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishes_balances_movements_and_target_scopes(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    for definition in [PRODUCT, UNIT_CONVERSION, STOCK_ITEM] {
        create_blueprint(&client, &base_url, definition).await;
    }
    let issue = create_blueprint(&client, &base_url, GOODS_ISSUE).await;
    assert_eq!(
        issue["blueprint"]["movements"][0]["direction"], "out",
        "{issue}"
    );
    assert_eq!(
        issue["blueprint"]["movements"][0]["target"]["values"],
        json!({"product": "product"})
    );
    assert_eq!(
        attribute(&issue, "conversion")["target_scope"],
        json!({"attribute": "product", "equals": "product"})
    );
    for code in ["stock_item", "base_quantity"] {
        assert_eq!(attribute(&issue, code)["readonly"], true, "{code}");
        assert_eq!(
            attribute(&issue, code)["context_editable"],
            "default",
            "{code}"
        );
    }

    let stock_items: Value = get_json(&client, format!("{base_url}/blueprints")).await;
    let stock_item_id = stock_items["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|blueprint| blueprint["code"] == "sm_stock_item")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let stock_item = get_json(&client, format!("{base_url}/blueprints/{stock_item_id}")).await;
    let quantity = attribute(&stock_item, "quantity");
    assert_eq!(quantity["balance"], json!({"min": "0"}));
    assert_eq!(quantity["readonly"], true);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publication_checks_the_blueprints_a_movement_names(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    create_blueprint(&client, &base_url, UNIT_CONVERSION).await;

    // The target has no published revision yet.
    let body = expect_error(
        publish_response(&client, &base_url, &goods_issue_as("sm_issue_early")).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_blueprint_definition",
    )
    .await;
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("has no published revision"),
        "{body}"
    );

    create_blueprint(&client, &base_url, STOCK_ITEM).await;
    for (index, (from, to, expected)) in [
        (
            "balance: quantity",
            "balance: product",
            "is not a balance attribute",
        ),
        (
            "key: product",
            "key: missing",
            "has no unique key 'missing'",
        ),
        (
            "attribute: factor}",
            "attribute: unit}",
            "must be a number or integer attribute",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let definition = goods_issue_as(&format!("sm_issue_{index}")).replace(from, to);
        let body = expect_error(
            publish_response(&client, &base_url, &definition).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_blueprint_definition",
        )
        .await;
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{expected}: {body}"
        );
    }

    let mismatched_scope = goods_issue_as("sm_issue_scope").replace(
        "target_scope: {attribute: product, equals: product}",
        "target_scope: {attribute: unit, equals: product}",
    );
    let body = expect_error(
        publish_response(&client, &base_url, &mismatched_scope).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_blueprint_definition",
    )
    .await;
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("target_scope"),
        "{body}"
    );

    create_blueprint(&client, &base_url, GOODS_ISSUE).await;
    server.abort();
}

/// Publishes the inventory blueprints and returns a product.
async fn inventory(client: &Client, base_url: &str) -> Value {
    for definition in [
        PRODUCT,
        UNIT_CONVERSION,
        STOCK_ITEM,
        GOODS_RECEIPT,
        GOODS_ISSUE,
    ] {
        create_blueprint(client, base_url, definition).await;
    }
    product(client, base_url, "Bolt").await
}

async fn product(client: &Client, base_url: &str, name: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "sm_product",
        json!([scalar("name", name)]),
    )
    .await
}

async fn conversion(
    client: &Client,
    base_url: &str,
    product: &Value,
    unit: &str,
    factor: Value,
) -> Value {
    create_record_with(
        client,
        base_url,
        "sm_unit_conversion",
        json!([
            relationship("product", product),
            scalar("unit", unit),
            scalar("factor", factor)
        ]),
    )
    .await
}

/// Posts a receipt or issue of `quantity`, optionally in a converted unit.
async fn movement(
    client: &Client,
    base_url: &str,
    blueprint: &str,
    product: &Value,
    quantity: Value,
    conversion: Option<&Value>,
) -> reqwest::Response {
    let mut values = vec![
        relationship("product", product),
        scalar("quantity", quantity),
    ];
    if let Some(conversion) = conversion {
        values.push(relationship("conversion", conversion));
    }
    post_record(client, base_url, blueprint, Value::Array(values)).await
}

/// The default-context number of a record attribute, exactly as stored.
async fn stored_number(pool: &PgPool, record_id: Uuid, code: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT av.value_number::text FROM attribute_values av
           JOIN attributes a ON a.id = av.attribute_id
           JOIN attribute_contexts c ON c.id = av.context_id AND c.code = $3
           WHERE av.record_id = $1 AND a.code = $2 AND av.active
             AND av.relationship_target_record_id IS NULL"#,
    )
    .bind(record_id)
    .bind(code)
    .bind(DEFAULT_CONTEXT_CODE)
    .fetch_optional(pool)
    .await
    .unwrap()
    .flatten()
}

/// The record a movement record's `stock_item` links to.
async fn stock_item_of(pool: &PgPool, record: &Value) -> Uuid {
    sqlx::query_scalar(
        r#"SELECT av.relationship_target_record_id FROM attribute_values av
           JOIN attributes a ON a.id = av.attribute_id
           WHERE av.record_id = $1 AND a.code = 'stock_item' AND av.active"#,
    )
    .bind(record_uuid(record))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The balance of the stock item a movement record changed.
async fn balance_after(pool: &PgPool, record: &Value) -> String {
    let stock_item = stock_item_of(pool, record).await;
    stored_number(pool, stock_item, "quantity").await.unwrap()
}

async fn record_count(pool: &PgPool, blueprint: &str) -> i64 {
    sqlx::query_scalar(
        r#"SELECT count(*) FROM records r JOIN blueprints b
             ON b.id = r.blueprint_id AND b.version = r.blueprint_version
           WHERE b.code = $1 AND r.deleted_at IS NULL"#,
    )
    .bind(blueprint)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn receipts_create_and_add_to_the_stock_item_and_issues_subtract(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let box_of_12 = conversion(&client, &base_url, &bolt, "box", json!(12)).await;

    let first = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(2),
            Some(&box_of_12),
        )
        .await,
    )
    .await;
    assert_eq!(record_count(&pool, "sm_stock_item").await, 1);
    assert_eq!(balance_after(&pool, &first).await, "24");
    let first_id = record_uuid(&first);
    assert_eq!(
        stored_number(&pool, first_id, "base_quantity")
            .await
            .as_deref(),
        Some("24")
    );

    let second = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(1.5),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(
        record_count(&pool, "sm_stock_item").await,
        1,
        "the receipt adds to the existing item"
    );
    assert_eq!(
        stock_item_of(&pool, &first).await,
        stock_item_of(&pool, &second).await
    );
    assert_eq!(balance_after(&pool, &second).await, "25.5");

    let issue =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(5), None).await)
            .await;
    assert_eq!(balance_after(&pool, &issue).await, "20.5");

    // The stock item's change is an ordinary, audited update.
    let stock_item = stock_item_of(&pool, &issue).await;
    let event = latest_domain_event(&pool, stock_item, Some("record.updated.v1")).await;
    assert_eq!(event.aggregate_id, stock_item);
    let action: String = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE target->>'id' = $1 ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(stock_item.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(action, "attricat.records.movement.balance_update");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn issues_cannot_take_stock_below_its_minimum(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;

    let body = expect_error(
        movement(
            &client,
            &base_url,
            "sm_goods_issue",
            &bolt,
            json!(10.5),
            None,
        )
        .await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    assert_eq!(body["error"]["details"]["available"], "10");
    assert_eq!(body["error"]["details"]["requested"], "10.5");
    assert_eq!(body["error"]["details"]["minimum"], "0");
    assert_eq!(
        record_count(&pool, "sm_goods_issue").await,
        0,
        "the issue rolled back"
    );
    assert_eq!(balance_after(&pool, &receipt).await, "10");

    // Issuing everything leaves exactly the minimum.
    let issue = expect_success(
        movement(&client, &base_url, "sm_goods_issue", &bolt, json!(10), None).await,
    )
    .await;
    assert_eq!(balance_after(&pool, &issue).await, "0");

    // An issue needs an existing stock item; it never creates one.
    let nut = product(&client, &base_url, "Nut").await;
    let body = expect_error(
        movement(&client, &base_url, "sm_goods_issue", &nut, json!(1), None).await,
        StatusCode::CONFLICT,
        "movement_target_missing",
    )
    .await;
    assert_eq!(body["error"]["details"]["blueprint"], "sm_stock_item");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_issues_cannot_overdraw_stock(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;

    let issues = futures_util::future::join_all(
        (0..4).map(|_| movement(&client, &base_url, "sm_goods_issue", &bolt, json!(6), None)),
    )
    .await;
    let statuses: Vec<StatusCode> = issues.iter().map(reqwest::Response::status).collect();
    assert_eq!(
        statuses.iter().filter(|status| status.is_success()).count(),
        1,
        "{statuses:?}"
    );
    assert!(
        statuses
            .iter()
            .all(|status| status.is_success() || *status == StatusCode::CONFLICT)
    );
    assert_eq!(balance_after(&pool, &receipt).await, "4");

    // Concurrent first receipts of a product create one stock item.
    let nut = product(&client, &base_url, "Nut").await;
    let receipts = futures_util::future::join_all(
        (0..4).map(|_| movement(&client, &base_url, "sm_goods_receipt", &nut, json!(1), None)),
    )
    .await;
    assert!(
        receipts
            .iter()
            .all(|response| response.status().is_success())
    );
    assert_eq!(record_count(&pool, "sm_stock_item").await, 2);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn movement_amounts_are_exact_and_validated(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let tenth = conversion(&client, &base_url, &bolt, "tenth", json!(0.1)).await;
    let mut last = Value::Null;
    for _ in 0..3 {
        last = expect_success(
            movement(
                &client,
                &base_url,
                "sm_goods_receipt",
                &bolt,
                json!(1),
                Some(&tenth),
            )
            .await,
        )
        .await;
    }
    assert_eq!(balance_after(&pool, &last).await, "0.3");

    for quantity in [json!(0), json!(-1)] {
        let body = expect_error(
            movement(
                &client,
                &base_url,
                "sm_goods_receipt",
                &bolt,
                quantity,
                None,
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "movement_quantity_invalid",
        )
        .await;
        assert_eq!(body["error"]["details"]["attribute"], "quantity");
    }
    let empty = conversion(&client, &base_url, &bolt, "empty", json!(0)).await;
    let body = expect_error(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(1),
            Some(&empty),
        )
        .await,
        StatusCode::CONFLICT,
        "movement_factor_invalid",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "factor");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn clients_cannot_write_balances_or_movement_values(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(3),
            None,
        )
        .await,
    )
    .await;
    let stock_item = stock_item_of(&pool, &receipt).await;

    for request in [
        client
            .put(format!("{base_url}/records/{stock_item}"))
            .json(&json!({"values": [scalar("quantity", 100)]})),
        client
            .put(format!("{base_url}/records/{stock_item}"))
            .json(&json!({"remove_values": [{"attribute_code": "quantity"}]})),
    ] {
        let body = expect_error(
            request.send().await.unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "balance_attribute_readonly",
        )
        .await;
        assert_eq!(body["error"]["details"]["attribute"], "quantity");
    }
    let other = json!({"id": stock_item});
    let body = expect_error(
        post_record(
            &client,
            &base_url,
            "sm_goods_receipt",
            json!([
                relationship("product", &bolt),
                scalar("quantity", 1),
                relationship("stock_item", &other)
            ]),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_attribute_readonly",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "stock_item");
    let receipt_id = receipt["id"].as_str().unwrap();
    expect_error(
        client
            .put(format!("{base_url}/records/{receipt_id}"))
            .json(&json!({"values": [scalar("base_quantity", 1)]}))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_attribute_readonly",
    )
    .await;
    assert_eq!(balance_after(&pool, &receipt).await, "3");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicates_apply_their_own_movement(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(4),
            None,
        )
        .await,
    )
    .await;
    let receipt_id = receipt["id"].as_str().unwrap();
    let copy = expect_success(
        client
            .post(format!("{base_url}/records/{receipt_id}/duplicate"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        stock_item_of(&pool, &copy).await,
        stock_item_of(&pool, &receipt).await
    );
    assert_eq!(balance_after(&pool, &copy).await, "8");

    // A stock item's copy has no key value and no balance of its own.
    let stock_item = stock_item_of(&pool, &receipt).await;
    let copy = expect_success(
        client
            .post(format!("{base_url}/records/{stock_item}/duplicate"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let copy_id = record_uuid(&copy);
    assert_eq!(stored_number(&pool, copy_id, "quantity").await, None);

    server.abort();
}

/// Posts a reversal of `original`, with `extra` values.
async fn reversal(
    client: &Client,
    base_url: &str,
    blueprint: &str,
    original: &Value,
    extra: Vec<Value>,
) -> reqwest::Response {
    let mut values = vec![relationship("reverses", original)];
    values.extend(extra);
    post_record(client, base_url, blueprint, Value::Array(values)).await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reversals_move_back_what_the_original_moved(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let box_of_12 = conversion(&client, &base_url, &bolt, "box", json!(12)).await;
    expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(2),
            Some(&box_of_12),
        )
        .await,
    )
    .await;
    let issue =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(5), None).await)
            .await;
    assert_eq!(balance_after(&pool, &issue).await, "19");

    // A mismatching input is refused; the reversal's inputs are the original's.
    let body = expect_error(
        reversal(
            &client,
            &base_url,
            "sm_goods_issue",
            &issue,
            vec![scalar("quantity", 4)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_reversal_mismatch",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "quantity");
    let undo = expect_success(
        reversal(
            &client,
            &base_url,
            "sm_goods_issue",
            &issue,
            vec![scalar("quantity", 5.0)],
        )
        .await,
    )
    .await;
    assert_eq!(balance_after(&pool, &undo).await, "24");
    let undo_id = record_uuid(&undo);
    assert_eq!(
        stored_number(&pool, undo_id, "base_quantity")
            .await
            .as_deref(),
        Some("5")
    );
    // The submitted `5.0` matched the original's 5 and is kept as written.
    assert_eq!(
        stored_number(&pool, undo_id, "quantity").await.as_deref(),
        Some("5.0")
    );

    let body = expect_error(
        reversal(&client, &base_url, "sm_goods_issue", &issue, Vec::new()).await,
        StatusCode::CONFLICT,
        "movement_already_reversed",
    )
    .await;
    assert_eq!(body["error"]["details"]["reversed_by"], undo["id"]);
    expect_error(
        reversal(&client, &base_url, "sm_goods_issue", &undo, Vec::new()).await,
        StatusCode::CONFLICT,
        "movement_reversal_of_reversal",
    )
    .await;

    // Concurrent reversals of one record: only one applies.
    let second =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(4), None).await)
            .await;
    let reversals = futures_util::future::join_all(
        (0..3).map(|_| reversal(&client, &base_url, "sm_goods_issue", &second, Vec::new())),
    )
    .await;
    assert_eq!(
        reversals
            .iter()
            .filter(|response| response.status().is_success())
            .count(),
        1
    );
    assert_eq!(balance_after(&pool, &second).await, "24");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reversing_a_receipt_needs_its_stock(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;
    let issue =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(8), None).await)
            .await;

    let body = expect_error(
        reversal(&client, &base_url, "sm_goods_receipt", &receipt, Vec::new()).await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    assert_eq!(body["error"]["details"]["available"], "2");
    assert_eq!(body["error"]["details"]["requested"], "10");

    expect_success(reversal(&client, &base_url, "sm_goods_issue", &issue, Vec::new()).await).await;
    let undo = expect_success(
        reversal(&client, &base_url, "sm_goods_receipt", &receipt, Vec::new()).await,
    )
    .await;
    assert_eq!(balance_after(&pool, &undo).await, "0");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn applied_movement_values_never_change(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let nut = product(&client, &base_url, "Nut").await;
    expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;
    let issue =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(3), None).await)
            .await;
    let id = issue["id"].as_str().unwrap();

    for (request, attribute) in [
        (json!({"values": [scalar("quantity", 1)]}), "quantity"),
        (
            json!({"remove_values": [{"attribute_code": "quantity"}]}),
            "quantity",
        ),
        (
            json!({"relationships": [{"attribute_code": "product", "target_record_ids": [nut["id"]]}]}),
            "product",
        ),
    ] {
        let body = expect_error(
            client
                .put(format!("{base_url}/records/{id}"))
                .json(&request)
                .send()
                .await
                .unwrap(),
            StatusCode::CONFLICT,
            "movement_immutable",
        )
        .await;
        assert_eq!(
            body["error"]["details"]["attribute"], attribute,
            "{request}"
        );
    }
    // Other fields stay editable.
    expect_success(
        client
            .put(format!("{base_url}/records/{id}"))
            .json(&json!({"values": [scalar("number", "WZ/1")]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(balance_after(&pool, &issue).await, "7");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn movements_and_held_balances_are_not_deleted(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(3),
            None,
        )
        .await,
    )
    .await;
    let receipt_id = receipt["id"].as_str().unwrap();
    expect_error(
        client
            .delete(format!("{base_url}/records/{receipt_id}"))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "movement_record_undeletable",
    )
    .await;
    let stock_item = stock_item_of(&pool, &receipt).await;
    let body = expect_error(
        client
            .delete(format!("{base_url}/records/{stock_item}"))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "balance_record_not_empty",
    )
    .await;
    assert_eq!(body["error"]["details"]["balance"], "3");

    expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(3), None).await)
        .await;
    let response = client
        .delete(format!("{base_url}/records/{stock_item}"))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "an empty stock item can go");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_movement_target_keeps_the_key_movements_find_it_by(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let nut = product(&client, &base_url, "Nut").await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(5),
            None,
        )
        .await,
    )
    .await;
    let stock_item = stock_item_of(&pool, &receipt).await;

    let body = expect_error(
        client
            .put(format!("{base_url}/records/{stock_item}"))
            .json(&json!({
                "relationships": [{"attribute_code": "product", "target_record_ids": [nut["id"]]}]
            }))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "movement_target_key_immutable",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "product");
    // So is a key written by a transaction that started after this write but
    // committed while the write waited for its lock.
    sqlx::query(
        "UPDATE attribute_values SET created_at = now() + interval '1 hour' WHERE record_id = $1",
    )
    .bind(stock_item)
    .execute(&pool)
    .await
    .unwrap();
    expect_error(
        client
            .put(format!("{base_url}/records/{stock_item}"))
            .json(&json!({
                "relationships": [{"attribute_code": "product", "target_record_ids": [nut["id"]]}]
            }))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "movement_target_key_immutable",
    )
    .await;
    // Other fields of the stock item stay editable.
    expect_success(
        client
            .put(format!("{base_url}/records/{stock_item}"))
            .json(&json!({"values": [scalar("label", "Bolts")]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    // The issue still finds the stock item by its product.
    let issue =
        expect_success(movement(&client, &base_url, "sm_goods_issue", &bolt, json!(2), None).await)
            .await;
    assert_eq!(balance_after(&pool, &issue).await, "3");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn movements_accept_items_of_several_blueprints(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    create_blueprint(
        &client,
        &base_url,
        &PRODUCT
            .replace("sm_product", "sm_material")
            .replace("name: Product", "name: Material"),
    )
    .await;
    // The stock item and the receipt list the item's targets in different
    // orders; publication compares them as sets.
    create_blueprint(
        &client,
        &base_url,
        &STOCK_ITEM.replace(
            "    target_blueprint: sm_product\n",
            "    target_blueprints: [sm_product, sm_material]\n",
        ),
    )
    .await;
    let receipt = r#"
format_version: 1
code: sm_mixed_receipt
name: Mixed receipt
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: product
    value_type: relationship
    target_blueprints: [sm_material, sm_product]
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: sm_stock_item
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: sm_stock_item
      balance: quantity
      key: product
      values: {product: product}
      create_missing: true
"#;
    create_blueprint(&client, &base_url, receipt).await;

    let bolt = product(&client, &base_url, "Bolt").await;
    let steel = create_record_with(
        &client,
        &base_url,
        "sm_material",
        json!([scalar("name", "Steel")]),
    )
    .await;
    let bolts = expect_success(
        movement(
            &client,
            &base_url,
            "sm_mixed_receipt",
            &bolt,
            json!(4),
            None,
        )
        .await,
    )
    .await;
    let steel_in = expect_success(
        movement(
            &client,
            &base_url,
            "sm_mixed_receipt",
            &steel,
            json!(2.5),
            None,
        )
        .await,
    )
    .await;
    assert_ne!(
        stock_item_of(&pool, &bolts).await,
        stock_item_of(&pool, &steel_in).await
    );
    assert_eq!(balance_after(&pool, &bolts).await, "4");
    assert_eq!(balance_after(&pool, &steel_in).await, "2.5");

    // A relationship filter can end in a relationship to several blueprints,
    // as a picker scoped by the item does.
    let found: Value = client
        .post(format!("{base_url}/records/search"))
        .json(&json!({
            "blueprint": {"code": "sm_stock_item"},
            "query": "",
            "filters": [],
            "relationship_filters": [{"field": "product", "selected_target_ids": [steel["id"]]}],
            "page": {"size": 10, "cursor": null},
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ids: Vec<&str> = found["items"]
        .as_array()
        .unwrap_or_else(|| panic!("{found}"))
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    let steel_item = stock_item_of(&pool, &steel_in).await.to_string();
    assert_eq!(ids, [steel_item.as_str()]);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_targets_movement_history_lists_its_movements_in_order(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let box_of_12 = conversion(&client, &base_url, &bolt, "box", json!(12)).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(2),
            Some(&box_of_12),
        )
        .await,
    )
    .await;
    // Saves that wait on the same stock item still get a gapless order.
    let issues = futures_util::future::join_all((0..4).map(|_| {
        movement(
            &client,
            &base_url,
            "sm_goods_issue",
            &bolt,
            json!(1.5),
            None,
        )
    }))
    .await;
    let mut issued = Vec::new();
    for response in issues {
        issued.push(expect_success(response).await);
    }
    expect_success(reversal(&client, &base_url, "sm_goods_issue", &issued[0], Vec::new()).await)
        .await;
    let stock_item = stock_item_of(&pool, &receipt).await;
    let url = format!("{base_url}/records/{stock_item}/movements");

    let page = get_json(&client, &url).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 6, "{page}");
    assert!(page["next_cursor"].is_null(), "{page}");
    let sequences: Vec<i64> = items
        .iter()
        .map(|item| item["sequence"].as_i64().unwrap())
        .collect();
    assert_eq!(sequences, [1, 2, 3, 4, 5, 6]);
    assert_eq!(items[0]["record_id"], receipt["id"]);
    assert_eq!(items[0]["record_blueprint"], "sm_goods_receipt");
    assert_eq!(items[0]["movement_code"], "stock");
    assert_eq!(items[0]["balance"], "quantity");
    assert_eq!(items[0]["amount"], "24");
    assert_eq!(items[0]["direction"], "in");
    assert_eq!(
        items[1]["amount"], "1.5",
        "amounts are exact decimal strings"
    );
    assert_eq!(items[1]["direction"], "out");
    // The reversal of an issue moves its amount back in, last.
    assert_eq!(items[5]["record_blueprint"], "sm_goods_issue");
    assert_eq!(items[5]["direction"], "in");
    // Replaying the history rebuilds the balance.
    let replayed: rust_decimal::Decimal = items
        .iter()
        .map(|item| {
            let amount: rust_decimal::Decimal = item["amount"].as_str().unwrap().parse().unwrap();
            if item["direction"] == "in" {
                amount
            } else {
                -amount
            }
        })
        .sum();
    assert_eq!(replayed.to_string(), balance_after(&pool, &receipt).await);

    // Pages continue after the last sequence they returned.
    let first = get_json(&client, format!("{url}?limit=4")).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 4);
    assert_eq!(first["items"][3]["sequence"], 4);
    let next_cursor = first["next_cursor"].as_str().unwrap();
    let rest = get_json(&client, format!("{url}?cursor={next_cursor}&limit=4")).await;
    assert_eq!(rest["items"][0]["sequence"], 5);
    assert!(rest["next_cursor"].is_null());

    // A reader of the stock item alone sees the whole history without the
    // records they may not read.
    let (user, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(stock_item),
    )
    .await;
    let scoped = get_json(&client_for(user), &url).await;
    let scoped_items = scoped["items"].as_array().unwrap();
    assert_eq!(scoped_items.len(), 6, "{scoped}");
    for (scoped, full) in scoped_items.iter().zip(items) {
        assert!(scoped["record_id"].is_null(), "{scoped}");
        assert!(scoped["record_blueprint"].is_null());
        assert!(scoped["movement_code"].is_null());
        assert_eq!(scoped["amount"], full["amount"]);
        assert_eq!(scoped["direction"], full["direction"]);
    }

    // A record no movement targets has an empty history.
    let empty = get_json(
        &client,
        format!("{base_url}/records/{}/movements", record_uuid(&bolt)),
    )
    .await;
    assert_eq!(empty["items"], json!([]));

    for query in [
        "limit=0".to_owned(),
        "limit=501".to_owned(),
        format!("cursor={}", page_cursor(&json!(-1))),
    ] {
        expect_error(
            client.get(format!("{url}?{query}")).send().await.unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
        )
        .await;
    }
    expect_error(
        client
            .get(format!("{base_url}/records/{}/movements", Uuid::new_v4()))
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;

    server.abort();
}

/// `GOODS_ISSUE` whose user picks the stock item, under `sm_picked_issue`.
/// The product it records is required, and filled from the stock item.
fn picked_issue() -> String {
    goods_issue_as("sm_picked_issue")
        .replace(
            "      values: {product: product}\n",
            "      values: {product: product}\n      editable: true\n",
        )
        .replace(
            "    target_blueprint: sm_stock_item\n    cardinality: one\n",
            "    target_blueprint: sm_stock_item\n    cardinality: one\n    context_editable: default\n",
        )
        .replace(
            "attributes:\n  - code: number\n",
            "record_schema: '{\"type\": \"object\", \"required\": [\"product\", \"quantity\"]}'\nattributes:\n  - code: number\n",
        )
}

/// The record a relationship of `record` links to, if any.
async fn linked(pool: &PgPool, record: &Value, code: &str) -> Option<Uuid> {
    sqlx::query_scalar(
        r#"SELECT av.relationship_target_record_id FROM attribute_values av
           JOIN attributes a ON a.id = av.attribute_id
           WHERE av.record_id = $1 AND a.code = $2 AND av.active"#,
    )
    .bind(record_uuid(record))
    .bind(code)
    .fetch_optional(pool)
    .await
    .unwrap()
}

/// Posts a picked-target issue of `quantity` from `stock_item`, with `extra`.
async fn picked(
    client: &Client,
    base_url: &str,
    stock_item: Uuid,
    quantity: Value,
    extra: Vec<Value>,
) -> reqwest::Response {
    let mut values = vec![
        relationship("stock_item", &json!({"id": stock_item})),
        scalar("quantity", quantity),
    ];
    values.extend(extra);
    post_record(client, base_url, "sm_picked_issue", Value::Array(values)).await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_editable_target_is_picked_and_fills_its_key_values(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let issue = create_blueprint(&client, &base_url, &picked_issue()).await;
    assert_eq!(
        issue["blueprint"]["movements"][0]["target"]["editable"],
        true
    );
    assert_eq!(attribute(&issue, "stock_item")["readonly"], false);
    assert_eq!(attribute(&issue, "base_quantity")["readonly"], true);

    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;
    let bolts = stock_item_of(&pool, &receipt).await;

    // The required product comes from the picked stock item.
    let first = expect_success(picked(&client, &base_url, bolts, json!(4), Vec::new()).await).await;
    assert_eq!(stock_item_of(&pool, &first).await, bolts);
    assert_eq!(
        linked(&pool, &first, "product").await,
        Some(record_uuid(&bolt))
    );
    assert_eq!(balance_after(&pool, &first).await, "6");
    assert_eq!(
        stored_number(&pool, record_uuid(&first), "base_quantity")
            .await
            .as_deref(),
        Some("4")
    );

    // A product that agrees with the stock item is accepted.
    expect_success(
        picked(
            &client,
            &base_url,
            bolts,
            json!(1),
            vec![relationship("product", &bolt)],
        )
        .await,
    )
    .await;
    assert_eq!(
        stored_number(&pool, bolts, "quantity").await.as_deref(),
        Some("5")
    );

    // One that does not is refused, and nothing moves.
    let nut = product(&client, &base_url, "Nut").await;
    let body = expect_error(
        picked(
            &client,
            &base_url,
            bolts,
            json!(1),
            vec![relationship("product", &nut)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_target_mismatch",
    )
    .await;
    let details = &body["error"]["details"];
    assert_eq!(details["attribute"], "product", "{body}");
    assert_eq!(details["key_attribute"], "product", "{body}");
    assert_eq!(details["record_id"], bolts.to_string(), "{body}");
    assert_eq!(
        stored_number(&pool, bolts, "quantity").await.as_deref(),
        Some("5")
    );

    // The balance's minimum still applies to a picked target.
    let body = expect_error(
        picked(&client, &base_url, bolts, json!(6), Vec::new()).await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    assert_eq!(body["error"]["details"]["available"], "5", "{body}");
    assert_eq!(body["error"]["details"]["record_id"], bolts.to_string());

    // Without a pick, the issue finds its stock item by product as before.
    let by_key = expect_success(
        movement(&client, &base_url, "sm_picked_issue", &bolt, json!(1), None).await,
    )
    .await;
    assert_eq!(stock_item_of(&pool, &by_key).await, bolts);
    assert_eq!(
        stored_number(&pool, bolts, "quantity").await.as_deref(),
        Some("4")
    );

    // Neither a record of another blueprint nor a deleted one is a target.
    expect_error(
        picked(&client, &base_url, record_uuid(&nut), json!(1), Vec::new()).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "relationship_target_type_mismatch",
    )
    .await;
    let nut_receipt = expect_success(
        movement(&client, &base_url, "sm_goods_receipt", &nut, json!(1), None).await,
    )
    .await;
    let nuts = stock_item_of(&pool, &nut_receipt).await;
    expect_success(
        reversal(
            &client,
            &base_url,
            "sm_goods_receipt",
            &nut_receipt,
            Vec::new(),
        )
        .await,
    )
    .await;
    expect_success(
        client
            .delete(format!("{base_url}/records/{nuts}"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let (status, body) =
        status_json(picked(&client, &base_url, nuts, json!(1), Vec::new()).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // Once applied, the picked target cannot change.
    let first_id = record_uuid(&first);
    let washer = product(&client, &base_url, "Washer").await;
    let other = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &washer,
            json!(3),
            None,
        )
        .await,
    )
    .await;
    let body = expect_error(
        client
            .put(format!("{base_url}/records/{first_id}"))
            .json(&json!({"relationships": [{"attribute_code": "stock_item", "target_record_ids": [stock_item_of(&pool, &other).await]}]}))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "movement_immutable",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "stock_item");

    // A receipt's target stays the server's to find.
    let body = expect_error(
        post_record(
            &client,
            &base_url,
            "sm_goods_receipt",
            json!([
                relationship("product", &bolt),
                scalar("quantity", 1),
                relationship("stock_item", &json!({"id": bolts}))
            ]),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_attribute_readonly",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "stock_item");

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_picked_target_issue_reverses_on_its_target(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    create_blueprint(&client, &base_url, &picked_issue()).await;
    let receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &bolt,
            json!(10),
            None,
        )
        .await,
    )
    .await;
    let bolts = stock_item_of(&pool, &receipt).await;
    let nut = product(&client, &base_url, "Nut").await;
    let nut_receipt = expect_success(
        movement(
            &client,
            &base_url,
            "sm_goods_receipt",
            &nut,
            json!(10),
            None,
        )
        .await,
    )
    .await;
    let nuts = stock_item_of(&pool, &nut_receipt).await;
    let issue = expect_success(picked(&client, &base_url, bolts, json!(3), Vec::new()).await).await;
    assert_eq!(
        stored_number(&pool, bolts, "quantity").await.as_deref(),
        Some("7")
    );

    // A reversal naming another stock item is refused.
    let body = expect_error(
        reversal(
            &client,
            &base_url,
            "sm_picked_issue",
            &issue,
            vec![relationship("stock_item", &json!({"id": nuts}))],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "movement_reversal_mismatch",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "stock_item");

    // The reversal takes the original's target and its filled-in product.
    let undo =
        expect_success(reversal(&client, &base_url, "sm_picked_issue", &issue, Vec::new()).await)
            .await;
    assert_eq!(stock_item_of(&pool, &undo).await, bolts);
    assert_eq!(
        linked(&pool, &undo, "product").await,
        Some(record_uuid(&bolt))
    );
    assert_eq!(
        stored_number(&pool, bolts, "quantity").await.as_deref(),
        Some("10")
    );
    assert_eq!(
        stored_number(&pool, nuts, "quantity").await.as_deref(),
        Some("10")
    );

    server.abort();
}

/// The IDs of the stock items a picker search with `query` and `filters` finds.
async fn stock_item_search(
    client: &Client,
    base_url: &str,
    query: &str,
    filters: Value,
) -> Vec<Uuid> {
    let body: Value = client
        .post(format!("{base_url}/records/search"))
        .json(&json!({
            "blueprint": {"code": "sm_stock_item"},
            "query": query,
            "filters": filters,
            "page": {"size": 25},
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(body["items"].is_array(), "{body}");
    let mut ids: Vec<Uuid> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| Uuid::parse_str(item["id"].as_str().unwrap()).unwrap())
        .collect();
    ids.sort();
    ids
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_picker_finds_stock_items_in_stock_by_their_product(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let bolt = inventory(&client, &base_url).await;
    let nut = product(&client, &base_url, "Nut").await;
    let bolts = stock_item_of(
        &pool,
        &expect_success(
            movement(
                &client,
                &base_url,
                "sm_goods_receipt",
                &bolt,
                json!(2),
                None,
            )
            .await,
        )
        .await,
    )
    .await;
    let nut_receipt = expect_success(
        movement(&client, &base_url, "sm_goods_receipt", &nut, json!(1), None).await,
    )
    .await;
    let nuts = stock_item_of(&pool, &nut_receipt).await;
    expect_success(movement(&client, &base_url, "sm_goods_issue", &nut, json!(1), None).await)
        .await;

    // A term qualified by the relationship path matches the linked product.
    assert_eq!(
        stock_item_search(&client, &base_url, "product.name:bolt", json!([])).await,
        [bolts]
    );
    // A picker_filter of quantity above zero offers stock on hand.
    let in_stock = json!([{"field": "quantity", "operator": "gt", "value": 0}]);
    assert_eq!(
        stock_item_search(&client, &base_url, "", in_stock.clone()).await,
        [bolts]
    );
    assert_eq!(
        stock_item_search(&client, &base_url, "product.name:nut", in_stock).await,
        Vec::<Uuid>::new()
    );
    // Without the filter, the empty stock item is offered too.
    let mut every = vec![bolts, nuts];
    every.sort();
    assert_eq!(
        stock_item_search(&client, &base_url, "", json!([])).await,
        every
    );

    server.abort();
}

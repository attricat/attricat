//! `lock_when_referenced`: a value stays editable until another record links
//! to the record that holds it.
use crate::support;

use reqwest::Response;
use support::*;

const PRODUCT: &str = r#"format_version: 1
code: lwr_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
attributes:
  - code: sku
    value_type: string
    lock_when_referenced: true
  - code: note
    value_type: string"#;

const LINE: &str = r#"format_version: 1
code: lwr_line
name: Order line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
attributes:
  - code: note
    value_type: string
  - code: item
    value_type: relationship
    target_blueprint: lwr_product
    cardinality: one"#;

async fn update(client: &Client, base_url: &str, record: &Value, body: Value) -> Response {
    client
        .put(format!(
            "{base_url}/records/{}",
            record["id"].as_str().unwrap()
        ))
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn referenced(client: &Client, base_url: &str, record: &Value) -> bool {
    get_json(
        client,
        format!("{base_url}/records/{}", record["id"].as_str().unwrap()),
    )
    .await["referenced"]
        .as_bool()
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn locked_values_change_only_while_no_record_links_to_them(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let product_blueprint = create_blueprint(&client, &base_url, PRODUCT).await;
    create_blueprint(&client, &base_url, LINE).await;
    let sku = product_blueprint["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|attribute| attribute["code"] == "sku")
        .unwrap();
    assert_eq!(sku["lock_when_referenced"], true);

    let product = create_record_with(
        &client,
        &base_url,
        "lwr_product",
        json!([scalar("sku", "P-1"), scalar("note", "first")]),
    )
    .await;
    assert!(!referenced(&client, &base_url, &product).await);
    // Nothing links to the product yet.
    expect_success(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-2")]}),
        )
        .await,
    )
    .await;

    let line = create_record_with(
        &client,
        &base_url,
        "lwr_line",
        json!([relationship("item", &product)]),
    )
    .await;
    assert!(referenced(&client, &base_url, &product).await);
    let body = expect_error(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-3")]}),
        )
        .await,
        StatusCode::CONFLICT,
        "referenced_value_locked",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "sku", "{body}");
    // So does a link written by a transaction that started after this one but
    // committed while this one waited for its lock.
    sqlx::query(
        "UPDATE attribute_values SET created_at = now() + interval '1 hour' WHERE record_id = $1::uuid",
    )
    .bind(line["id"].as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    expect_error(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-3")]}),
        )
        .await,
        StatusCode::CONFLICT,
        "referenced_value_locked",
    )
    .await;
    // Other attributes, and resubmitting the same value, stay writable.
    expect_success(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-2"), scalar("note", "second")]}),
        )
        .await,
    )
    .await;

    // Once the last link goes, the value is free again.
    expect_success(
        update(
            &client,
            &base_url,
            &line,
            json!({"relationships": [{"attribute_code": "item", "target_record_ids": []}]}),
        )
        .await,
    )
    .await;
    assert!(!referenced(&client, &base_url, &product).await);
    expect_success(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-3")]}),
        )
        .await,
    )
    .await;

    server.abort();
}

/// A batch applies all or nothing, so linking a line to a product and
/// changing the product in it is one change: the lock compares against the
/// transaction start, when nothing linked to the product.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_batch_may_link_to_a_record_and_change_it_together(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    create_blueprint(&client, &base_url, LINE).await;
    let product = create_record_with(
        &client,
        &base_url,
        "lwr_product",
        json!([scalar("sku", "P-1")]),
    )
    .await;

    expect_success(
        client
            .post(format!("{base_url}/records/batch"))
            .json(&json!({"operations": [
                {
                    "op": "create",
                    "blueprint": {"code": "lwr_line"},
                    "values": [{"kind": "relationship", "attribute_code": "item", "context_id": null, "target_record_id": product["id"]}],
                },
                {
                    "op": "update",
                    "record_id": product["id"],
                    "values": [scalar("sku", "P-2")],
                },
            ]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert!(referenced(&client, &base_url, &product).await);
    // Committed, the link locks the value.
    expect_error(
        update(
            &client,
            &base_url,
            &product,
            json!({"values": [scalar("sku", "P-3")]}),
        )
        .await,
        StatusCode::CONFLICT,
        "referenced_value_locked",
    )
    .await;

    server.abort();
}

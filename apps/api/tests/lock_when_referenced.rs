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
            "{base_url}/v1/records/{}",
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
        format!("{base_url}/v1/records/{}", record["id"].as_str().unwrap()),
    )
    .await["referenced"]
        .as_bool()
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn locked_values_change_only_while_no_record_links_to_them(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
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

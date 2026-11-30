use crate::support;

use std::collections::HashMap;

use support::*;

const CATEGORY: &str = r#"format_version: 1
code: link_category
name: Link category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string"#;

const PRODUCT: &str = r#"format_version: 1
code: link_product
name: Link product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - {field: title}
      - {field: category, link: true}
      - {field: category.name, link: true}
      - {field: other.name}
attributes:
  - code: title
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: link_category
    cardinality: one
  - code: other
    value_type: relationship
    target_blueprint: link_category
    cardinality: one"#;

async fn set_value(client: &Client, base_url: &str, record: &Value, code: &str, value: &str) {
    client
        .post(format!(
            "{base_url}/records/{}/values",
            record["id"].as_str().unwrap()
        ))
        .json(&json!({"values": [{"kind": "scalar", "attribute_code": code, "value": value}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

async fn link(client: &Client, base_url: &str, source: &Value, code: &str, target: &Value) {
    client
        .post(format!(
            "{base_url}/records/{}/relationships/replace",
            source["id"].as_str().unwrap()
        ))
        .json(&json!({"relationships": [{
            "attribute_code": code,
            "target_record_ids": [target["id"]]
        }]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

/// The search items keyed by title.
async fn search_by_title(client: &Client, base_url: &str) -> HashMap<String, Value> {
    let response: Value = client
        .post(format!("{base_url}/v1/records/search"))
        .json(&json!({
            "blueprint": {"code": "link_product"},
            "page": {"size": 25}
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    response["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let title = item["table_values"]["title"][0]
                .as_str()
                .unwrap()
                .to_owned();
            (title, item.clone())
        })
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn linked_path_columns_name_the_record_behind_each_value(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let category = create_blueprint(&client, &base_url, CATEGORY).await;
    let product = create_blueprint(&client, &base_url, PRODUCT).await;

    let shoes = create_record(&client, &base_url, &category).await;
    let boots = create_record(&client, &base_url, &category).await;
    let sneaker = create_record(&client, &base_url, &product).await;
    let riding_boot = create_record(&client, &base_url, &product).await;
    set_value(&client, &base_url, &shoes, "name", "Shoes").await;
    set_value(&client, &base_url, &boots, "name", "Boots").await;
    set_value(&client, &base_url, &sneaker, "title", "Sneaker").await;
    set_value(&client, &base_url, &riding_boot, "title", "Riding boot").await;
    link(&client, &base_url, &sneaker, "category", &shoes).await;
    link(&client, &base_url, &sneaker, "other", &shoes).await;
    link(&client, &base_url, &riding_boot, "category", &boots).await;

    let items = search_by_title(&client, &base_url).await;
    assert_eq!(
        items["Sneaker"]["table_links"],
        json!({"category.name": [{"id": shoes["id"], "value": "Shoes"}]}),
        "only `link: true` relationship paths carry links"
    );
    assert_eq!(
        items["Riding boot"]["table_links"]["category.name"],
        json!([{"id": boots["id"], "value": "Boots"}])
    );

    server.abort();
}

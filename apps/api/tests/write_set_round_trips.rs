//! Database round trips of one save that writes many rows: a relationship
//! with many targets, and a status change that applies many lines' movements.
//! Counts come from the SQL timing layer; run with `--nocapture` to see them.

use api::{
    model::{NewAttributeValue, RelationshipMutation, RelationshipTargets},
    repository::AttricatRepository,
    round_trips,
    telemetry::{LogFormat, init_tracing},
};

use crate::support;
use support::*;

const TAG: &str = r#"
format_version: 1
code: ws_tag
name: Tag
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;

const ARTICLE: &str = r#"
format_version: 1
code: ws_article
name: Article
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: tags
    value_type: relationship
    target_blueprint: ws_tag
    cardinality: many
"#;

const STOCK: &str = r#"
format_version: 1
code: ws_stock
name: Stock
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    value_type: string
    context_editable: default
  - code: on_hand
    value_type: number
    balance: {min: 0}
"#;

const ORDER: &str = r#"
format_version: 1
code: ws_order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: status
    value_type: string
    value_schema: |-
      {"type":"string","enum":["draft","posted"],"x-attricat-status":{"version":1,
        "options":[{"code":"draft","label":"Draft"},{"code":"posted","label":"Posted"}],
        "transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"posted"}]}}
"#;

const ORDER_LINE: &str = r#"
format_version: 1
code: ws_order_line
name: Order line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: ws_order
    cardinality: one
    context_editable: default
  - code: sku
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock
    value_type: relationship
    target_blueprint: ws_stock
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target: {relationship: stock, blueprint: ws_stock, balance: on_hand,
             key: sku, values: {sku: sku}}
    apply_on: [{relationship: order, attribute: status, to: posted}]
"#;

const TARGETS: usize = 40;
const LINES: usize = 20;

/// Statements of a save that replaces or removes [`TARGETS`] links. The cost
/// must not grow with the number of links.
const MAX_RELATIONSHIP_SET_ROUND_TRIPS: u64 = 32;
/// Statements per line of a status change that applies its lines.
const MAX_POSTED_LINE_ROUND_TRIPS: f64 = 55.0;

fn repository(pool: &PgPool) -> AttricatRepository {
    AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id())
}

fn count_statements() {
    // `WRITE_SET_LOG=sqlx::query=debug` lists every statement.
    let filter = std::env::var("WRITE_SET_LOG").unwrap_or_else(|_| "off".to_owned());
    let _ = init_tracing(
        "write-set-round-trips",
        Some(&filter),
        LogFormat::Text,
        None,
    );
}

fn id(record: &Value) -> Uuid {
    record["id"].as_str().unwrap().parse().unwrap()
}

async fn stored_targets(pool: &PgPool, table: &str, record_id: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT relationship_target_record_id FROM {table} WHERE record_id = $1 AND relationship_target_record_id IS NOT NULL ORDER BY 1"
    )))
    .bind(record_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_relationship_set_is_written_in_a_fixed_number_of_round_trips(pool: PgPool) {
    count_statements();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    for definition in [TAG, ARTICLE] {
        create_blueprint(&client, &base_url, definition).await;
    }
    let mut tags = Vec::new();
    for index in 0..TARGETS + 1 {
        tags.push(id(&create_record_with(
            &client,
            &base_url,
            "ws_tag",
            json!([scalar("name", format!("Tag {index}"))]),
        )
        .await));
    }
    tags.sort();
    let kept = tags[0];
    let article = id(&create_record_with(
        &client,
        &base_url,
        "ws_article",
        json!([scalar("name", "Article")]),
    )
    .await);
    let repository = repository(&pool);
    let write = |targets: Vec<Uuid>, replace: bool| {
        let repository = &repository;
        async move {
            let input = RelationshipMutation {
                relationships: vec![RelationshipTargets {
                    attribute_id: None,
                    attribute_code: Some("tags".to_owned()),
                    context_id: None,
                    target_record_ids: targets,
                }],
            };
            round_trips::measure("test:relationship_set", async {
                let values = repository
                    .mutate_relationships(article, input, replace, None)
                    .await
                    .unwrap();
                (values, round_trips::current_round_trips().unwrap())
            })
            .await
        }
    };
    let outcome = |values: &[api::model::AttributeValue]| -> Vec<(Uuid, bool)> {
        values
            .iter()
            .map(|value| (value.relationship_target_record_id.unwrap(), value.active))
            .collect()
    };

    let (added, add_round_trips) = write(tags.clone(), true).await;
    assert_eq!(
        outcome(&added),
        tags.iter().map(|tag| (*tag, true)).collect::<Vec<_>>()
    );
    assert_eq!(
        stored_targets(&pool, "attribute_values", article).await,
        tags
    );

    // Replacing the set with one it holds archives the others.
    let (removed, remove_round_trips) = write(vec![kept], true).await;
    assert_eq!(
        outcome(&removed),
        tags[1..]
            .iter()
            .map(|tag| (*tag, false))
            .collect::<Vec<_>>()
    );
    let archived_ids: Vec<Uuid> = removed.iter().map(|value| value.id).collect();
    let added_ids: Vec<Uuid> = added[1..].iter().map(|value| value.id).collect();
    assert_eq!(
        archived_ids, added_ids,
        "a removal answers the archived value"
    );
    assert_eq!(
        stored_targets(&pool, "attribute_values", article).await,
        [kept]
    );
    assert_eq!(
        stored_targets(&pool, "attribute_value_history", article).await,
        tags[1..]
    );

    // Removing a link that is not there changes nothing.
    let (unchanged, _) = write(tags[1..].to_vec(), false).await;
    assert!(unchanged.is_empty());

    println!(
        "round trips of a {TARGETS}-target relationship set: add {add_round_trips}, remove {remove_round_trips}"
    );
    assert!(
        add_round_trips <= MAX_RELATIONSHIP_SET_ROUND_TRIPS,
        "{add_round_trips}"
    );
    assert!(
        remove_round_trips <= MAX_RELATIONSHIP_SET_ROUND_TRIPS,
        "{remove_round_trips}"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn posting_an_order_costs_a_bounded_number_of_round_trips_per_line(pool: PgPool) {
    count_statements();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    for definition in [STOCK, ORDER, ORDER_LINE] {
        create_blueprint(&client, &base_url, definition).await;
    }
    let order = create_record_with(
        &client,
        &base_url,
        "ws_order",
        json!([scalar("number", "O-1"), scalar("status", "draft")]),
    )
    .await;
    for index in 0..LINES {
        let sku = format!("SKU-{index}");
        create_record_with(
            &client,
            &base_url,
            "ws_stock",
            json!([scalar("sku", sku.as_str())]),
        )
        .await;
        create_record_with(
            &client,
            &base_url,
            "ws_order_line",
            json!([
                relationship("order", &order),
                scalar("sku", sku.as_str()),
                scalar("quantity", 2)
            ]),
        )
        .await;
    }
    let repository = repository(&pool);
    let updated_at = sqlx::query_scalar("SELECT updated_at FROM records WHERE id = $1")
        .bind(id(&order))
        .fetch_one(&pool)
        .await
        .unwrap();
    let last_event: i64 = sqlx::query_scalar("SELECT max(sequence) FROM domain_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    tracing::info!(target: "write_set_round_trips", "=== POST START");
    let posted = round_trips::measure("test:post_order", async {
        repository
            .update_record_with_values_checked(
                id(&order),
                vec![NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some("status".to_owned()),
                    context_id: None,
                    value: json!("posted"),
                }],
                Vec::new(),
                Vec::new(),
                None,
                None,
                Some(updated_at),
            )
            .await
            .unwrap();
        round_trips::current_round_trips().unwrap()
    })
    .await;
    let balances: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attribute_values av JOIN attributes a ON a.id = av.attribute_id WHERE a.code = 'on_hand' AND av.active AND av.value_number = 2",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(balances, LINES as i64);
    // Every line announces its own update and its stock item's, before the
    // order announces the save that applied them.
    let updated: Vec<Uuid> = sqlx::query_scalar(
        "SELECT aggregate_id FROM domain_events WHERE sequence > $1 ORDER BY sequence",
    )
    .bind(last_event)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(updated.len(), 2 * LINES + 1);
    assert_eq!(updated.last(), Some(&id(&order)));
    let per_line = posted as f64 / LINES as f64;
    println!(
        "round trips of posting an order with {LINES} lines: {posted} ({per_line:.1} per line)"
    );
    assert!(per_line <= MAX_POSTED_LINE_ROUND_TRIPS, "{per_line:.1}");
    server.abort();
}

/// More records than one statement announces.
const PUBLISHED_RECORDS: i64 = 1_005;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_context_change_announces_every_record_it_unpublishes(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, TAG).await;
    let tag =
        id(&create_record_with(&client, &base_url, "ws_tag", json!([scalar("name", "Tag")])).await);
    let context = expect_status(
        client
            .post(format!("{base_url}/contexts"))
            .json(&json!({"code": "shop", "data": {}, "parent_id": DEFAULT_CONTEXT_ID}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    sqlx::query(
        "INSERT INTO records (id, workspace_id, blueprint_id, blueprint_version) SELECT gen_random_uuid(), workspace_id, blueprint_id, blueprint_version FROM records, generate_series(2, $2) WHERE id = $1",
    )
    .bind(tag)
    .bind(PUBLISHED_RECORDS)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO record_channel_publications (workspace_id, record_id, context_id, published_at, published_by_user_id) SELECT workspace_id, id, $1, now(), $2 FROM records",
    )
    .bind(id(&context))
    .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();

    expect_success(
        client
            .put(format!("{base_url}/contexts/{}", id(&context)))
            .json(&json!({"parent_id": DEFAULT_CONTEXT_ID, "data": {"note": "changed"}}))
            .send()
            .await
            .unwrap(),
    )
    .await;

    let published: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM record_channel_publications WHERE published_at IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(published, 0);
    let announced: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT aggregate_id) FROM domain_events WHERE event_type = 'record.unpublished.v1' AND payload->>'reason' = 'context_changed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(announced, PUBLISHED_RECORDS);
    server.abort();
}

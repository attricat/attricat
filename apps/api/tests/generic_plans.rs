//! Query plans must not depend on an average workspace. A prepared statement
//! switches to a generic plan after a few executions, and a generic plan
//! cannot see which workspace a parameter names: with one workspace far
//! larger than the rest it can be off by orders of magnitude for that one.

use crate::support;

use support::*;

use sqlx::Row;

const EXPLAINS: [(&str, &str); 2] = [
    (
        "attribute_values",
        "EXPLAIN (GENERIC_PLAN) SELECT v.id FROM attribute_values v WHERE v.workspace_id = $1 AND v.record_id = ANY($2)",
    ),
    (
        "attribute_value_history",
        "EXPLAIN (GENERIC_PLAN) SELECT v.id FROM attribute_value_history v WHERE v.workspace_id = $1 AND v.record_id = ANY($2)",
    ),
];

/// The lookup by workspace and record is served by an index on both columns;
/// one on the workspace alone reads every value of the workspace and filters
/// them.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn value_lookups_by_record_use_an_index_on_workspace_and_record(pool: sqlx::PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    // Small tables would be scanned whatever the indexes; rule that out so
    // the plan shows which index serves the predicate.
    sqlx::query("SET enable_seqscan = off")
        .execute(&mut *conn)
        .await
        .unwrap();
    for (table, explain) in EXPLAINS {
        // The simple protocol: a generic plan is explained without values.
        let plan: Vec<String> = sqlx::raw_sql(explain)
            .fetch_all(&mut *conn)
            .await
            .unwrap()
            .iter()
            .map(|row| row.get(0))
            .collect();
        assert!(
            plan.iter()
                .any(|line| line.contains("Index Cond") && line.contains("record_id = ANY")),
            "{table}: {plan:#?}"
        );
    }
}

/// Searches are planned for the workspace at hand on every call: their
/// statements are not kept prepared on the connection, so PostgreSQL never
/// reuses a generic plan for them.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sorted_searches_are_not_kept_as_prepared_statements(pool: PgPool) {
    // One connection, so the statements the server prepares are visible to
    // the check below.
    let single = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let (base_url, server) = start_server(single.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: plan_category
name: Plan category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#,
    )
    .await;
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: plan_item
name: Plan item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
  table:
    type: table
    columns:
      - {field: sku}
      - {field: category.name}
attributes:
  - code: sku
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: plan_category
    cardinality: one
"#,
    )
    .await;
    let category = create_record_with(
        &client,
        &base_url,
        "plan_category",
        json!([scalar("name", "Tools")]),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "plan_item",
        json!([scalar("sku", "A-1"), relationship("category", &category)]),
    )
    .await;
    // More executions than PostgreSQL plans individually before it
    // considers a generic plan.
    for _ in 0..8 {
        for field in ["sku", "category.name"] {
            let (status, body) = status_json(
                client
                    .post(format!("{base_url}/v1/records/search"))
                    .json(&json!({
                        "blueprint": {"code": "plan_item"},
                        "sort": {"field": field, "direction": "asc"},
                        "page": {"size": 25, "cursor": null},
                    }))
                    .send()
                    .await
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["items"].as_array().unwrap().len(), 1, "{body}");
        }
    }
    let prepared: Vec<String> = sqlx::query_scalar(
        "SELECT statement FROM pg_prepared_statements WHERE statement LIKE '%sort_target_id%' AND statement NOT LIKE '%pg_prepared_statements%'",
    )
    .fetch_all(&single)
    .await
    .unwrap();
    assert!(prepared.is_empty(), "{prepared:#?}");
    server.abort();
}

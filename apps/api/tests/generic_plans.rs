//! Query plans must not depend on an average workspace. A prepared statement
//! switches to a generic plan after a few executions, and a generic plan
//! cannot see which workspace a parameter names: with one workspace far
//! larger than the rest it can be off by orders of magnitude for that one.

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

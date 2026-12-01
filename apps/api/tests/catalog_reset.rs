use crate::{solution_packs::archive_with_sample_data, support};

use std::{collections::BTreeSet, time::Duration};

use api::{
    repository::{
        AttricatRepository, CATALOG_RESET_TABLES, CATALOG_SETTINGS, CatalogResetHandling, TaskError,
    },
    task_queue::{TaskInsert, TaskKind},
};
use support::*;

const RESET_PATH: &str = "/workspace/catalog-reset";
const PACK_PREFIX: &str = "demo";

async fn login_identifier(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT login_identifier FROM workspaces WHERE id = $1")
        .bind(bootstrap_workspace_id())
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(bootstrap_workspace_id())
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Rows of a workspace-scoped table that belong to the bootstrap workspace.
async fn workspace_rows(pool: &PgPool, table: &str) -> i64 {
    count(
        pool,
        &format!("SELECT count(*) FROM {table} WHERE workspace_id = $1"),
    )
    .await
}

async fn has_workspace_column(pool: &PgPool, table: &str) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM information_schema.columns WHERE table_schema = 'public' AND table_name = $1 AND column_name = 'workspace_id')",
    )
    .bind(table)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Plans and applies the sample pack with its sample records, returning the
/// plan's actions.
async fn apply_sample_pack(client: &Client, base_url: &str) -> Vec<Value> {
    let plan = expect_status(
        client
            .post(format!("{base_url}/solution-packs/plans?prefix={PACK_PREFIX}&blueprint_publication=publish&include_sample_data=true"))
            .header("content-type", "application/zstd")
            .body(archive_with_sample_data())
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    expect_status(
        client
            .post(format!(
                "{base_url}/solution-packs/plans/{}/apply",
                plan["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    plan["actions"].as_array().unwrap().clone()
}

async fn start_setup_server(pool: PgPool) -> (String, JoinHandle<()>) {
    start_server_with_config(pool, |state| state.setup_mode = true).await
}

async fn reset(client: &Client, base_url: &str, body: Value) -> reqwest::Response {
    client
        .post(format!("{base_url}{RESET_PATH}"))
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reset_wipes_the_catalog_and_the_same_pack_applies_again(pool: PgPool) {
    let (base_url, server) = start_setup_server(pool.clone()).await;
    let owner = authenticated_client();
    let confirm = login_identifier(&pool).await;

    let first_actions = apply_sample_pack(&owner, &base_url).await;
    expect_success(
        owner
            .patch(format!("{base_url}/workspace/tag-colors"))
            .json(&json!({"set": {"reviewed": "green"}}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    expect_success(
        owner
            .post(format!("{base_url}/contexts"))
            .json(&json!({"code": "pl", "data": {"language": "pl"}}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    // Settings a pack applies sit beside workspace preferences; the reset
    // removes only the former.
    sqlx::query("UPDATE workspaces SET settings = settings || $2::jsonb WHERE id = $1")
        .bind(bootstrap_workspace_id())
        .bind(json!({
            "agent": {"bulk_edits": "per_record", "bulk_edit_max_records": 50},
            "explore_navigation": [{"blueprint_code": "demo_gone", "section": "Sales"}],
            "explore_navigation_sections": ["Sales"],
            "extension_layout": {"version": 1, "outlets": {}},
        }))
        .execute(&pool)
        .await
        .unwrap();
    let settings_before: Value =
        sqlx::query_scalar("SELECT settings FROM workspaces WHERE id = $1")
            .bind(bootstrap_workspace_id())
            .fetch_one(&pool)
            .await
            .unwrap();
    let editor = member_with_role(&pool, EDITOR_ROLE_ID).await;
    let viewer = member_with_role(&pool, VIEWER_ROLE_ID).await;
    let admin = member_with_role(&pool, ADMIN_ROLE_ID).await;
    let kept_tables = [
        "workspace_memberships",
        "roles",
        "personal_api_tokens",
        "extension_installations",
        "event_consumers",
    ];
    let mut kept_before = Vec::new();
    for table in kept_tables {
        kept_before.push(workspace_rows(&pool, table).await);
    }
    let workspace_grants = count(
        &pool,
        "SELECT count(*) FROM role_grants WHERE workspace_id = $1 AND scope_type = 'workspace'",
    )
    .await;
    assert!(workspace_rows(&pool, "records").await > 0);
    assert!(workspace_rows(&pool, "audit_events").await > 0);
    assert!(workspace_rows(&pool, "domain_events").await > 0);

    // Only the owner may reset.
    for member in [admin, editor, viewer] {
        expect_status(
            reset(&client_for(member), &base_url, json!({"dry_run": true})).await,
            StatusCode::FORBIDDEN,
        )
        .await;
    }

    // A dry run reports what would go and changes nothing.
    let preview = expect_status(
        reset(&owner, &base_url, json!({"dry_run": true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(preview["dry_run"], true);
    assert_eq!(
        preview["deleted"]["records"],
        workspace_rows(&pool, "records").await
    );
    assert_eq!(preview["deleted"]["attribute_contexts"], 1);
    assert!(preview["deleted"]["blueprints"].as_i64().unwrap() > 0);
    assert!(workspace_rows(&pool, "blueprints").await > 0);

    for body in [json!({}), json!({"confirm": "someone-else.example"})] {
        expect_error(
            reset(&owner, &base_url, body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "catalog_reset_not_confirmed",
        )
        .await;
    }
    assert!(workspace_rows(&pool, "blueprints").await > 0);

    let summary = expect_status(
        reset(&owner, &base_url, json!({"confirm": confirm})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(summary["dry_run"], false);
    assert_eq!(summary["deleted"], preview["deleted"]);

    for (table, handling) in CATALOG_RESET_TABLES {
        if *handling != CatalogResetHandling::Wiped || !has_workspace_column(&pool, table).await {
            continue;
        }
        // The reset's own audit event starts the new log.
        let expected = i64::from(*table == "audit_events");
        assert_eq!(workspace_rows(&pool, table).await, expected, "{table}");
    }
    let audit: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events WHERE workspace_id = $1 AND action = 'attricat.workspace.catalog_reset.create_or_apply'",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit["catalog_reset"]["deleted"], summary["deleted"]);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM attribute_contexts WHERE workspace_id = $1 AND code = 'default'"
        )
        .await,
        1
    );
    assert_eq!(workspace_rows(&pool, "attribute_contexts").await, 1);
    let settings: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id = $1")
        .bind(bootstrap_workspace_id())
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut expected_settings = settings_before.as_object().unwrap().clone();
    for key in CATALOG_SETTINGS {
        assert!(expected_settings.remove(*key).is_some(), "{key}");
    }
    assert!(expected_settings.contains_key("agent"));
    assert!(expected_settings.contains_key("tag_colors"));
    assert_eq!(settings, Value::Object(expected_settings));
    for (table, before) in kept_tables.iter().zip(kept_before) {
        assert_eq!(workspace_rows(&pool, table).await, before, "{table}");
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM role_grants WHERE workspace_id = $1 AND scope_type = 'workspace'",
        )
        .await,
        workspace_grants
    );
    // Members keep their access.
    expect_success(
        client_for(viewer)
            .get(format!("{base_url}/workspace/tag-colors"))
            .send()
            .await
            .unwrap(),
    )
    .await;

    // The same archive, prefix and sample data apply as on a new workspace.
    let second_actions = apply_sample_pack(&owner, &base_url).await;
    assert_eq!(second_actions, first_actions);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM records WHERE workspace_id = $1 AND 'attricat.sample' = ANY(system_tags)"
        )
        .await,
        1
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reset_ends_the_lease_of_work_in_progress(pool: PgPool) {
    let (base_url, server) = start_setup_server(pool.clone()).await;
    let owner = authenticated_client();
    let repository = AttricatRepository::system(pool.clone());
    let task = |kind| TaskInsert {
        workspace_id: bootstrap_workspace_id(),
        kind,
        subject_id: Uuid::new_v4(),
        generation: 0,
        payload: json!({}),
        correlation_id: None,
        causation_id: None,
    };
    let mut transaction = pool.begin().await.unwrap();
    repository
        .enqueue_task(&mut transaction, task(TaskKind::RuleRunV1))
        .await
        .unwrap();
    repository
        .enqueue_task(&mut transaction, task(TaskKind::AgentRunV1))
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    let running = repository
        .claim_task_for_kinds("worker", Duration::from_secs(60), &[TaskKind::RuleRunV1])
        .await
        .unwrap()
        .unwrap();

    expect_status(
        reset(
            &owner,
            &base_url,
            json!({"confirm": login_identifier(&pool).await}),
        )
        .await,
        StatusCode::OK,
    )
    .await;

    // The worker's next heartbeat or outcome finds its lease gone, which
    // drops the handler without a retry.
    assert!(matches!(
        repository
            .heartbeat_task(
                running.id,
                &running.lease_owner,
                running.lease_token,
                Duration::from_secs(60)
            )
            .await,
        Err(TaskError::LeaseLost)
    ));
    assert!(matches!(
        repository
            .complete_task(running.id, &running.lease_owner, running.lease_token)
            .await,
        Err(TaskError::LeaseLost)
    ));
    // Agent runs keep their conversations, so their envelopes stay.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tasks WHERE workspace_id = $1 AND kind = 'agent_run.v1'"
        )
        .await,
        1
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reset_needs_setup_mode_but_its_dry_run_does_not(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let blueprint = create_blueprint(
        &owner,
        &base_url,
        "format_version: 1\ncode: product\nname: Product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [name]\nattributes:\n  - code: name\n    value_type: string\n",
    )
    .await;
    assert!(blueprint.is_object());
    let preview = expect_status(
        reset(&owner, &base_url, json!({"dry_run": true})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(preview["deleted"]["blueprints"], 1);
    expect_error(
        reset(
            &owner,
            &base_url,
            json!({"confirm": login_identifier(&pool).await}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "setup_mode_required",
    )
    .await;
    assert_eq!(workspace_rows(&pool, "blueprints").await, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn catalog_reset_classifies_every_table(pool: PgPool) {
    let schema: BTreeSet<String> = sqlx::query_scalar(
        "SELECT relname::text FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind IN ('r', 'p') AND NOT relispartition",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    let classified: BTreeSet<String> = CATALOG_RESET_TABLES
        .iter()
        .map(|(table, _)| (*table).to_owned())
        .collect();
    assert_eq!(
        schema.difference(&classified).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "classify new tables in CATALOG_RESET_TABLES (crates/repository/src/repository/catalog_reset.rs)"
    );
    assert_eq!(
        classified.difference(&schema).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "remove dropped tables from CATALOG_RESET_TABLES"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_pack_applied_after_a_reset_is_not_served_from_before_it(pool: PgPool) {
    let (base_url, server) = start_setup_server(pool.clone()).await;
    let owner = authenticated_client();
    let confirm = login_identifier(&pool).await;
    let first_id = || async {
        let (id,): (uuid::Uuid,) = sqlx::query_as(
            "SELECT id FROM blueprints WHERE kind = 'record' AND deleted_at IS NULL ORDER BY code LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        id
    };
    let revision = |id: uuid::Uuid| {
        let owner = owner.clone();
        let base_url = base_url.clone();
        async move {
            expect_success(
                owner
                    .get(format!("{base_url}/blueprints/{id}/versions/1"))
                    .send()
                    .await
                    .unwrap(),
            )
            .await
        }
    };
    apply_sample_pack(&owner, &base_url).await;
    let before = first_id().await;
    // Caches the published revision under its ID.
    revision(before).await;
    expect_status(
        reset(&owner, &base_url, json!({"confirm": confirm})).await,
        StatusCode::OK,
    )
    .await;
    apply_sample_pack(&owner, &base_url).await;

    // The re-applied blueprint has a new ID, so its revision is read afresh.
    let after = first_id().await;
    assert_ne!(after, before);
    let served = revision(after).await;
    let stored: Vec<(uuid::Uuid,)> =
        sqlx::query_as("SELECT id FROM attributes WHERE blueprint_id = $1 ORDER BY position")
            .bind(after)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        served["attributes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|attribute| attribute["id"].as_str().unwrap().parse().unwrap())
            .collect::<Vec<uuid::Uuid>>(),
        stored.into_iter().map(|(id,)| id).collect::<Vec<_>>()
    );
    server.abort();
}

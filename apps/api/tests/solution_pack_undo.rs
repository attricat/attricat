//! Undoing applied packs: the workspace is as it was before, its own work is
//! never removed unseen, and the same pack installs again.

use std::collections::BTreeMap;

use crate::{
    solution_pack_seeds::{
        apply, base_archive, create_plan, dependent_archive, sample_archive, seed_archive,
    },
    solution_packs::{archive_with_explore_navigation, workspace_settings::archive_with_lexicon},
    support,
};
use support::*;

const PLAN_QUERY: &str = "prefix=seed&blueprint_publication=publish";

/// Tables that keep the history of applying and undoing, and work queues.
const HISTORY_TABLES: &[&str] = &[
    "audit_events",
    "domain_events",
    "event_deliveries",
    "extension_operation_object_cleanup",
    "file_processing_jobs",
    "files",
    "tasks",
    "workspace_usage_changes",
];

/// How many rows every other workspace table holds, and the settings.
async fn workspace_state(pool: &PgPool) -> (BTreeMap<String, i64>, Value) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c JOIN information_schema.tables t USING (table_schema, table_name) WHERE c.table_schema='public' AND c.column_name='workspace_id' AND t.table_type='BASE TABLE' AND c.table_name NOT LIKE 'solution\\_pack\\_%' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut counts = BTreeMap::new();
    for table in tables {
        if HISTORY_TABLES.contains(&table.as_str()) {
            continue;
        }
        let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE workspace_id=$1"
        )))
        .bind(bootstrap_workspace_id())
        .fetch_one(pool)
        .await
        .unwrap();
        counts.insert(table, rows);
    }
    let settings = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(bootstrap_workspace_id())
        .fetch_one(pool)
        .await
        .unwrap();
    (counts, settings)
}

struct Workspace {
    client: Client,
    base_url: String,
    server: JoinHandle<()>,
}

impl Workspace {
    async fn start(pool: &PgPool) -> Self {
        let (base_url, server) = start_server(pool.clone()).await;
        Self {
            client: authenticated_client(),
            base_url,
            server,
        }
    }

    async fn install(&self, archive: Vec<u8>, query: &str) -> String {
        let plan: Value = create_plan(&self.client, &self.base_url, archive, query, &[])
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(plan["ready"], true, "{plan}");
        let application = apply(&self.client, &self.base_url, &plan).await;
        assert_eq!(application["state"], "completed", "{application}");
        application["id"].as_str().unwrap().to_owned()
    }

    fn undo_url(&self, application: &str) -> String {
        format!(
            "{}/solution-packs/applications/{application}/undo",
            self.base_url
        )
    }

    async fn preview(&self, application: &str) -> Value {
        let response = self
            .client
            .get(self.undo_url(application))
            .send()
            .await
            .unwrap();
        expect_status(response, StatusCode::OK).await
    }

    async fn confirm(&self, application: &str, preview: &Value) -> reqwest::Response {
        self.client
            .post(self.undo_url(application))
            .json(&json!({"fingerprint": preview["fingerprint"]}))
            .send()
            .await
            .unwrap()
    }

    async fn undo(&self, application: &str) -> Value {
        let preview = self.preview(application).await;
        assert_eq!(preview["blockers"], json!([]), "{preview}");
        expect_status(self.confirm(application, &preview).await, StatusCode::OK).await
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let response = self
            .client
            .post(format!("{}{path}", self.base_url))
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let text = response.text().await.unwrap();
        assert!(status.is_success(), "{path}: {status} {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }
}

fn blocker_kinds(preview: &Value) -> Vec<&str> {
    preview["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|blocker| blocker["kind"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn every_kind_of_pack_resource_is_removed_and_installs_again(pool: PgPool) {
    let workspace = Workspace::start(&pool).await;
    let sample_query = format!("{PLAN_QUERY}&include_sample_data=true");
    for (archive, query, records) in [
        (seed_archive(), PLAN_QUERY, 0),
        (sample_archive().0, sample_query.as_str(), 1),
        (archive_with_explore_navigation(), PLAN_QUERY, 0),
        (archive_with_lexicon(), PLAN_QUERY, 0),
    ] {
        // Settings a pack appends to may start out absent or empty.
        let first = workspace.install(archive.clone(), query).await;
        workspace.undo(&first).await;
        let before = workspace_state(&pool).await;
        let second = workspace.install(archive, query).await;
        assert_ne!(workspace_state(&pool).await, before);
        let undone = workspace.undo(&second).await;
        assert_eq!(undone["records"]["sample"], records, "{undone}");
        assert_eq!(undone["records"]["added_or_changed"], 0, "{undone}");
        assert_eq!(workspace_state(&pool).await, before);

        let application: Value = workspace
            .client
            .get(format!(
                "{}/solution-packs/applications/{second}",
                workspace.base_url
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(application["state"], "undone");
        expect_error(
            workspace.confirm(&second, &undone).await,
            StatusCode::CONFLICT,
            "solution_pack_already_undone",
        )
        .await;
    }
    workspace.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn records_added_since_are_counted_and_go_only_when_confirmed(pool: PgPool) {
    let workspace = Workspace::start(&pool).await;
    let before = workspace_state(&pool).await;
    let application = workspace.install(seed_archive(), PLAN_QUERY).await;
    let untouched = workspace.preview(&application).await;
    assert_eq!(untouched["records"]["added_or_changed"], 0);

    let add = |name: &'static str| {
        create_record_with(
            &workspace.client,
            &workspace.base_url,
            "seed_category",
            json!([scalar("name", name)]),
        )
    };
    let record = add("Mine").await;
    let record_id = record["id"].as_str().unwrap().to_owned();
    workspace
        .post(
            &format!("/v1/records/{record_id}/comments"),
            json!({"body": "Keep this one?"}),
        )
        .await;
    // What was confirmed no longer matches the workspace.
    expect_error(
        workspace.confirm(&application, &untouched).await,
        StatusCode::CONFLICT,
        "solution_pack_undo_changed",
    )
    .await;
    let preview = workspace.preview(&application).await;
    assert_eq!(preview["records"]["added_or_changed"], 1);

    // A record deleted earlier goes as well, without being counted.
    let deleted = add("Deleted").await;
    expect_success(
        workspace
            .client
            .delete(format!(
                "{}/records/{}",
                workspace.base_url,
                deleted["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let undone = workspace.undo(&application).await;
    assert_eq!(undone["records"]["added_or_changed"], 1);
    assert_eq!(workspace_state(&pool).await, before);
    let events: i64 = sqlx::query_scalar("SELECT count(*) FROM domain_events WHERE event_type='record.deleted.v1' AND aggregate_id=$1")
        .bind(record_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(events, 1, "integrations learn that the record is gone");
    let audited: Value = sqlx::query_scalar("SELECT metadata->'solution_pack_undo' FROM audit_events WHERE metadata ? 'solution_pack_undo'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(audited["fingerprint"], undone["fingerprint"]);
    workspace.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn work_outside_the_pack_that_uses_it_blocks_the_undo(pool: PgPool) {
    let workspace = Workspace::start(&pool).await;
    let application = workspace.install(seed_archive(), PLAN_QUERY).await;
    let order = workspace
        .post(
            "/blueprints",
            json!({"definition": "format_version: 1\ncode: order\nname: Order\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [name]\nattributes:\n  - code: name\n    value_type: string\n  - code: category\n    value_type: relationship\n    cardinality: one\n    target_blueprint: seed_category\n"}),
        )
        .await;
    let context: Uuid =
        sqlx::query_scalar("SELECT id FROM attribute_contexts WHERE code='seed_eu'")
            .fetch_one(&pool)
            .await
            .unwrap();
    workspace
        .post(
            "/contexts",
            json!({"code": "berlin", "data": {}, "parent_id": context}),
        )
        .await;
    let before = workspace_state(&pool).await;

    let preview = workspace.preview(&application).await;
    assert_eq!(blocker_kinds(&preview), ["blueprints", "contexts"]);
    assert_eq!(preview["blockers"][0]["items"], json!(["order"]), "{order}");
    let error = expect_error(
        workspace.confirm(&application, &preview).await,
        StatusCode::CONFLICT,
        "solution_pack_undo_blocked",
    )
    .await;
    assert_eq!(
        error["error"]["details"]["blockers"],
        json!(["blueprints", "contexts"])
    );
    assert_eq!(workspace_state(&pool).await, before);
    workspace.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_pack_others_build_on_stays_until_they_are_undone(pool: PgPool) {
    let workspace = Workspace::start(&pool).await;
    let before = workspace_state(&pool).await;
    let base = workspace
        .install(
            base_archive("1.3.0"),
            "prefix=base&blueprint_publication=publish",
        )
        .await;
    let shop = workspace
        .install(
            dependent_archive("^1.2"),
            "prefix=shop&blueprint_publication=publish",
        )
        .await;
    let preview = workspace.preview(&base).await;
    assert_eq!(
        blocker_kinds(&preview),
        ["solution_packs", "blueprints"],
        "{preview}"
    );
    assert_eq!(preview["blockers"][0]["items"], json!(["attricat.shop"]));
    workspace.undo(&shop).await;
    workspace.undo(&base).await;
    assert_eq!(workspace_state(&pool).await, before);
    workspace.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn undoing_needs_the_solution_pack_permission(pool: PgPool) {
    let workspace = Workspace::start(&pool).await;
    let application = workspace.install(seed_archive(), PLAN_QUERY).await;
    let viewer = client_for(member_with_role(&pool, VIEWER_ROLE_ID).await);
    for response in [
        viewer.get(workspace.undo_url(&application)).send().await,
        viewer
            .post(workspace.undo_url(&application))
            .json(&json!({"fingerprint": ""}))
            .send()
            .await,
    ] {
        assert_eq!(response.unwrap().status(), StatusCode::FORBIDDEN);
    }
    workspace.server.abort();
}

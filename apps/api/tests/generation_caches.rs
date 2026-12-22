//! Generation-keyed caches never serve state older than the generation a
//! request reads: each change below is visible to the very next request.

use crate::support;

use std::time::Duration;

use api::{
    repository::AttricatRepository, rule_runtime, task_queue::TaskKind, task_worker::TaskOutcome,
};
use support::*;

async fn drain_rule_tasks(pool: &PgPool) {
    let repository = AttricatRepository::new(pool.clone(), BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let handler = rule_runtime::task_handler(repository.clone());
    for _ in 0..50 {
        let Some(task) = repository
            .claim_task("generation-test", Duration::from_secs(30))
            .await
            .unwrap()
        else {
            return;
        };
        if task.kind == TaskKind::RuleRunV1
            && let TaskOutcome::Reschedule { .. } = handler.handle(task.clone()).await.unwrap()
        {
            repository
                .reschedule_task_at(
                    task.id,
                    &task.lease_owner,
                    task.lease_token,
                    chrono::Utc::now() - chrono::Duration::seconds(1),
                )
                .await
                .unwrap();
            continue;
        }
        repository
            .complete_task(task.id, &task.lease_owner, task.lease_token)
            .await
            .unwrap();
    }
}

const DEFINITION: &str = r#"format_version: 1
code: generation_item
name: Generation item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#;

async fn send(request: reqwest::RequestBuilder) -> (StatusCode, Value) {
    let response = request.send().await.unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn published_versions_contexts_and_rules_apply_to_the_next_request(pool: PgPool) {
    AttricatRepository::system(pool.clone())
        .ensure_builtin_permissions()
        .await
        .unwrap();
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base, DEFINITION).await;
    let blueprint_id = blueprint["blueprint"]["id"].as_str().unwrap().to_owned();

    // The latest published revision by code.
    let (status, latest) =
        send(client.get(format!("{base}/blueprints/by-code/generation_item"))).await;
    assert_eq!(status, StatusCode::OK, "{latest}");
    assert_eq!(latest["blueprint"]["version"], 1);
    let (status, draft) = send(
        client
            .post(format!("{base}/blueprints/{blueprint_id}/versions"))
            .json(&json!({ "definition": DEFINITION.replace("Generation item", "Generation item v2") })),
    )
    .await;
    assert!(status.is_success(), "{draft}");
    let (status, latest) =
        send(client.get(format!("{base}/blueprints/by-code/generation_item"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        latest["blueprint"]["version"], 1,
        "a draft is not published"
    );
    let (status, published) = send(client.post(format!(
        "{base}/blueprints/{blueprint_id}/versions/2/publish"
    )))
    .await;
    assert!(status.is_success(), "{published}");
    let (status, latest) =
        send(client.get(format!("{base}/blueprints/by-code/generation_item"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(latest["blueprint"]["version"], 2);
    assert_eq!(latest["blueprint"]["name"], "Generation item v2");

    // A record written before and after a new context exists.
    let record = create_record(&client, &base, &blueprint).await;
    let record_id = record["id"].as_str().unwrap().to_owned();
    let update = |values: Value| {
        client
            .put(format!("{base}/records/{record_id}"))
            .json(&json!({ "values": values }))
    };
    let (status, body) = send(update(json!([
        { "kind": "scalar", "attribute_code": "title", "value": "First" }
    ])))
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, context) = send(
        client
            .post(format!("{base}/contexts"))
            .json(&json!({ "code": "generation-fr", "data": {} })),
    )
    .await;
    assert!(status.is_success(), "{context}");
    let (status, body) = send(update(json!([
        { "kind": "scalar", "attribute_code": "title", "context_id": context["id"], "value": "Premier" }
    ])))
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a new context is usable at once: {body}"
    );
    assert_eq!(
        body["projections"]["preview"]["generation-fr"]["title"],
        "Premier"
    );

    // An enforcing rule enabled after writes applies to the next write.
    let (status, body) = send(update(json!([
        { "kind": "scalar", "attribute_code": "price", "value": 5 }
    ])))
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, rule) = send(client.post(format!("{base}/rules")).json(&json!({
        "blueprint_id": blueprint_id,
        "context_id": null,
        "definition": "format_version: 1\ncode: price-positive\nname: price-positive\nseverity: error\ntriggers:\n  - type: manual\npredicate:\n  type: compare\n  attribute_code: price\n  op: gte\n  value: 0\nenforcement:\n  on_save: true",
    })))
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rule}");
    let rule_id = rule["id"].as_str().unwrap();
    // An enforcing rule needs a completed dry run before it is enabled.
    let (status, body) = send(
        client
            .post(format!("{base}/rules/{rule_id}/run-now"))
            .json(&json!({"dry_run": true, "idempotency_key": "preview"})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    drain_rule_tasks(&pool).await;
    let (status, body) = send(
        client
            .post(format!("{base}/rules/{rule_id}/enable"))
            .json(&json!({})),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let (status, body) = send(update(json!([
        { "kind": "scalar", "attribute_code": "price", "value": -2 }
    ])))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "rule_violation", "{body}");

    // Disabling it lifts the check for the next write.
    let (status, body) = send(
        client
            .post(format!("{base}/rules/{rule_id}/disable"))
            .json(&json!({})),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let (status, body) = send(update(json!([
        { "kind": "scalar", "attribute_code": "price", "value": -3 }
    ])))
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_database_identity_is_created_once(pool: PgPool) {
    let repository = AttricatRepository::system(pool.clone());
    let first = repository.ensure_database_identity().await.unwrap();
    assert_eq!(repository.ensure_database_identity().await.unwrap(), first);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn revoked_workspace_access_applies_to_the_next_request(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let readers = create_role(&pool, "generation_readers", &["blueprints.read"]).await;
    let (user, membership) = add_workspace_user(&pool).await;
    let grant = grant_role(&pool, membership, readers, GrantScope::Workspace).await;
    let client = client_for(user);
    let list = || async { send(client.get(format!("{base}/blueprints"))).await.0 };
    // The second request is served from the cached workspace permissions.
    assert_eq!(list().await, StatusCode::OK);
    assert_eq!(list().await, StatusCode::OK);

    // Editing the role's permissions.
    let set_permissions = |permissions: &[&str]| {
        owner
            .put(format!("{base}/workspace/roles/{readers}"))
            .json(&json!({ "code": "generation_readers", "permissions": permissions }))
    };
    let (status, body) = send(set_permissions(&["contexts.read"])).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(list().await, StatusCode::FORBIDDEN);
    let (status, body) = send(set_permissions(&["blueprints.read"])).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(list().await, StatusCode::OK);

    // Revoking the grant.
    let (status, body) = send(owner.delete(format!(
        "{base}/workspace/members/{membership}/grants/{grant}"
    )))
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(list().await, StatusCode::FORBIDDEN);

    // Deactivating the membership.
    grant_role(&pool, membership, readers, GrantScope::Workspace).await;
    assert_eq!(list().await, StatusCode::OK);
    assert_eq!(list().await, StatusCode::OK);
    let (status, body) = send(
        owner
            .put(format!("{base}/workspace/members/{membership}"))
            .json(&json!({ "state": "inactive" })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(list().await, StatusCode::FORBIDDEN);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn explore_navigation_writes_and_publications_apply_to_the_next_request(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let colored = format!("{DEFINITION}\ncolor: teal\n");
    let blueprint = create_blueprint(&client, &base, &colored).await;
    assert_eq!(blueprint["blueprint"]["color"], "teal");
    let blueprint_id = blueprint["blueprint"]["id"].as_str().unwrap().to_owned();
    let sidebar = || async {
        let (status, body) = send(client.get(format!("{base}/workspace/navigation/sidebar"))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["items"].clone()
    };
    // With no shortcuts configured, the sidebar lists every published
    // record blueprint the Explorer lists, and leaves out unlisted ones.
    let unlisted = DEFINITION
        .replace("generation_item", "generation_line")
        .replace(
            "views:\n",
            "views:\n  explorer:\n    type: explorer\n    listed: false\n",
        );
    create_blueprint(&client, &base, &unlisted).await;
    let default = json!([{ "blueprint_code": "generation_item", "blueprint_name": "Generation item", "color": "teal" }]);
    assert_eq!(sidebar().await, default);
    assert_eq!(sidebar().await, default);

    let (status, body) = send(
        client
            .put(format!("{base}/workspace/navigation"))
            .json(&json!({ "explore_navigation": [{ "blueprint_code": "generation_item" }] })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(sidebar().await[0]["blueprint_name"], "Generation item");

    assert_eq!(sidebar().await[0]["color"], "teal");
    // A newly published revision renames the entry and resets the tile color.
    let (status, body) = send(
        client
            .post(format!("{base}/blueprints/{blueprint_id}/versions"))
            .json(&json!({ "definition": DEFINITION.replace("Generation item", "Generation item v2") })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(sidebar().await[0]["blueprint_name"], "Generation item");
    let (status, body) = send(client.post(format!(
        "{base}/blueprints/{blueprint_id}/versions/2/publish"
    )))
    .await;
    assert!(status.is_success(), "{body}");
    assert_eq!(sidebar().await[0]["blueprint_name"], "Generation item v2");
    assert!(sidebar().await[0].get("color").is_none());
    server.abort();
}

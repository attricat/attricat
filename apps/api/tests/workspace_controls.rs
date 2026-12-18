//! The operator's per-workspace controls: the operator API that sets them,
//! and the agent switch. The extension allowlist's refusals and runtime stop
//! are in `extensions/allowlist.rs`.

use crate::support;
use std::{sync::Arc, time::Duration};

use api::{
    http::{AppState, OperatorToken},
    repository::{AttricatRepository, ProviderSnapshot, WorkspaceControls},
    states::AgentRunStatus,
    task_queue::TaskKind,
};
use support::*;

const OPERATOR_SECRET: &str = "operator-test-token-with-enough-bytes";

fn with_operator_token(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

async fn start_operator_server(pool: &PgPool) -> (String, JoinHandle<()>) {
    start_configured_session_server(
        pool.clone(),
        Arc::new(TestMailDelivery::default()),
        with_operator_token,
    )
    .await
}

fn controls_url(base_url: &str, workspace: Uuid) -> String {
    format!("{base_url}/operator/workspaces/{workspace}/controls")
}

async fn put_controls(base_url: &str, workspace: Uuid, body: &Value) -> reqwest::Response {
    Client::new()
        .put(controls_url(base_url, workspace))
        .bearer_auth(OPERATOR_SECRET)
        .json(body)
        .send()
        .await
        .unwrap()
}

async fn get_controls(base_url: &str, workspace: Uuid) -> reqwest::Response {
    Client::new()
        .get(controls_url(base_url, workspace))
        .bearer_auth(OPERATOR_SECRET)
        .send()
        .await
        .unwrap()
}

fn agents_off() -> WorkspaceControls {
    WorkspaceControls {
        extension_allowlist: None,
        agents_enabled: false,
        demo: false,
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_workspace_starts_without_an_allowlist_and_with_agents_on(pool: PgPool) {
    let (base_url, server) = start_operator_server(&pool).await;
    let response = get_controls(&base_url, bootstrap_workspace_id()).await;
    assert_eq!(
        expect_status(response, StatusCode::OK).await,
        json!({"extension_allowlist": null, "agents_enabled": true, "demo": false})
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_operator_replaces_controls_and_they_are_audited(pool: PgPool) {
    let (base_url, server) = start_operator_server(&pool).await;
    let workspace = bootstrap_workspace_id();
    let body = json!({
        "extension_allowlist": ["acme.two", "acme.one", "acme.two"],
        "agents_enabled": false,
        "demo": false,
    });
    let expected = json!({
        "extension_allowlist": ["acme.one", "acme.two"],
        "agents_enabled": false,
        "demo": false,
    });
    let response = put_controls(&base_url, workspace, &body).await;
    assert_eq!(expect_status(response, StatusCode::OK).await, expected);
    // Repeating the request changes nothing and audits nothing more.
    let response = put_controls(&base_url, workspace, &body).await;
    assert_eq!(expect_status(response, StatusCode::OK).await, expected);
    let response = get_controls(&base_url, workspace).await;
    assert_eq!(expect_status(response, StatusCode::OK).await, expected);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_events WHERE action = 'workspace.controls.update'",
        )
        .await,
        1
    );

    let response = put_controls(
        &base_url,
        workspace,
        &json!({"extension_allowlist": null, "agents_enabled": true, "demo": false}),
    )
    .await;
    assert_eq!(
        expect_status(response, StatusCode::OK).await,
        json!({"extension_allowlist": null, "agents_enabled": true, "demo": false})
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn controls_requests_are_checked(pool: PgPool) {
    let (base_url, server) = start_operator_server(&pool).await;
    let workspace = bootstrap_workspace_id();
    // Every field is required, so leaving one out cannot reset it.
    for body in [
        json!({"agents_enabled": false, "demo": false}),
        json!({"extension_allowlist": null, "demo": false}),
        json!({"extension_allowlist": null, "agents_enabled": true}),
        json!({"extension_allowlist": null, "agents_enabled": true, "demo": false, "other": 1}),
    ] {
        let response = put_controls(&base_url, workspace, &body).await;
        assert!(response.status().is_client_error(), "{body}");
    }
    let response = put_controls(
        &base_url,
        workspace,
        &json!({"extension_allowlist": ["not an id"], "agents_enabled": true, "demo": false}),
    )
    .await;
    expect_error(response, StatusCode::UNPROCESSABLE_ENTITY, "invalid_input").await;
    let too_many: Vec<String> = (0..=api::repository::MAX_EXTENSION_ALLOWLIST_ENTRIES)
        .map(|index| format!("acme.e{index}"))
        .collect();
    let response = put_controls(
        &base_url,
        workspace,
        &json!({"extension_allowlist": too_many, "agents_enabled": true, "demo": false}),
    )
    .await;
    expect_error(response, StatusCode::UNPROCESSABLE_ENTITY, "invalid_input").await;

    let unknown = Uuid::new_v4();
    let body = json!({"extension_allowlist": null, "agents_enabled": true, "demo": false});
    expect_error(
        put_controls(&base_url, unknown, &body).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    expect_error(
        get_controls(&base_url, unknown).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let response = Client::new()
        .get(controls_url(&base_url, workspace))
        .bearer_auth("wrong-operator-token")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn controls_of_one_workspace_leave_another_alone(pool: PgPool) {
    let (base_url, server) = start_operator_server(&pool).await;
    let other = Uuid::new_v4();
    let response = Client::new()
        .put(format!("{base_url}/operator/workspaces/{other}"))
        .bearer_auth(OPERATOR_SECRET)
        .json(&json!({
            "name": "Other",
            "login_identifier": "other.example",
            "owner_email": "other-owner@example.test",
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let response = put_controls(
        &base_url,
        other,
        &json!({"extension_allowlist": [], "agents_enabled": false, "demo": false}),
    )
    .await;
    expect_status(response, StatusCode::OK).await;
    let response = get_controls(&base_url, bootstrap_workspace_id()).await;
    assert_eq!(
        expect_status(response, StatusCode::OK).await,
        json!({"extension_allowlist": null, "agents_enabled": true, "demo": false})
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_routes_answer_agents_disabled_while_agents_are_off(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    // On by default: the route works and the session says so.
    let response = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Before"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let session = get_json(&client, format!("{base_url}/auth/session")).await;
    assert_eq!(session["agents_enabled"], true);
    assert_eq!(session["capabilities"]["agents_run"], true);

    AttricatRepository::system(pool.clone())
        .set_operator_workspace_controls(bootstrap_workspace_id(), agents_off())
        .await
        .unwrap();

    let conversation = Uuid::new_v4();
    let requests = [
        client
            .post(format!("{base_url}/agent/conversations"))
            .json(&json!({"title": "After"})),
        client.get(format!("{base_url}/agent/conversations/search")),
        client
            .post(format!(
                "{base_url}/agent/conversations/{conversation}/messages"
            ))
            .json(&json!({"content": "Hello"})),
        client.get(format!("{base_url}/agent/approvals")),
        client
            .post(format!("{base_url}/agent/smart-fill"))
            .json(&json!({})),
    ];
    for request in requests {
        expect_error(
            request.send().await.unwrap(),
            StatusCode::FORBIDDEN,
            "agents_disabled",
        )
        .await;
    }
    let session = get_json(&client, format!("{base_url}/auth/session")).await;
    assert_eq!(session["agents_enabled"], false);
    // The web app hides agent entry points by this capability.
    assert_eq!(session["capabilities"]["agents_run"], false);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_queued_agent_run_does_not_start_while_agents_are_off(pool: PgPool) {
    // Starting a server seeds the bootstrap owner the run belongs to.
    let (_, server) = start_server(pool.clone()).await;
    let repository = AttricatRepository::new(pool.clone(), bootstrap_workspace_id());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "Queued")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            ProviderSnapshot::chat_completions("http://127.0.0.1:1/v1", "test"),
        )
        .await
        .unwrap();
    repository
        .set_operator_workspace_controls(bootstrap_workspace_id(), agents_off())
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds("worker-a", Duration::from_secs(60), &[TaskKind::AgentRunV1])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.subject_id, run.id);

    assert!(
        repository
            .for_task(&task)
            .claim_queued_agent_run(run.id)
            .await
            .unwrap()
            .is_none()
    );
    let run = repository.get_agent_run(run.id).await.unwrap();
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("agents_disabled"));
    server.abort();
}

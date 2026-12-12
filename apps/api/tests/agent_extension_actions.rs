//! Extension actions the agent runs (`agent.actions`): a command action
//! through the run loop, its approval and the production Wasmtime runtime,
//! and an operation action that starts a background run.

use crate::support;

use std::sync::{Arc, Mutex};

use api::{
    agent_tools::{ToolError, execute_read},
    agents::AgentProviderConfig,
    extension_actions::{self, LIST_TOOL, RUN_STATUS_TOOL, RUN_TOOL},
    repository::{ApprovalDecision, AttricatRepository},
    states::{AgentRunStatus, AgentToolCallState},
    storage::{FakeObjectStore, ObjectStore},
};
use axum::{Router, routing::post};
use support::*;
use tokio::{net::TcpListener, task::JoinHandle};

const COMMANDS: &str = "acme.agent-commands";
const COMMAND_PERMISSIONS: &[&str] = &[
    "client.commands",
    "client.explorer_bulk_action",
    "agent.actions",
];
const OPERATIONS: &str = "acme.agent-operations";
const OPERATION_PERMISSIONS: &[&str] = &[
    "attricat.read",
    "attricat.annotations.write",
    "artifacts.write",
    "client.explorer_row_action",
    "client.action_dialog",
    "client.operations.start",
    "agent.actions",
];
const BLUEPRINT: &str = r#"
format_version: 1
code: agent_action_item
name: Agent action item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    extensions: [acme.agent-commands/check, acme.agent-operations/row, acme.agent-operations/summarize-now]
attributes:
  - code: title
    value_type: string
"#;
/// The same attributes, with no view that places the actions.
const UNPLACED_BLUEPRINT: &str = r#"
format_version: 1
code: agent_unplaced_item
name: Agent unplaced item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#;

fn owner() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

fn command_archive() -> Vec<u8> {
    let component = build_test_component(
        "attricat-command-test-component",
        "command-test.component.wasm",
    );
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Formulas",
        "version": "1.0.0",
        "description": "agent action command test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": COMMANDS, "host_api": "^1.3"},
        // Optional, so a workspace can withdraw the agent alone.
        "permissions": &COMMAND_PERMISSIONS[..2],
        "optional_permissions": &COMMAND_PERMISSIONS[2..],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {
            "commands": [{
                "id": "probe", "handler": "probe",
                "request_schema": {"type": "object"},
                "response_schema": {"type": "object"}
            }]
        },
        "ui": [{
            "id": "check", "version": 1, "kind": "action", "outlet": "explorer_bulk_action",
            "view": "table", "title": "Check formulas", "invoke": {"command": "probe"},
            "confirm": {"message": "Check the selected records?"}
        }]
    }))
    .unwrap();
    tar_zst(&[("manifest.json", &manifest), ("server.wasm", &component)])
}

fn operation_archive() -> Vec<u8> {
    let component = build_test_component(
        "attricat-interactive-test-component",
        "interactive-test.component.wasm",
    );
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Summaries",
        "version": "1.0.0",
        "description": "agent action operation test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": OPERATIONS, "host_api": ">=1.0.0, <2.0.0"},
        "permissions": OPERATION_PERMISSIONS,
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [
            {"id": "server", "kind": "server_wasm", "path": "server.wasm"},
            {"id": "client", "kind": "client_frame", "path": "client.js"}
        ],
        "server": {"operations": [{
            "id": "summarize", "handler": "summarize",
            "request_schema": {"type": "object", "required": ["template"], "properties": {"template": {"type": "string"}}, "additionalProperties": false},
            "max_request_bytes": 1024, "max_checkpoint_bytes": 8192,
            "interactive": {"version": 1, "max_selection": 50}
        }]},
        "ui": [
            {"id": "bulk", "version": 1, "kind": "dialog", "artifact": "client", "outlet": "action_dialog", "title": "Bulk"},
            {"id": "row", "version": 1, "kind": "action", "outlet": "explorer_row_action", "view": "table", "title": "Summarize…", "invoke": {"dialog": "bulk"}},
            {"id": "summarize-now", "version": 1, "kind": "action", "outlet": "explorer_row_action", "view": "table", "title": "Summarize now",
             "invoke": {"operation": {"id": "summarize", "input": {"template": "summary"}}}, "when": {"requires_write": true}}
        ]
    }))
    .unwrap();
    tar_zst(&[
        ("manifest.json", &manifest),
        ("server.wasm", &component),
        ("client.js", b"export const mount = () => {};"),
    ])
}

fn coded(error: ToolError) -> &'static str {
    match error {
        ToolError::Coded { code, .. } => code,
        other => panic!("expected a coded tool error, got {other}"),
    }
}

/// An OpenAI-compatible provider that calls `run_extension_action` with
/// `arguments` once, then answers in plain text. It records what it was sent.
async fn scripted_provider(arguments: Value) -> (String, JoinHandle<()>, Arc<Mutex<Vec<Value>>>) {
    let received = Arc::new(Mutex::new(Vec::new()));
    let recorded = received.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    let first = {
                        let mut received = recorded.lock().unwrap();
                        received.push(request);
                        received.len() == 1
                    };
                    let delta = if first {
                        json!({"tool_calls":[{"index":0,"id":"call_action","type":"function","function":{"name":RUN_TOOL,"arguments":arguments.to_string()}}]})
                    } else {
                        json!({"content":"Done."})
                    };
                    let body = format!(
                        "data: {}\n\ndata: [DONE]\n\n",
                        json!({"choices":[{"delta":delta}]})
                    );
                    async move {
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(body))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    (format!("http://{address}/v1"), server, received)
}

fn provider_config(provider: &str) -> AgentProviderConfig {
    AgentProviderConfig::from_values(
        |name| (name == "LLM_BASE_URL").then(|| provider.to_owned()),
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_approved_command_action_runs_as_the_app_would_run_it(pool: PgPool) {
    // Starting the server seeds the workspace owner the agent acts for.
    let (_, server) = start_server(pool.clone()).await;
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    let fake_store = Arc::new(FakeObjectStore::available());
    let store: Arc<dyn ObjectStore> = fake_store.clone();
    let release = install_extension(
        &repository,
        fake_store,
        COMMANDS,
        &command_archive(),
        COMMAND_PERMISSIONS,
    )
    .await;
    let blueprint = published_blueprint(&repository, BLUEPRINT).await;
    let desk = titled_record(&repository, blueprint, "Desk").await;
    let chair = titled_record(&repository, blueprint, "Chair").await;

    // The agent sees the action the Explorer would offer for the selection.
    let listed = execute_read(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        LIST_TOOL,
        json!({"record_ids": [desk, chair]}),
    )
    .await
    .unwrap();
    assert_eq!(
        listed,
        json!({"blueprint_code": "agent_action_item", "record_count": 2, "items": [{
            "extension_id": COMMANDS, "extension_name": "Formulas", "action_id": "check",
            "title": "Check formulas", "invokes": "command", "runnable": true,
            "confirmation": "Check the selected records?"
        }]})
    );

    // Proposing it stops for approval, summarized for the approver.
    let (provider, provider_server, calls) = scripted_provider(json!({
        "extension_id": COMMANDS, "action_id": "check", "record_ids": [desk, chair]
    }))
    .await;
    let config = provider_config(&provider);
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let conversation = repository
        .create_conversation(Some(owner()), "actions")
        .await
        .unwrap();
    repository
        .set_conversation_language(conversation.id, "pl")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(conversation.id, owner(), config.snapshot())
        .await
        .unwrap();
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();
    let pending = repository
        .pending_agent_tool_calls(Some(conversation.id))
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].change_summary.as_deref(),
        Some(
            "Run \"Check formulas\" (extension Formulas) on 2 agent_action_item records. The extension asks: \"Check the selected records?\""
        )
    );
    // The approved arguments are the host's resolution, pinned to the release.
    assert_eq!(pending[0].arguments["release_id"], json!(release));
    assert_eq!(pending[0].arguments["invokes"], "command");

    // Approved, the command receives the action context in the user's
    // language and its notification returns to the agent.
    repository
        .decide_tool_call(pending[0].id, owner(), ApprovalDecision::Approve)
        .await
        .unwrap();
    api::agent_runner::resume(
        &repository,
        &client,
        &store,
        &extension_runtime(&store),
        run.id,
    )
    .await
    .unwrap();
    let messages = repository
        .conversation_messages(conversation.id)
        .await
        .unwrap();
    let result = messages
        .iter()
        .find(|message| message.role == "tool")
        .unwrap();
    assert_eq!(
        result.content["result"],
        json!({"ran": true, "notification": {
            "message": "Checked 2 via explorer_bulk_action", "severity": "success"
        }})
    );
    assert_eq!(calls.lock().unwrap().len(), 2, "the agent saw the result");
    assert_eq!(
        repository.get_agent_run(run.id).await.unwrap().status,
        AgentRunStatus::Completed
    );

    // An action no view of the records' blueprint places is not offered.
    let unplaced_blueprint = published_blueprint(&repository, UNPLACED_BLUEPRINT).await;
    let unplaced = titled_record(&repository, unplaced_blueprint, "Lamp").await;
    let error = extension_actions::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"extension_id": COMMANDS, "action_id": "check", "record_ids": [unplaced]}),
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "extension_action_unavailable");
    // Nor do records of two blueprints share an action.
    let error = extension_actions::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"extension_id": COMMANDS, "action_id": "check", "record_ids": [desk, unplaced]}),
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "extension_action_unavailable");

    // Without the grant the extension's actions are the app's alone.
    repository
        .revoke_extension_grant(COMMANDS, "capability", "agent.actions")
        .await
        .unwrap();
    let listed = execute_read(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        LIST_TOOL,
        json!({"record_ids": [desk]}),
    )
    .await
    .unwrap();
    assert_eq!(listed["items"], json!([]));
    let error = extension_actions::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"extension_id": COMMANDS, "action_id": "check", "record_ids": [desk]}),
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "extension_action_unavailable");
    provider_server.abort();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_operation_action_starts_a_run_the_agent_can_follow(pool: PgPool) {
    // Starting the server seeds the workspace owner the agent acts for.
    let (_, server) = start_server(pool.clone()).await;
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    let fake_store = Arc::new(FakeObjectStore::available());
    let store: Arc<dyn ObjectStore> = fake_store.clone();
    install_extension(
        &repository,
        fake_store,
        OPERATIONS,
        &operation_archive(),
        OPERATION_PERMISSIONS,
    )
    .await;
    let blueprint = published_blueprint(&repository, BLUEPRINT).await;
    let desk = titled_record(&repository, blueprint, "Desk").await;

    // A dialog action is listed, so the agent can point at it, but not run.
    let listed = execute_read(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        LIST_TOOL,
        json!({"record_ids": [desk]}),
    )
    .await
    .unwrap();
    let runnable = |action: &str| {
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["action_id"] == action)
            .unwrap()["runnable"]
            .clone()
    };
    assert_eq!(runnable("row"), false);
    assert_eq!(runnable("summarize-now"), true);
    let error = extension_actions::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"extension_id": OPERATIONS, "action_id": "row", "record_ids": [desk]}),
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "extension_action_not_runnable");

    // The operation action resolves, and a resolved action cannot be
    // smuggled in as a proposal.
    let resolved = extension_actions::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"extension_id": OPERATIONS, "action_id": "summarize-now", "record_ids": [desk]}),
    )
    .await
    .unwrap();
    assert_eq!(resolved["invokes"], "operation");
    assert_eq!(resolved["record_name"], "Desk");
    assert!(
        extension_actions::resolve(
            &repository,
            owner(),
            bootstrap_workspace_id(),
            resolved.clone()
        )
        .await
        .is_err()
    );

    // Approved, it starts one background run however often it is retried.
    let config = provider_config("http://127.0.0.1:1/v1");
    let conversation = repository
        .create_conversation(Some(owner()), "actions")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(conversation.id, owner(), config.snapshot())
        .await
        .unwrap();
    let call = repository
        .create_agent_tool_call(
            run.id,
            Some("provider-call"),
            RUN_TOOL,
            resolved,
            Some("Run \"Summarize now\""),
            AgentToolCallState::PendingApproval,
        )
        .await
        .unwrap();
    let extensions = extension_runtime(&store);
    let mut runs = Vec::new();
    for _ in 0..2 {
        let started = extension_actions::execute(
            &repository,
            &extensions,
            owner(),
            bootstrap_workspace_id(),
            &call,
            None,
        )
        .await
        .unwrap();
        assert_eq!(started["started"], true);
        runs.push(started["run_id"].clone());
    }
    assert_eq!(runs[0], runs[1]);

    // The agent reads the run it started; nobody else's agent does.
    let status = execute_read(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        RUN_STATUS_TOOL,
        json!({"run_id": runs[0]}),
    )
    .await
    .unwrap();
    assert_eq!(status["status"], "queued");
    assert_eq!(status["operation_id"], "summarize");
    assert_eq!(status["selection_count"], 1);
    let stranger = member_with_role(&pool, OWNER_ROLE_ID).await;
    assert!(
        execute_read(
            &repository,
            stranger,
            bootstrap_workspace_id(),
            RUN_STATUS_TOOL,
            json!({"run_id": runs[0]}),
        )
        .await
        .is_err()
    );
    server.abort();
}

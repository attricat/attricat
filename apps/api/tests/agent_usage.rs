//! Agent usage metering: runs, model calls, tokens and tool calls per
//! workspace and month, the operator's token budget, and owners' warnings.

use crate::support;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use api::{
    agent_provider::OpenAiCompatibleClient,
    agents::AgentProviderConfig,
    http::{AppState, OperatorToken},
    repository::{AttricatRepository, ErrorCode, RepositoryError},
    storage::{FakeObjectStore, ObjectStore},
};
use axum::{Router, body::Bytes, http::header, routing::post};
use support::*;

const OPERATOR_SECRET: &str = "operator-usage-test-token-with-enough-bytes";
const MODEL: &str = "usage-test-model";
const TOKEN_BUDGET_KIND: &str = "agent.token_budget";

/// A stand-in model that answers each request with the next scripted reply
/// and keeps the request bodies.
struct ScriptedProvider {
    address: std::net::SocketAddr,
    requests: Arc<Mutex<Vec<Value>>>,
    server: JoinHandle<()>,
}

enum Reply {
    /// A streamed Chat Completions reply, as server-sent event data.
    Stream(Vec<Value>),
    /// A reply that is not streamed.
    Json(Value),
    Status(StatusCode),
}

impl ScriptedProvider {
    async fn start(replies: Vec<Reply>) -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let replies = Arc::new(Mutex::new(VecDeque::from(replies)));
        let recorded = requests.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |body: Bytes| {
                let recorded = recorded.clone();
                let replies = replies.clone();
                async move {
                    recorded
                        .lock()
                        .unwrap()
                        .push(serde_json::from_slice(&body).unwrap());
                    let reply = replies.lock().unwrap().pop_front();
                    let response = axum::response::Response::builder();
                    match reply.expect("a scripted reply") {
                        Reply::Stream(events) => {
                            let mut body = String::new();
                            for event in events {
                                body.push_str(&format!("data: {event}\n\n"));
                            }
                            body.push_str("data: [DONE]\n\n");
                            response
                                .header(header::CONTENT_TYPE, "text/event-stream")
                                .body(axum::body::Body::from(body))
                        }
                        Reply::Json(body) => response
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(axum::body::Body::from(body.to_string())),
                        Reply::Status(status) => response
                            .status(status.as_u16())
                            .body(axum::body::Body::from(r#"{"error":{"message":"down"}}"#)),
                    }
                    .unwrap()
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            address,
            requests,
            server,
        }
    }

    fn config(&self) -> AgentProviderConfig {
        let base_url = format!("http://{}/v1", self.address);
        AgentProviderConfig::from_values(
            |name| match name {
                "LLM_BASE_URL" => Some(base_url.clone()),
                "LLM_MODEL" => Some(MODEL.to_owned()),
                "LLM_STREAM_USAGE" => Some("true".to_owned()),
                _ => None,
            },
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap()
    }

    fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for ScriptedProvider {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn text_chunk(text: &str) -> Value {
    json!({"choices": [{"delta": {"content": text}}], "usage": null})
}

fn tool_chunk(name: &str) -> Value {
    json!({"choices": [{"delta": {"tool_calls": [{
        "index": 0, "id": "call_1", "type": "function",
        "function": {"name": name, "arguments": "{}"},
    }]}}]})
}

fn usage_chunk(input: u64, output: u64) -> Value {
    json!({"choices": [], "usage": {"prompt_tokens": input, "completion_tokens": output, "total_tokens": input + output}})
}

fn title_reply(input: u64, output: u64) -> Reply {
    Reply::Json(json!({
        "choices": [{"message": {"content": "Usage title"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": input, "completion_tokens": output},
    }))
}

fn owner() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

fn repository(pool: &PgPool) -> AttricatRepository {
    AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id())
}

/// Starts and drives one run of a new conversation to its end.
async fn run_once(pool: &PgPool, provider: &ScriptedProvider) -> (Uuid, Uuid) {
    let repository = repository(pool);
    let config = provider.config();
    let conversation = repository
        .create_conversation(Some(owner()), "Usage")
        .await
        .unwrap();
    let run = repository
        .submit_agent_message(
            conversation.id,
            owner(),
            json!("List the blueprints"),
            &[],
            config.snapshot(),
        )
        .await
        .unwrap();
    let client = OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();
    (conversation.id, run.id)
}

/// Waits for the conversation title, which is named after the run ends.
async fn await_title_usage(pool: &PgPool, conversation: Uuid) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let named: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM agent_usage_events WHERE conversation_id = $1 AND purpose = 'conversation_title')",
            )
            .bind(conversation)
            .fetch_one(pool)
            .await
            .unwrap();
            if named {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the conversation title's usage is recorded");
}

async fn error_code(response: reqwest::Response) -> String {
    let body: Value = response.json().await.unwrap();
    body["error"]["code"].as_str().unwrap().to_owned()
}

fn operator(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

fn operator_client() -> Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::AUTHORIZATION,
        format!("Bearer {OPERATOR_SECRET}").parse().unwrap(),
    );
    Client::builder().default_headers(headers).build().unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_model_calls_tokens_and_tool_calls_are_metered(pool: PgPool) {
    let (base_url, server) = start_configured_trusted_server(pool.clone(), operator).await;
    let provider = ScriptedProvider::start(vec![
        Reply::Stream(vec![tool_chunk("list_blueprints"), usage_chunk(100, 10)]),
        Reply::Stream(vec![text_chunk("No blueprints yet."), usage_chunk(250, 20)]),
        title_reply(40, 4),
    ])
    .await;
    let (conversation, run) = run_once(&pool, &provider).await;
    await_title_usage(&pool, conversation).await;

    // Streams ask for their usage; the title's reply reports it unasked.
    let requests = provider.requests();
    assert_eq!(
        requests[0]["stream_options"],
        json!({"include_usage": true})
    );
    assert!(requests[2].get("stream_options").is_none());

    let usage = expect_status(
        authenticated_client()
            .get(format!("{base_url}/workspace/agent-usage"))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let totals = json!({
        "runs": 1,
        "model_calls": 3,
        "failed_model_calls": 0,
        "input_tokens": 390,
        "output_tokens": 34,
        "tool_calls": 1,
    });
    assert_eq!(usage["totals"], totals);
    assert_eq!(usage["used_tokens"], 424);
    assert_eq!(usage["budget_tokens"], Value::Null);
    assert_eq!(usage["models"][0]["model"], MODEL);
    assert_eq!(usage["users"][0]["user_id"], BOOTSTRAP_OWNER_ID);
    assert_eq!(usage["users"][0]["input_tokens"], 390);
    // The operator reads the same report for invoicing.
    let month = usage["month"].as_str().unwrap();
    let operator_usage = expect_status(
        operator_client()
            .get(format!(
                "{base_url}/operator/workspaces/{}/agent-usage?month={month}",
                bootstrap_workspace_id()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(operator_usage["totals"], totals);
    // A month without usage reports nothing.
    let earlier = expect_status(
        operator_client()
            .get(format!(
                "{base_url}/operator/workspaces/{}/agent-usage?month=2001-01",
                bootstrap_workspace_id()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(earlier["totals"]["model_calls"], 0);
    assert_eq!(earlier["users"], json!([]));
    for month in ["2026-13", "december"] {
        let refused = authenticated_client()
            .get(format!("{base_url}/workspace/agent-usage?month={month}"))
            .send()
            .await
            .unwrap();
        assert_eq!(error_code(refused).await, "invalid_input");
    }
    server.abort();

    // Each event keeps the member, conversation and run it belongs to.
    let events: Vec<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT purpose, conversation_id, run_id FROM agent_usage_events WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(bootstrap_workspace_id())
    .bind(owner())
    .fetch_all(&pool)
    .await
    .unwrap();
    let of_run = |purpose: &str| {
        events
            .iter()
            .filter(|event| event.0 == purpose)
            .map(|event| (event.1, event.2))
            .collect::<Vec<_>>()
    };
    // The run itself and its two model calls.
    assert_eq!(
        of_run("agent_run"),
        vec![(Some(conversation), Some(run)); 3]
    );
    assert_eq!(
        of_run("conversation_title"),
        vec![(Some(conversation), None)]
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_failed_model_call_counts_without_tokens(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    let provider =
        ScriptedProvider::start(vec![Reply::Status(StatusCode::SERVICE_UNAVAILABLE)]).await;
    let (_, run) = run_once(&pool, &provider).await;
    let repository = repository(&pool);
    assert_eq!(
        repository.get_agent_run(run).await.unwrap().status,
        api::states::AgentRunStatus::Failed
    );
    let usage = repository
        .agent_usage(chrono::Utc::now().date_naive())
        .await
        .unwrap();
    assert_eq!(usage.totals.runs, 1);
    assert_eq!(usage.totals.model_calls, 1);
    assert_eq!(usage.totals.failed_model_calls, 1);
    assert_eq!(usage.used_tokens, 0);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_spent_budget_refuses_new_runs_and_warns_owners_once(pool: PgPool) {
    let (base_url, server) = start_configured_trusted_server(pool.clone(), operator).await;
    let budget_url = format!(
        "{base_url}/operator/workspaces/{}/agent-budget",
        bootstrap_workspace_id()
    );
    // Unset is unlimited, and a request must name the budget to change it.
    let unset = expect_status(
        operator_client().get(&budget_url).send().await.unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(unset, json!({"monthly_token_budget": null}));
    for body in [json!({}), json!({"monthly_token_budget": 0})] {
        let refused = operator_client()
            .put(&budget_url)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(error_code(refused).await, "invalid_input", "{body}");
    }
    // Members cannot set it.
    let member = authenticated_client()
        .put(&budget_url)
        .json(&json!({"monthly_token_budget": 1}))
        .send()
        .await
        .unwrap();
    assert_eq!(member.status(), StatusCode::UNAUTHORIZED);
    expect_status(
        operator_client()
            .put(&budget_url)
            .json(&json!({"monthly_token_budget": 1000}))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let action: String = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE workspace_id = $1 ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(action, "workspace.agent_token_budget.update");

    // 850 of 1000 tokens: owners hear of 80%, and runs go on.
    let provider = ScriptedProvider::start(vec![
        Reply::Stream(vec![text_chunk("Done."), usage_chunk(800, 50)]),
        title_reply(0, 0),
        Reply::Stream(vec![text_chunk("Done."), usage_chunk(100, 60)]),
        title_reply(0, 0),
    ])
    .await;
    let (first, _) = run_once(&pool, &provider).await;
    await_title_usage(&pool, first).await;
    let warnings = || async {
        sqlx::query_scalar::<_, Value>(
            "SELECT data FROM user_notifications WHERE workspace_id = $1 AND recipient_user_id = $2 AND kind = $3 ORDER BY created_at",
        )
        .bind(bootstrap_workspace_id())
        .bind(owner())
        .bind(TOKEN_BUDGET_KIND)
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    let sent = warnings().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["threshold_percent"], 80);
    assert_eq!(sent[0]["used_tokens"], 850);
    assert_eq!(sent[0]["budget_tokens"], 1000);

    // 1010 tokens: owners hear of 100%, once.
    let (second, _) = run_once(&pool, &provider).await;
    await_title_usage(&pool, second).await;
    let sent = warnings().await;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["threshold_percent"], 100);

    // New runs are refused, through the repository and the API.
    let repository = repository(&pool);
    let conversation = repository
        .create_conversation(Some(owner()), "Refused")
        .await
        .unwrap();
    let refused = repository
        .submit_agent_message(
            conversation.id,
            owner(),
            json!("One more"),
            &[],
            provider.config().snapshot(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        refused,
        RepositoryError::AgentTokenBudgetReached {
            budget_tokens: 1000,
            used_tokens: 1010
        }
    ));
    assert_eq!(refused.code(), ErrorCode::AgentTokenBudgetReached);
    // The refused message was not kept either.
    assert!(
        repository
            .conversation_messages(conversation.id)
            .await
            .unwrap()
            .is_empty()
    );
    server.abort();
    let config = provider.config();
    let (base_url, server) = start_configured_trusted_server(pool.clone(), move |state| {
        operator(state);
        state.agent_provider = Some(config);
    })
    .await;
    let response = authenticated_client()
        .post(format!(
            "{base_url}/agent/conversations/{}/messages",
            conversation.id
        ))
        .json(&json!({"content": "One more"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], "agent_token_budget_reached");
    assert_eq!(
        body["error"]["details"],
        json!({"budget_tokens": 1000, "used_tokens": 1010})
    );

    // Raising the budget lets runs start again; removing it is unlimited.
    expect_status(
        operator_client()
            .put(format!(
                "{base_url}/operator/workspaces/{}/agent-budget",
                bootstrap_workspace_id()
            ))
            .json(&json!({"monthly_token_budget": null}))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let usage = expect_status(
        authenticated_client()
            .get(format!("{base_url}/workspace/agent-usage"))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(usage["budget_tokens"], Value::Null);
    assert_eq!(usage["used_tokens"], 1010);
    server.abort();
    repository
        .submit_agent_message(
            conversation.id,
            owner(),
            json!("One more"),
            &[],
            provider.config().snapshot(),
        )
        .await
        .unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_run_in_progress_finishes_past_the_budget(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    // The first round's reply takes the month past the budget; the run
    // still finishes its next round.
    let provider = ScriptedProvider::start(vec![
        Reply::Stream(vec![tool_chunk("list_blueprints"), usage_chunk(500, 10)]),
        Reply::Stream(vec![text_chunk("Done."), usage_chunk(600, 10)]),
        title_reply(1, 1),
    ])
    .await;
    repository(&pool)
        .set_agent_monthly_token_budget(Some(100))
        .await
        .unwrap();
    let (conversation, run) = run_once(&pool, &provider).await;
    await_title_usage(&pool, conversation).await;
    assert_eq!(
        repository(&pool).get_agent_run(run).await.unwrap().status,
        api::states::AgentRunStatus::Completed
    );
    assert_eq!(provider.requests().len(), 3);
    server.abort();
}

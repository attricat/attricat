use crate::support;

use api::states::{AgentProviderApi, AgentRunStatus};
use std::sync::{Arc, Mutex};

use api::{
    agent_tools::{ToolError, execute_mutation, tool_error_payload},
    agents::AgentProviderConfig,
    bulk_edits,
    repository::{ApprovalDecision, AttricatRepository},
    storage::FakeObjectStore,
};
use axum::{Router, routing::post};
use support::*;

const PRODUCT: &str = r#"format_version: 1
code: bulk_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: brand
    name: Brand
    value_type: string
  - code: season
    name: Season
    value_type: string
  - code: state
    value_type: string
    value_schema: |-
      {"type":"string","enum":["draft","live"],"x-attricat-status":{"version":1,
        "options":[{"code":"draft","label":"Draft"},{"code":"live","label":"Live"}],
        "transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"live"}]}}
"#;

const EDITOR_ROLE_ID: &str = "00000000-0000-4000-8000-000000000103";
const VIEWER_ROLE_ID: &str = "00000000-0000-4000-8000-000000000104";

fn owner() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

async fn scoped(pool: &PgPool) -> AttricatRepository {
    AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id())
}

/// Creates a product titled `title` with the given brand.
async fn product(repository: &AttricatRepository, title: &str, brand: &str) -> Uuid {
    let record = execute_mutation(
        repository,
        owner(),
        "create_record",
        json!({"blueprint":{"code":"bulk_product"},"values":[
            {"kind":"scalar","attribute_code":"title","context_id":null,"value":title},
            {"kind":"scalar","attribute_code":"brand","context_id":null,"value":brand},
        ]}),
    )
    .await
    .unwrap();
    record["id"].as_str().unwrap().parse().unwrap()
}

async fn updated_at(pool: &PgPool, record: Uuid) -> String {
    let updated: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM records WHERE id = $1")
            .bind(record)
            .fetch_one(pool)
            .await
            .unwrap();
    json!(updated).as_str().unwrap().to_owned()
}

async fn brand(repository: &AttricatRepository, record: Uuid) -> Value {
    let record = api::agent_tools::execute_read(
        repository,
        owner(),
        bootstrap_workspace_id(),
        "get_record",
        json!({"record_id": record}),
    )
    .await
    .unwrap();
    record["values"]
        .as_array()
        .unwrap()
        .iter()
        .find(|value| value["attribute_code"] == "brand")
        .map(|value| value["value"].clone())
        .unwrap_or(Value::Null)
}

fn coded(error: ToolError) -> String {
    tool_error_payload(&error)["code"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn filters_resolve_to_pinned_records_within_the_limit_and_never_statuses(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    let mut acme = Vec::new();
    for title in ["Boot", "Coat", "Scarf"] {
        acme.push(product(&repository, title, "Acme").await);
    }
    let other = product(&repository, "Hat", "Other").await;
    acme.sort();

    let proposal = json!({
        "filter": {"blueprint": {"code": "bulk_product"}, "attribute_filters": [{"field":"brand","operator":"eq","value":"Acme"}]},
        "values": [{"attribute_code":"brand","value":"Acme Co"},{"attribute_code":"season","value":"Spring"}],
    });
    let resolved = bulk_edits::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        proposal.clone(),
        500,
    )
    .await
    .unwrap();
    let records = resolved["records"].as_array().unwrap();
    let ids: Vec<Uuid> = records
        .iter()
        .map(|record| record["record_id"].as_str().unwrap().parse().unwrap())
        .collect();
    assert_eq!(ids, acme, "only the matching records, in a stable order");
    assert!(!ids.contains(&other));
    for record in records {
        let id = record["record_id"].as_str().unwrap().parse().unwrap();
        assert_eq!(record["expected_updated_at"], updated_at(&pool, id).await);
        assert_eq!(record["values"][0]["previous"], "Acme");
        assert_eq!(record["values"][0]["value"], "Acme Co");
        assert_eq!(record["values"][1]["previous"], Value::Null);
        assert!(record["label"].is_string());
    }
    assert_eq!(
        resolved["selection"]["filter"]["blueprint"]["code"],
        "bulk_product"
    );
    assert_eq!(
        bulk_edits::change_summary(&resolved).unwrap(),
        "Set Brand, Season on 3 Product records."
    );

    // Over the workspace limit, the agent is told to narrow the selection.
    let error = bulk_edits::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        proposal.clone(),
        2,
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("more than 2 records"), "{error}");
    assert!(
        error.to_string().contains("Narrow the selection"),
        "{error}"
    );
    assert_eq!(coded(error), "bulk_edit_too_large");

    // Status attributes are never bulk edited.
    let error = bulk_edits::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"items": [{"record_id": acme[0], "values": [{"attribute_code":"state","value":"draft"}]}]}),
        500,
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "bulk_edit_status_attribute");

    // A filter that matches nothing proposes nothing.
    let error = bulk_edits::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"filter": {"blueprint": {"code": "bulk_product"}, "attribute_filters": [{"field":"brand","operator":"eq","value":"Nobody"}]}, "values": [{"attribute_code":"season","value":"Spring"}]}),
        500,
    )
    .await
    .unwrap_err();
    assert_eq!(coded(error), "bulk_edit_empty");

    // An edit that sets nothing is not put up for approval.
    let error = bulk_edits::resolve(
        &repository,
        owner(),
        bootstrap_workspace_id(),
        json!({"filter": {"blueprint": {"code": "bulk_product"}}, "values": []}),
        500,
    )
    .await
    .unwrap_err();
    assert!(
        error.to_string().contains("each record needs 1 to"),
        "{error}"
    );

    // A resolved list cannot be smuggled in as a proposal.
    assert!(
        bulk_edits::resolve(
            &repository,
            owner(),
            bootstrap_workspace_id(),
            resolved,
            500
        )
        .await
        .is_err()
    );
    server.abort();
}

/// The request bodies a mock provider received, in order.
type Received = Arc<Mutex<Vec<Value>>>;

/// An OpenAI-compatible provider that answers with `first` once, then with a
/// plain reply.
async fn scripted_provider(first: Value) -> (String, JoinHandle<()>, Received) {
    scripted_provider_speaking(AgentProviderApi::ChatCompletions, first).await
}

/// Encrypted reasoning, as the Responses API returns it for a stateless request.
fn reasoning_item() -> Value {
    json!({"id": "rs_bulk", "type": "reasoning", "summary": [], "encrypted_content": "gAAAAABopaque-reasoning"})
}

/// The provider's first reply calls the bulk edit with `first` as its
/// arguments; later replies say it is done.
fn scripted_reply(api: AgentProviderApi, call: usize, first: &Value) -> String {
    match api {
        AgentProviderApi::ChatCompletions => {
            let delta = if call == 0 {
                json!({"tool_calls":[{"index":0,"id":"call_bulk","type":"function","function":{"name":"bulk_set_record_values","arguments":first.to_string()}}]})
            } else {
                json!({"content":"Done."})
            };
            format!(
                "data: {}\n\ndata: [DONE]\n\n",
                json!({"choices":[{"delta":delta}]})
            )
        }
        AgentProviderApi::Responses => {
            let events = if call == 0 {
                let arguments = first.to_string();
                let (head, tail) = arguments.split_at(arguments.len() / 2);
                let item = json!({"id": "fc_bulk", "type": "function_call", "status": "completed", "call_id": "call_bulk", "name": "bulk_set_record_values", "arguments": arguments});
                vec![
                    json!({"type": "response.output_item.done", "output_index": 0, "item": reasoning_item()}),
                    json!({"type": "response.output_item.added", "output_index": 1, "item": {"id": "fc_bulk", "type": "function_call", "call_id": "call_bulk", "name": "bulk_set_record_values", "arguments": ""}}),
                    json!({"type": "response.function_call_arguments.delta", "item_id": "fc_bulk", "output_index": 1, "delta": head}),
                    json!({"type": "response.function_call_arguments.delta", "item_id": "fc_bulk", "output_index": 1, "delta": tail}),
                    json!({"type": "response.output_item.done", "output_index": 1, "item": item}),
                ]
            } else {
                vec![
                    json!({"type": "response.output_text.delta", "item_id": "msg_1", "output_index": 0, "content_index": 0, "delta": "Done."}),
                ]
            };
            events
                .into_iter()
                .chain([json!({"type": "response.completed", "response": {"id": "resp_bulk", "status": "completed"}})])
                .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()))
                .collect()
        }
    }
}

/// Like [`scripted_provider`], spoken to with `api`.
async fn scripted_provider_speaking(
    api: AgentProviderApi,
    first: Value,
) -> (String, JoinHandle<()>, Received) {
    let received = Received::default();
    let recorded = received.clone();
    let path = match api {
        AgentProviderApi::ChatCompletions => "/v1/chat/completions",
        AgentProviderApi::Responses => "/v1/responses",
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                path,
                post(move |axum::Json(request): axum::Json<Value>| {
                    let call = {
                        let mut received = recorded.lock().unwrap();
                        received.push(request);
                        received.len() - 1
                    };
                    let body = scripted_reply(api, call, &first);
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

struct Run {
    repository: AttricatRepository,
    client: api::agent_provider::OpenAiCompatibleClient,
    store: Arc<dyn api::storage::ObjectStore>,
    run: Uuid,
    conversation: Uuid,
}

async fn start_run(pool: &PgPool, initiator: Uuid, provider: &str) -> Run {
    start_run_speaking(pool, initiator, provider, AgentProviderApi::ChatCompletions).await
}

async fn start_run_speaking(
    pool: &PgPool,
    initiator: Uuid,
    provider: &str,
    api: AgentProviderApi,
) -> Run {
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(provider.to_owned()),
            "LLM_API" => Some(api.as_str().to_owned()),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = scoped(pool).await;
    let conversation = repository
        .create_conversation(Some(initiator), "bulk")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(conversation.id, initiator, config.snapshot())
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();
    Run {
        repository,
        client,
        store,
        run: run.id,
        conversation: conversation.id,
    }
}

impl Run {
    async fn approve(&self) -> Uuid {
        let pending = self
            .repository
            .pending_agent_tool_calls(Some(self.conversation))
            .await
            .unwrap();
        assert_eq!(pending.len(), 1, "one approval covers the whole edit");
        self.repository
            .decide_tool_call(pending[0].id, owner(), ApprovalDecision::Approve)
            .await
            .unwrap();
        api::agent_runner::resume(
            &self.repository,
            &self.client,
            &self.store,
            &extension_runtime(&self.store),
            self.run,
        )
        .await
        .unwrap();
        pending[0].id
    }
}

async fn system_comments(pool: &PgPool, record: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT c.body FROM record_comments c JOIN users u ON u.id = c.author_user_id WHERE c.record_id = $1 AND u.kind = 'system'")
        .bind(record)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn approved_bulk_edits_apply_record_by_record_and_stop_at_a_stale_record(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    let first = product(&repository, "Boot", "Acme").await;
    let stale = product(&repository, "Coat", "Acme").await;
    let last = product(&repository, "Scarf", "Acme").await;
    let item = |record: Uuid| json!({"record_id": record, "values": [{"attribute_code":"brand","value":"Acme Co"}]});
    let (provider, provider_server, _) =
        scripted_provider(json!({"items": [item(first), item(stale), item(last)]})).await;
    let run = start_run(&pool, owner(), &provider).await;

    let pending = repository
        .pending_agent_tool_calls(Some(run.conversation))
        .await
        .unwrap();
    assert_eq!(
        pending[0].change_summary.as_deref(),
        Some("Set Brand on 3 Product records.")
    );
    assert_eq!(pending[0].arguments["records"].as_array().unwrap().len(), 3);

    // Someone saves the second record while the edit awaits approval.
    execute_mutation(
        &repository,
        owner(),
        "set_record_values",
        json!({"record_id": stale, "values": [{"kind":"scalar","attribute_code":"season","context_id":null,"value":"Winter"}]}),
    )
    .await
    .unwrap();
    let call = run.approve().await;

    assert_eq!(brand(&repository, first).await, "Acme Co");
    assert_eq!(brand(&repository, stale).await, "Acme");
    assert_eq!(
        brand(&repository, last).await,
        "Acme",
        "not run after the stop"
    );
    let call = repository.get_agent_tool_call(call).await.unwrap();
    let result = call.result.unwrap();
    assert_eq!(result["applied"], json!([first]));
    assert_eq!(result["failed"][0]["record_id"], json!(stale));
    assert_eq!(result["failed"][0]["code"], "stale_record");
    assert_eq!(result["not_run"], json!([last]));

    let comments = system_comments(&pool, stale).await;
    assert_eq!(comments.len(), 1);
    assert!(comments[0].contains("`stale_record`"), "{}", comments[0]);
    assert!(comments[0].contains(&format!("(/agents/{})", run.conversation)));
    assert!(system_comments(&pool, first).await.is_empty());
    assert!(system_comments(&pool, last).await.is_empty());

    // One audit entry per changed record, linked to the approved call.
    let audited: Vec<(Value, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT target, agent_tool_call_id, action FROM audit_events WHERE agent_tool_call_id = $1",
    )
    .bind(call.id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(audited.len(), 1, "{audited:?}");
    assert_eq!(audited[0].0["id"], json!(first));
    assert_eq!(audited[0].2, "attricat.agent.bulk_set_record_values");

    let events = repository
        .agent_run_events_after(run.run, -1)
        .await
        .unwrap();
    let progress: Vec<&Value> = events
        .iter()
        .filter(|event| event.event_type == "bulk_progress")
        .map(|event| &event.payload)
        .collect();
    assert_eq!(progress.len(), 2);
    assert_eq!(progress[0]["state"], "applied");
    assert_eq!(progress[1]["state"], "failed");
    assert_eq!(progress[1]["total"], 3);
    let run_status = repository.get_agent_run(run.run).await.unwrap().status;
    assert_eq!(run_status, AgentRunStatus::Completed);
    server.abort();
    provider_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_an_approved_edit_through_either_provider_api(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    for api in AgentProviderApi::ALL.iter().copied() {
        let record = product(&repository, "Boot", "Acme").await;
        let (provider, provider_server, received) = scripted_provider_speaking(
            api,
            json!({"items": [{"record_id": record, "values": [{"attribute_code":"brand","value":"Acme Co"}]}]}),
        )
        .await;
        let run = start_run_speaking(&pool, owner(), &provider, api).await;
        run.approve().await;
        provider_server.abort();

        assert_eq!(brand(&repository, record).await, "Acme Co", "{api}");
        let finished = repository.get_agent_run(run.run).await.unwrap();
        assert_eq!(finished.status, AgentRunStatus::Completed, "{api}");
        assert_eq!(finished.provider_api, api);
        let received = received.lock().unwrap().clone();
        assert_eq!(received.len(), 2, "{api}");
        let messages: Value = authenticated_client()
            .get(format!(
                "{base}/agent/conversations/{}/messages",
                run.conversation
            ))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            messages["items"].as_array().unwrap().last().unwrap()["content"],
            "Done."
        );
        // Reasoning goes back to the provider and nowhere else.
        assert!(!messages.to_string().contains("opaque-reasoning"), "{api}");
        match api {
            AgentProviderApi::ChatCompletions => {
                let sent = &received[1]["messages"];
                assert!(!sent.to_string().contains("opaque-reasoning"));
                assert_eq!(
                    sent.as_array().unwrap().last().unwrap()["tool_call_id"],
                    "call_bulk"
                );
            }
            AgentProviderApi::Responses => {
                let input = received[1]["input"].as_array().unwrap();
                let kinds: Vec<&str> = input
                    .iter()
                    .filter_map(|item| item["type"].as_str())
                    .collect();
                assert_eq!(
                    kinds[kinds.len() - 3..],
                    ["reasoning", "function_call", "function_call_output"]
                );
                assert_eq!(input[input.len() - 3], reasoning_item());
                assert_eq!(input[input.len() - 1]["call_id"], "call_bulk");
                assert_eq!(received[1]["store"], false);
                assert!(received[1].get("previous_response_id").is_none());
            }
        }
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn proposals_over_the_workspace_limit_return_to_the_agent(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    for title in ["Boot", "Coat", "Scarf"] {
        product(&repository, title, "Acme").await;
    }
    sqlx::query("UPDATE workspaces SET settings = jsonb_set(settings, '{agent}', '{\"bulk_edit_max_records\": 2}') WHERE id = $1")
        .bind(bootstrap_workspace_id())
        .execute(&pool)
        .await
        .unwrap();
    let (provider, provider_server, calls) = scripted_provider(json!({
        "filter": {"blueprint": {"code": "bulk_product"}},
        "values": [{"attribute_code":"season","value":"Spring"}],
    }))
    .await;
    let run = start_run(&pool, owner(), &provider).await;
    assert!(
        repository
            .pending_agent_tool_calls(Some(run.conversation))
            .await
            .unwrap()
            .is_empty(),
        "nothing awaits approval"
    );
    assert_eq!(calls.lock().unwrap().len(), 2, "the agent saw the error");
    let messages = repository
        .conversation_messages(run.conversation)
        .await
        .unwrap();
    let result = messages
        .iter()
        .find(|message| message.role == "tool")
        .unwrap();
    assert_eq!(result.content["result"]["code"], "bulk_edit_too_large");
    assert_eq!(
        repository.get_agent_run(run.run).await.unwrap().status,
        AgentRunStatus::Completed
    );
    server.abort();
    provider_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn every_record_needs_the_initiators_write_access(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    let writable = product(&repository, "Boot", "Acme").await;
    let readonly = product(&repository, "Coat", "Acme").await;
    // A workspace-wide viewer who may edit only the first record.
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    let workspace = bootstrap_workspace_id();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'bulk-editor@example.test')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    for (role, scope, target) in [
        (VIEWER_ROLE_ID, "workspace", workspace),
        (EDITOR_ROLE_ID, "record", writable),
    ] {
        sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4::uuid, $5, $6)")
            .bind(Uuid::new_v4())
            .bind(workspace)
            .bind(membership)
            .bind(role)
            .bind(scope)
            .bind(target)
            .execute(&pool)
            .await
            .unwrap();
    }
    let item = |record: Uuid| json!({"record_id": record, "values": [{"attribute_code":"brand","value":"Acme Co"}]});
    let (provider, provider_server, _) =
        scripted_provider(json!({"items": [item(writable), item(readonly)]})).await;
    let run = start_run(&pool, user, &provider).await;
    let call = run.approve().await;

    let result = repository
        .get_agent_tool_call(call)
        .await
        .unwrap()
        .result
        .unwrap();
    assert_eq!(result["applied"], json!([writable]));
    assert_eq!(result["failed"][0]["record_id"], json!(readonly));
    assert_eq!(result["failed"][0]["code"], "forbidden");
    assert_eq!(result["not_run"], json!([]));
    assert_eq!(brand(&repository, writable).await, "Acme Co");
    assert_eq!(brand(&repository, readonly).await, "Acme");
    assert_eq!(system_comments(&pool, readonly).await.len(), 1);
    server.abort();
    provider_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn approving_needs_write_access_to_every_record(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    let first = product(&repository, "Boot", "Acme").await;
    let second = product(&repository, "Coat", "Acme").await;
    let item = |record: Uuid| json!({"record_id": record, "values": [{"attribute_code":"brand","value":"Acme Co"}]});
    let (provider, provider_server, _) =
        scripted_provider(json!({"items": [item(first), item(second)]})).await;
    let run = start_run(&pool, owner(), &provider).await;
    let pending = repository
        .pending_agent_tool_calls(Some(run.conversation))
        .await
        .unwrap();
    let approve = async |user: Uuid| {
        client_for(user)
            .post(format!("{base}/agent/tool-calls/{}/approve", pending[0].id))
            .send()
            .await
            .unwrap()
            .status()
    };
    let runner = create_role(&pool, "bulk_runner", &["agents.run"]).await;
    let writer = create_role(&pool, "bulk_writer", &["records.write"]).await;

    let bystander = member_with_role(&pool, runner).await;
    assert_eq!(approve(bystander).await, reqwest::StatusCode::FORBIDDEN);

    let (partial, membership) = add_workspace_user(&pool).await;
    grant_role(&pool, membership, runner, GrantScope::Workspace).await;
    grant_role(&pool, membership, writer, GrantScope::Record(first)).await;
    assert_eq!(approve(partial).await, reqwest::StatusCode::FORBIDDEN);
    assert_eq!(
        repository
            .pending_agent_tool_calls(Some(run.conversation))
            .await
            .unwrap()
            .len(),
        1,
        "refused approvals leave the call waiting"
    );

    grant_role(&pool, membership, writer, GrantScope::Record(second)).await;
    assert!(
        api::agent_runner::approval_authorized(
            &repository,
            partial,
            bootstrap_workspace_id(),
            bulk_edits::TOOL,
            &pending[0].arguments,
        )
        .await
        .unwrap()
    );

    provider_server.abort();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn admins_configure_the_bulk_edit_policy_and_limit(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let path = format!("{base}/workspace/agent-settings");
    let settings: Value = owner
        .get(&path)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        settings,
        json!({"bulk_edits": "per_proposal", "bulk_edit_max_records": 500})
    );
    let updated: Value = owner
        .put(&path)
        .json(&json!({"bulk_edits": "per_record", "bulk_edit_max_records": 50}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated["bulk_edits"], "per_record");
    let stored = scoped(&pool).await.agent_settings().await.unwrap();
    assert_eq!(stored.bulk_edit_max_records, 50);
    for invalid in [
        json!({"bulk_edits": "per_record", "bulk_edit_max_records": 0}),
        json!({"bulk_edits": "per_record", "bulk_edit_max_records": 5001}),
        json!({"bulk_edits": "sometimes", "bulk_edit_max_records": 10}),
    ] {
        let status = owner
            .put(&path)
            .json(&invalid)
            .send()
            .await
            .unwrap()
            .status();
        assert!(status.is_client_error(), "{invalid}: {status}");
    }
    assert_eq!(
        scoped(&pool).await.agent_settings().await.unwrap(),
        stored,
        "rejected settings change nothing"
    );

    // Editors may use the agent but not configure it.
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    let workspace = bootstrap_workspace_id();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'bulk-settings@example.test')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4::uuid, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace)
        .bind(membership)
        .bind(EDITOR_ROLE_ID)
        .execute(&pool)
        .await
        .unwrap();
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("x-attricat-user-id", user.to_string().parse().unwrap());
    headers.insert(
        "x-attricat-workspace-id",
        workspace.to_string().parse().unwrap(),
    );
    let editor = Client::builder().default_headers(headers).build().unwrap();
    assert_eq!(
        editor.get(&path).send().await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let status = editor
        .put(&path)
        .json(&json!({"bulk_edits": "per_proposal", "bulk_edit_max_records": 500}))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::FORBIDDEN);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn per_record_policy_withholds_the_bulk_tool(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    create_blueprint(&authenticated_client(), &base, PRODUCT).await;
    let repository = scoped(&pool).await;
    let record = product(&repository, "Boot", "Acme").await;
    repository
        .update_agent_settings(
            owner(),
            bootstrap_workspace_id(),
            api::repository::AgentSettings {
                bulk_edits: api::repository::BulkEditPolicy::PerRecord,
                bulk_edit_max_records: 500,
            },
        )
        .await
        .unwrap();
    let (provider, provider_server, _) = scripted_provider(json!({"items": [
        {"record_id": record, "values": [{"attribute_code":"brand","value":"Acme Co"}]}
    ]}))
    .await;
    let run = start_run(&pool, owner(), &provider).await;
    let run = repository.get_agent_run(run.run).await.unwrap();
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("unknown_tool"));
    assert_eq!(brand(&repository, record).await, "Acme");
    server.abort();
    provider_server.abort();
}

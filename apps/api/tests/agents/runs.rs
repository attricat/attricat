//! Agent runs: enqueueing, streaming, timeouts, limits, recovery and tool rounds.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn submitting_a_message_and_enqueuing_its_run_are_atomic(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'Atomic send')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'atomic-send@example.test')")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    // The run's actor foreign key rejects the insert after the message insert.
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                Uuid::new_v4(),
                json!("failed send"),
                &[],
                api::repository::ProviderSnapshot::chat_completions(
                    "https://provider.test/v1",
                    "test"
                )
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .conversation_messages(conversation_id)
            .await
            .unwrap()
            .is_empty()
    );

    let run = repository
        .submit_agent_message(
            conversation_id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            json!("good send"),
            &[],
            api::repository::ProviderSnapshot::chat_completions("https://provider.test/v1", "test"),
        )
        .await
        .unwrap();
    let messages = repository
        .conversation_messages(conversation_id)
        .await
        .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, json!("good send"));
    let task_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tasks WHERE subject_id = $1 AND kind = 'agent_run.v1'")
            .bind(run.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(task_id, Uuid::nil());
}

pub(super) async fn slow_provider() -> axum::http::StatusCode {
    sleep(Duration::from_secs(2)).await;
    axum::http::StatusCode::OK
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_deltas_are_persisted_before_the_provider_finishes(pool: PgPool) {
    let (_, api_server) = start_server(pool.clone()).await;
    let release = Arc::new(tokio::sync::Notify::new());
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_release = release.clone();
    let provider = tokio::spawn(async move {
        axum::serve(provider_listener, Router::new().route("/v1/chat/completions", post(move || {
            let release = provider_release.clone();
            async move {
                axum::response::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(axum::body::Body::from_stream(async_stream::stream! {
                        yield Ok::<_, std::convert::Infallible>(bytes::Bytes::from_static(b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n"));
                        release.notified().await;
                        yield Ok(bytes::Bytes::from_static(b"data: [DONE]\n\n"));
                    }))
                    .unwrap()
            }
        }))).await.unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "streamed")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            config.snapshot(),
        )
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    let worker_repository = repository.clone();
    let worker = tokio::spawn(async move {
        api::agent_runner::run(&worker_repository, &client, &store, run.id, conversation.id).await
    });
    timeout(Duration::from_secs(3), async {
        loop {
            if repository
                .agent_run_events_after(run.id, -1)
                .await
                .unwrap()
                .iter()
                .any(|event| {
                    event.event_type == "message_delta" && event.payload == json!({"text":"hello"})
                })
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("first delta should be visible before provider completion");
    assert!(!worker.is_finished());
    release.notify_one();
    timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_run_timeout_is_durably_failed_without_provider_details(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "timeout test"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_server = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route("/v1/chat/completions", post(slow_provider)),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            "LLM_RUN_TIMEOUT_SECONDS" => Some("1".to_owned()),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let user_id = BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    let task_repository =
        AttricatRepository::new(pool, support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    let handler = agent_worker::AgentTaskHandler::new(
        task_repository.clone(),
        config.clone(),
        store.clone(),
        extension_runtime(&store),
    );
    let run = repository
        .create_agent_run_for_user(
            conversation["id"].as_str().unwrap().parse().unwrap(),
            user_id,
            config.snapshot(),
        )
        .await
        .unwrap();
    let task = task_repository
        .claim_task("agent-timeout-test", Duration::from_secs(30))
        .await
        .unwrap()
        .expect("agent run creation atomically enqueues a task");
    handler.handle(task).await.unwrap();

    let timed_out_run = timeout(Duration::from_secs(5), async {
        loop {
            let run = repository.get_agent_run(run.id).await.unwrap();
            if run.status == AgentRunStatus::Failed {
                break run;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("run should fail before the test deadline");
    assert_eq!(timed_out_run.error_code.as_deref(), Some("run_timeout"));
    assert_eq!(
        timed_out_run.error_message.as_deref(),
        Some("agent run exceeded configured timeout")
    );
    assert!(timed_out_run.finished_at.is_some());
    // The initiator is told in their inbox, linked to the conversation.
    let inbox = repository
        .list_notifications(user_id, false, None, 10)
        .await
        .unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].kind, "agent.run_failed");
    assert_eq!(inbox[0].data["error_code"], "run_timeout");
    assert_eq!(
        inbox[0].subject,
        Some(NotificationSubject {
            kind: NotificationSubjectKind::AgentConversation,
            id: run.conversation_id,
        })
    );
    let events = repository.agent_run_events_after(run.id, -1).await.unwrap();
    assert!(events.iter().any(|event| {
        event.event_type == "error"
            && event.payload
                == json!({"code":"run_timeout","message":"agent run exceeded configured timeout"})
    }));
    assert!(events.iter().any(|event| {
        event.event_type == "terminal"
            && event.payload == json!({"status":"failed","code":"run_timeout"})
    }));
    assert!(events.iter().all(|event| {
        !event
            .payload
            .to_string()
            .contains(&provider_address.to_string())
    }));
    api_server.abort();
    provider_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_http_limits_accept_the_boundary_and_reject_the_next_value(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let accepted = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "x".repeat(512)}))
        .send()
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::CREATED);
    let conversation: Value = accepted.json().await.unwrap();
    let oversized_title = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "x".repeat(513)}))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_title.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let message_url = format!(
        "{base_url}/agent/conversations/{}/messages",
        conversation["id"].as_str().unwrap()
    );
    let message_at_limit = client
        .post(&message_url)
        .json(&json!({"content": "x".repeat(32 * 1024)}))
        .send()
        .await
        .unwrap();
    assert_eq!(message_at_limit.status(), StatusCode::SERVICE_UNAVAILABLE);
    let oversized_message = client
        .post(&message_url)
        .json(&json!({"content": "x".repeat(32 * 1024 + 1)}))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_message.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let attachments_at_limit = client
        .post(&message_url)
        .json(&json!({
            "content": "",
            "attachment_ids": (0..16).map(|_| Uuid::new_v4()).collect::<Vec<_>>(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        attachments_at_limit.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let oversized_attachments = client
        .post(&message_url)
        .json(&json!({
            "content": "",
            "attachment_ids": (0..17).map(|_| Uuid::new_v4()).collect::<Vec<_>>(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        oversized_attachments.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_message_requires_a_configured_provider(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let response = client
        .post(format!(
            "{base_url}/agent/conversations/{}/messages",
            conversation["id"].as_str().unwrap()
        ))
        .json(&json!({"content":"hello"}))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let response: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{response}");
    assert_eq!(response["error"]["code"], "service_unavailable");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn startup_recovery_only_interrupts_expired_agent_tasks(pool: PgPool) {
    use api::task_queue::{TaskInsert, TaskKind};

    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    sqlx::query("INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'recovery')")
        .bind(conversation_id)
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    for expired in [false, true] {
        let run_id = Uuid::new_v4();
        sqlx::query("INSERT INTO agent_runs (id,workspace_id,conversation_id,origin,status,provider_base_url,model,started_at) VALUES ($1,$2,$3,'interactive','running','https://provider.test','test',now())")
            .bind(run_id).bind(workspace_id).bind(conversation_id).execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        repository
            .enqueue_task(
                &mut tx,
                TaskInsert {
                    workspace_id,
                    kind: TaskKind::AgentRunV1,
                    subject_id: run_id,
                    generation: 0,
                    payload: json!({"agent_run_id": run_id.to_string()}),
                    correlation_id: None,
                    causation_id: None,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let task = repository
            .claim_task("agent-worker", Duration::from_secs(60))
            .await
            .unwrap()
            .unwrap();
        if expired {
            sqlx::query("UPDATE tasks SET lease_until=now()-interval '1 second' WHERE id=$1")
                .bind(task.id)
                .execute(&pool)
                .await
                .unwrap();
        }
    }

    repository.recover_interrupted_agent_runs().await.unwrap();
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM agent_runs ORDER BY created_at")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(statuses.contains(&"running".to_owned()));
    assert!(statuses.contains(&"failed".to_owned()));
    let recovered: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tasks WHERE kind='agent_run.v1' AND status='succeeded'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recovered, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_stop_after_the_configured_tool_round_limit(pool: PgPool) {
    run_until_the_tool_round_limit(pool, Some(2)).await;
}

/// Each round used to nest inside the one before it, so a run overflowed its
/// thread's stack a few rounds in, long before the default limit.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_reach_the_default_tool_round_limit(pool: PgPool) {
    run_until_the_tool_round_limit(pool, None).await;
}

/// Runs a model that never stops asking for another read, with the given
/// round limit or the default one, and expects the run to fail at the limit.
async fn run_until_the_tool_round_limit(pool: PgPool, configured_rounds: Option<u16>) {
    let (_, api_server) = start_server(pool.clone()).await;
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider_requests = requests.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move || {
                    let round = provider_requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    async move {
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(format!(
                                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"call_{round}\",\"type\":\"function\",\"function\":{{\"name\":\"list_blueprints\",\"arguments\":\"{{}}\"}}}}]}}}}]}}\n\ndata: [DONE]\n\n"
                            )))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            "LLM_MAX_TOOL_ROUNDS" => configured_rounds.map(|rounds| rounds.to_string()),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "rounds")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            config.snapshot(),
        )
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();

    let run = repository.get_agent_run(run.id).await.unwrap();
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("tool_limit"));
    assert_eq!(
        requests.load(std::sync::atomic::Ordering::SeqCst),
        usize::from(config.max_tool_rounds)
    );
    if let Some(rounds) = configured_rounds {
        assert_eq!(config.max_tool_rounds, rounds);
    }
    api_server.abort();
    provider.abort();
}

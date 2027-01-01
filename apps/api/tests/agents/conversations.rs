//! Conversations: reads, replay, titles, search and record conversations.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_conversation_reads_and_persisted_sse_replay(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "nightly catalog review"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"].as_str().unwrap();
    let conversations: Value = client
        .get(format!("{base_url}/agent/conversations/search"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(conversations["items"][0]["id"], conversation["id"]);

    let message_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/report.pdf', 'ready')")
        .bind(file_id).bind(workspace_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"Review this report\"')")
        .bind(message_id).bind(conversation_id.parse::<Uuid>().unwrap()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4()).bind(workspace_id).bind(message_id).bind(file_id).execute(&pool).await.unwrap();
    let messages: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{conversation_id}/messages"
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
        messages["items"][0]["attachments"][0]["id"],
        file_id.to_string()
    );
    assert_eq!(
        messages["items"][0]["attachments"][0]["filename"],
        "report.pdf"
    );

    let run_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_base_url, model, finished_at) VALUES ($1, $2, $3, 'manual', 'skipped', 'https://provider.test/v1', 'test', now())")
        .bind(run_id).bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap()).bind(conversation_id.parse::<Uuid>().unwrap()).execute(&pool).await.unwrap();
    let event_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, 0, 'terminal', '{\"status\":\"skipped\"}')")
        .bind(event_id).bind(run_id).execute(&pool).await.unwrap();
    let response = client
        .get(format!("{base_url}/agent/runs/{run_id}/events"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let replay = response.text().await.unwrap();
    assert!(replay.contains(&format!("id: {event_id}")));
    assert!(replay.contains("event: terminal"));
    let run: Value = client
        .get(format!("{base_url}/agent/runs/{run_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(run["id"], run_id.to_string());
    assert_eq!(run["status"], "skipped");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn completed_conversation_gets_a_provider_generated_title(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_server = tokio::spawn(async move {
        axum::serve(provider_listener, Router::new().route("/v1/chat/completions", post(|| async {
            axum::Json(json!({"choices":[{"message":{"content":"\"Compare product prices\"","tool_calls":[]}}]}))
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
    let provider = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let repository =
        AttricatRepository::system(pool).for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(
            Some(BOOTSTRAP_OWNER_ID.parse().unwrap()),
            "Compare these items",
        )
        .await
        .unwrap();
    repository
        .append_conversation_message(conversation.id, None, "user", json!("Compare prices"))
        .await
        .unwrap();
    repository
        .append_conversation_message(
            conversation.id,
            None,
            "assistant",
            json!("The second item is cheaper"),
        )
        .await
        .unwrap();
    attricat_agent_runtime::conversation_title::maybe_generate_title(
        &repository,
        &provider,
        conversation.id,
        BOOTSTRAP_OWNER_ID.parse().unwrap(),
    )
    .await;
    let updated = repository.get_conversation(conversation.id).await.unwrap();
    assert_eq!(updated.title, "Compare product prices");
    assert_eq!(updated.title_source, "generated");
    let draft = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "Smart fill")
        .await
        .unwrap();
    repository
        .append_conversation_message(draft.id, None, "user", json!("Fill from the spec"))
        .await
        .unwrap();
    repository
        .append_conversation_message(
            draft.id,
            None,
            "assistant",
            json!({"draft_proposal":{"fields":{},"explanation":"Suggested a title"}}),
        )
        .await
        .unwrap();
    attricat_agent_runtime::conversation_title::maybe_generate_title(
        &repository,
        &provider,
        draft.id,
        BOOTSTRAP_OWNER_ID.parse().unwrap(),
    )
    .await;
    assert_eq!(
        repository
            .get_conversation(draft.id)
            .await
            .unwrap()
            .title_source,
        "generated"
    );
    provider_server.abort();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn conversation_search_paginates_and_manual_titles_win(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let repository =
        AttricatRepository::system(pool).for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let mut ids = Vec::new();
    for n in 0..32 {
        ids.push(
            repository
                .create_conversation(
                    Some(BOOTSTRAP_OWNER_ID.parse().unwrap()),
                    &format!("Review product {n}"),
                )
                .await
                .unwrap()
                .id,
        );
    }
    repository
        .append_conversation_message(ids[0], None, "user", json!("special request about sizing"))
        .await
        .unwrap();
    let client = authenticated_client();
    // The limit counts characters, so letters of several bytes take one each.
    for (length, status) in [(120, 200), (121, 422)] {
        let response = client
            .get(format!("{base_url}/agent/conversations/search"))
            .query(&[("q", "ż".repeat(length))])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{length} characters");
    }
    let first: Value = client
        .get(format!("{base_url}/agent/conversations/search?q=review"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 30);
    let cursor = first["next_cursor"].as_str().unwrap();
    let malformed = client
        .get(format!(
            "{base_url}/agent/conversations/search?cursor=invalid"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let second: Value = client
        .get(format!("{base_url}/agent/conversations/search"))
        .query(&[("q", "review"), ("cursor", cursor)])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(), 2);
    assert!(second["next_cursor"].is_null());
    let matching: Value = client
        .get(format!("{base_url}/agent/conversations/search?q=sizing"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(matching["items"][0]["id"], ids[0].to_string());
    // Text is matched as it was written, not as stored JSON escapes it.
    repository
        .append_conversation_message(ids[0], None, "user", json!("the \"XL\" size\\fit"))
        .await
        .unwrap();
    for (query, found) in [("\"xl\" SIZE\\fit", 1), ("\\\"xl", 0), ("fit\"", 0)] {
        let matching: Value = client
            .get(format!("{base_url}/agent/conversations/search"))
            .query(&[("q", query)])
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            matching["items"].as_array().unwrap().len(),
            found,
            "{query}"
        );
    }
    assert!(
        repository
            .set_generated_conversation_title(ids[0], "Sizing research")
            .await
            .unwrap()
    );
    assert!(
        !repository
            .set_generated_conversation_title(ids[0], "Overwrite")
            .await
            .unwrap()
    );
    let manual = repository
        .update_conversation_title(ids[1], "Human title")
        .await
        .unwrap();
    assert_eq!(manual.title_source, "manual");
    assert!(
        !repository
            .set_generated_conversation_title(ids[1], "Overwrite")
            .await
            .unwrap()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_conversations_validate_their_context_and_record(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let context = Uuid::new_v4();
    let invalid = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Record discussion","context_id":context}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let missing = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Record discussion","record_id":Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert!(!missing.status().is_success());
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: record_chat_test\nname: Record chat test\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let selected_context: Value = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code":"record-chat-context","data":{}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let created: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"About this record","record_id":record["id"],"context_id":selected_context["id"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let loaded: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{}",
            created["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(loaded["record_id"], record["id"]);
    assert_eq!(loaded["context_id"], selected_context["id"]);

    let second: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Another question","record_id":record["id"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let unattached: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"General question"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let list = |query: Vec<(&'static str, String)>| {
        let request = client
            .get(format!("{base_url}/agent/conversations/search"))
            .query(&query);
        async move {
            let page: Value = request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].clone())
                .collect::<Vec<_>>()
        }
    };
    let record_id = record["id"].as_str().unwrap().to_owned();
    assert_eq!(list(vec![]).await, vec![unattached["id"].clone()]);
    assert_eq!(
        list(vec![("record_id", record_id.clone())]).await,
        vec![second["id"].clone(), created["id"].clone()]
    );
    assert_eq!(
        list(vec![
            ("record_id", record_id.clone()),
            (
                "context_id",
                selected_context["id"].as_str().unwrap().to_owned()
            ),
        ])
        .await,
        vec![created["id"].clone()]
    );
    assert_eq!(list(vec![("scope", "all".into())]).await.len(), 3);
    let orphan_context = client
        .get(format!("{base_url}/agent/conversations/search"))
        .query(&[("context_id", selected_context["id"].as_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(orphan_context.status(), StatusCode::UNPROCESSABLE_ENTITY);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn conversation_detail_reports_a_read_only_agent(pool: PgPool) {
    let (base_url, server) = start_server_with_config(pool, |state| {
        let mut config = AgentProviderConfig::from_values(
            |_| None,
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap();
        config.read_only = true;
        state.agent_provider = Some(config);
    })
    .await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "demo"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let detail: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{}",
            conversation["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["read_only"], json!(true));
    assert_eq!(detail["title"], json!("demo"));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn text_the_database_cannot_store_is_the_callers_mistake(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    // Once in a text column, once inside stored JSON.
    let title = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "a\0b"}))
        .send()
        .await
        .unwrap();
    let context = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code": "nul_data", "data": {"note": "a\0b"}}))
        .send()
        .await
        .unwrap();
    for response in [title, context] {
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
    }
    server.abort();
}

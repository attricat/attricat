//! Conversation attachments: uploads, reconciliation and attached documents.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_retains_conversation_attachments(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    let message_id = Uuid::new_v4();
    let attached_file_id = Uuid::new_v4();
    let orphan_file_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'Attachment retention')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"Keep this file\"')")
        .bind(message_id)
        .bind(conversation_id)
        .execute(&pool)
        .await
        .unwrap();
    for file_id in [attached_file_id, orphan_file_id] {
        sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/report.pdf', 'ready')")
            .bind(file_id)
            .bind(workspace_id)
            .bind("0".repeat(64))
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(message_id)
        .bind(attached_file_id)
        .execute(&pool)
        .await
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();

    let attached_deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(attached_file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let orphan_deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(orphan_file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(attached_deleted_at.is_none());
    assert!(orphan_deleted_at.is_some());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_conversation_mutations_uploads_and_events_require_record_read(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let blueprint = create_blueprint(
        &owner,
        &base_url,
        "format_version: 1\ncode: conversation_access\nname: Conversation access\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    let record = create_record(&owner, &base_url, &blueprint).await;
    let conversation: Value = owner
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"record_id": record["id"], "title": "Private discussion"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let workspace = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let run_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_base_url, model) VALUES ($1, $2, $3, 'interactive', 'awaiting_approval', 'https://provider.test/v1', 'test')")
        .bind(run_id).bind(workspace).bind(conversation_id).execute(&pool).await.unwrap();
    let call_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_tool_calls (id, run_id, sequence, tool_name, arguments, state) VALUES ($1, $2, 0, 'test', '{}', 'pending_approval')")
        .bind(call_id).bind(run_id).execute(&pool).await.unwrap();

    let actor = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(actor)
        .bind(format!("{actor}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    let membership = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(actor)
    .execute(&pool)
    .await
    .unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let role = repository
        .create_workspace_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            "conversation-agent-only",
            &["agents.run".to_owned()],
        )
        .await
        .unwrap();
    repository
        .grant_workspace_member_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            membership,
            role,
            "workspace",
            workspace,
        )
        .await
        .unwrap();
    let client = reqwest::Client::builder()
        .default_headers(reqwest::header::HeaderMap::from_iter([
            (
                "x-attricat-user-id".parse().unwrap(),
                actor.to_string().parse().unwrap(),
            ),
            (
                "x-attricat-workspace-id".parse().unwrap(),
                workspace.to_string().parse().unwrap(),
            ),
        ]))
        .build()
        .unwrap();
    let conversation_url = format!("{base_url}/agent/conversations/{conversation_id}");
    let rename = client
        .patch(&conversation_url)
        .json(&json!({"title": "Changed"}))
        .send()
        .await
        .unwrap();
    assert_eq!(rename.status(), reqwest::StatusCode::FORBIDDEN);
    let delete = client.delete(&conversation_url).send().await.unwrap();
    assert_eq!(delete.status(), reqwest::StatusCode::FORBIDDEN);
    let upload = client
        .post(format!("{conversation_url}/uploads"))
        .multipart(Form::new().part("file", Part::bytes(b"hello".to_vec()).file_name("note.txt")))
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::FORBIDDEN);
    let events = client
        .get(format!("{base_url}/agent/runs/{run_id}/events"))
        .send()
        .await
        .unwrap();
    assert_eq!(events.status(), reqwest::StatusCode::FORBIDDEN);
    let approvals: Value = client
        .get(format!("{base_url}/agent/approvals"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approvals, json!({"items": []}));
    let scoped_approvals = client
        .get(format!(
            "{base_url}/agent/approvals?conversation_id={conversation_id}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(scoped_approvals.status(), reqwest::StatusCode::FORBIDDEN);
    let owner_approvals: Value = owner
        .get(format!("{base_url}/agent/approvals"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(owner_approvals["items"][0]["id"], call_id.to_string());
    for action in ["approve", "reject"] {
        let decision = client
            .post(format!("{base_url}/agent/tool-calls/{call_id}/{action}"))
            .send()
            .await
            .unwrap();
        assert_eq!(decision.status(), reqwest::StatusCode::FORBIDDEN);
    }
    let unchanged: Value = owner
        .get(&conversation_url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(unchanged["title"], "Private discussion");
    let renamed: Value = owner
        .patch(&conversation_url)
        .json(&json!({"title": "Owner discussion"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(renamed["title"], "Owner discussion");
    assert_eq!(
        owner
            .delete(&conversation_url)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::NO_CONTENT
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_skips_a_file_locked_by_an_attachment_transaction(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    let message_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'locked attachment')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, attachment_expires_at) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/locked-report.pdf', 'ready', now() - interval '1 second')")
        .bind(file_id)
        .bind(workspace_id)
        .bind("0".repeat(64))
        .execute(&pool)
        .await
        .unwrap();

    // This is the file-locking portion of append_conversation_message_with_attachments.
    // Reconciliation must skip it rather than decide from a stale absence of an attachment.
    let mut attachment = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM files WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL FOR UPDATE")
        .bind(file_id)
        .bind(workspace_id)
        .fetch_one(&mut *attachment)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"keep it\"')")
        .bind(message_id)
        .bind(conversation_id)
        .execute(&mut *attachment)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(message_id)
        .bind(file_id)
        .execute(&mut *attachment)
        .await
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();
    attachment.commit().await.unwrap();

    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1"
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );
    worker.reconcile().await.unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1"
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_first_rejects_deleted_and_cross_tenant_attachments(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let other_workspace_id = Uuid::new_v4();
    let conversation_id = Uuid::new_v4();
    let other_conversation_id = Uuid::new_v4();
    let deleted_file_id = Uuid::new_v4();
    let live_file_id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'attachment-other', 'Attachment other', 'attachment-other.local')")
        .bind(other_workspace_id).execute(&pool).await.unwrap();
    for (id, workspace, title) in [
        (conversation_id, workspace_id, "local"),
        (other_conversation_id, other_workspace_id, "other"),
    ] {
        sqlx::query("INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(workspace)
            .bind(title)
            .execute(&pool)
            .await
            .unwrap();
    }
    for (id, expires_at) in [
        (deleted_file_id, "now() - interval '1 second'"),
        (live_file_id, "now() + interval '1 hour'"),
    ] {
        sqlx::query(AssertSqlSafe(format!("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, attachment_expires_at) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/{id}', 'ready', {expires_at})")))
            .bind(id).bind(workspace_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
    }
    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();

    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    assert!(matches!(
        repository
            .append_conversation_message_with_attachments(
                conversation_id,
                None,
                "user",
                json!("too late"),
                &[deleted_file_id]
            )
            .await,
        Err(RepositoryError::NotFound("file"))
    ));
    let other_repository =
        AttricatRepository::system(pool.clone()).for_workspace(other_workspace_id);
    assert!(matches!(
        other_repository
            .append_conversation_message_with_attachments(
                other_conversation_id,
                None,
                "user",
                json!("not ours"),
                &[live_file_id]
            )
            .await,
        Err(RepositoryError::NotFound("file"))
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM conversation_message_attachments WHERE file_id = ANY($1)"
        )
        .bind(&[deleted_file_id, live_file_id][..])
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn standalone_conversation_upload_survives_reconciliation_until_attached(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Upload retention"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let upload: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(b"%PDF-1.4\nattachment".to_vec())
                    .file_name("attachment.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let file_id = upload["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        store,
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();
    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(deleted_at.is_none());

    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let other_conversation = repository
        .create_conversation(None, "Other conversation")
        .await
        .unwrap();
    assert!(
        repository
            .submit_agent_message(
                other_conversation.id,
                BOOTSTRAP_OWNER_ID.parse().unwrap(),
                json!("Steal attachment"),
                &[file_id],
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
            .conversation_messages(other_conversation.id)
            .await
            .unwrap()
            .is_empty()
    );
    let unrelated_file = Uuid::new_v4();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'private.pdf', 'private.pdf', 'application/pdf', 7, $3, 'files/private.pdf', 'ready')")
        .bind(unrelated_file)
        .bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap())
        .bind("0".repeat(64))
        .execute(&pool).await.unwrap();
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                BOOTSTRAP_OWNER_ID.parse().unwrap(),
                json!("Unrelated file"),
                &[unrelated_file],
                api::repository::ProviderSnapshot::chat_completions(
                    "https://provider.test/v1",
                    "test"
                )
            )
            .await
            .is_err()
    );
    let other_user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'another-agent@example.test')")
        .bind(other_user)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                other_user,
                json!("Another user's upload"),
                &[file_id],
                api::repository::ProviderSnapshot::chat_completions(
                    "https://provider.test/v1",
                    "test"
                )
            )
            .await
            .is_err()
    );
    repository
        .submit_agent_message(
            conversation_id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            json!("Read the attachment"),
            &[file_id],
            api::repository::ProviderSnapshot::chat_completions("https://provider.test/v1", "test"),
        )
        .await
        .unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT attachment_expires_at FROM files WHERE id = $1",
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );

    assert!(worker.run_once().await.unwrap());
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
    assert_eq!(messages["items"][0]["attachments"][0]["status"], "ready");

    let never_attached: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(b"%PDF-1.4\nnever attached".to_vec())
                    .file_name("never-attached.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let never_attached_id = never_attached["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    sqlx::query(
        "UPDATE files SET attachment_expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(never_attached_id)
    .execute(&pool)
    .await
    .unwrap();
    worker.reconcile().await.unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1",
        )
        .bind(never_attached_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_some()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agents_read_attached_documents_and_page_through_them(pool: PgPool) {
    const SPECIFICATION_DOCX: &[u8] =
        include_bytes!("../../../../crates/document-text/tests/fixtures/specification.docx");
    const PRICES_XLSX: &[u8] =
        include_bytes!("../../../../crates/document-text/tests/fixtures/prices.xlsx");
    const ENCRYPTED_PDF: &[u8] =
        include_bytes!("../../../../crates/document-text/tests/fixtures/encrypted.pdf");
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Documents"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();
    let upload = |name: &'static str, mime: &'static str, bytes: &'static [u8]| {
        let client = client.clone();
        let url = format!("{base_url}/agent/conversations/{conversation_id}/uploads");
        async move {
            let upload: Value = client
                .post(url)
                .multipart(
                    Form::new().part(
                        "file",
                        Part::bytes(bytes.to_vec())
                            .file_name(name)
                            .mime_str(mime)
                            .unwrap(),
                    ),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            upload["files"][0]["id"]
                .as_str()
                .unwrap()
                .parse::<Uuid>()
                .unwrap()
        }
    };
    let docx = upload(
        "specification.docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        SPECIFICATION_DOCX,
    )
    .await;
    let xlsx = upload(
        "prices.xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        PRICES_XLSX,
    )
    .await;
    let pdf = upload("locked.pdf", "application/pdf", ENCRYPTED_PDF).await;

    // The model reads the Prices sheet in a 12-character window.
    let requests = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let provider_requests = requests.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    let mut requests = provider_requests.lock().unwrap();
                    requests.push(request);
                    let body = if requests.len() == 1 {
                        let arguments = json!({"file_id": xlsx, "section": "prices", "limit": 12}).to_string();
                        format!(
                            "data: {}\n\ndata: [DONE]\n\n",
                            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_read","type":"function","function":{"name":"read_file","arguments":arguments}}]}}]})
                        )
                    } else {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Read.\"}}]}\n\ndata: [DONE]\n\n".to_owned()
                    };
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
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let run = repository
        .submit_agent_message(
            conversation_id,
            owner,
            json!("What do these say?"),
            &[docx, xlsx, pdf],
            config.snapshot(),
        )
        .await
        .unwrap();
    let provider_client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let object_store: Arc<dyn api::storage::ObjectStore> = store.clone();
    // The file worker has not run: the text is extracted on demand.
    api::agent_runner::run(
        &repository,
        &provider_client,
        &object_store,
        run.id,
        conversation_id,
    )
    .await
    .unwrap();
    assert_eq!(
        repository.get_agent_run(run.id).await.unwrap().status,
        AgentRunStatus::Completed
    );
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    let user_message = requests[0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "user")
        .unwrap()
        .to_string();
    assert!(
        user_message.contains("# Widget specification"),
        "{user_message}"
    );
    assert!(user_message.contains("| Part | Weight |"), "{user_message}");
    assert!(
        user_message.contains("the document has no readable text (encrypted)"),
        "{user_message}"
    );
    let tool_message = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool")
        .unwrap()
        .to_string();
    assert!(
        tool_message.contains("Contents of prices.xlsx, section prices (characters 0-12 of 66; call read_file with section prices and offset 12 for more)"),
        "{tool_message}"
    );
    assert!(tool_message.contains("## Sheet: P"), "{tool_message}");

    // Once the worker has recorded why a document has no text, read_file
    // reports it before any provider round.
    let worker = FileWorker::new(
        pool.clone(),
        store,
        WorkerConfig {
            worker_id: "document-test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    while worker.run_once().await.unwrap() {}
    let error = execute_read(
        &repository,
        owner,
        workspace,
        "read_file",
        json!({"file_id": pdf}),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            error,
            ToolError::Coded {
                code: "document_text_unavailable",
                ..
            }
        ),
        "{error}"
    );
    let read = execute_read(
        &repository,
        owner,
        workspace,
        "read_file",
        json!({"file_id": docx, "section": "body", "offset": 5}),
    )
    .await
    .unwrap();
    assert_eq!(read["section"], json!("body"));
    assert_eq!(read["offset"], json!(5));
    // Another reader's agent cannot read someone else's attachment.
    let reader = member_with_role(
        &pool,
        create_role(&pool, "document_reader", &["records.read"]).await,
    )
    .await;
    let error = execute_read(
        &repository,
        reader,
        workspace,
        "read_file",
        json!({"file_id": docx}),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ToolError::Forbidden), "{error}");
    server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn smart_fill_reads_attached_documents(pool: PgPool) {
    const SPECIFICATION_PDF: &[u8] =
        include_bytes!("../../../../crates/document-text/tests/fixtures/specification.pdf");
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: spec_sheet\nname: Spec sheet\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record_id: Uuid = create_record(&client, &base_url, &blueprint).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Fill", "record_id": record_id}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();
    let upload: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(SPECIFICATION_PDF.to_vec())
                    .file_name("specification.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let file_id: Uuid = upload["files"][0]["id"].as_str().unwrap().parse().unwrap();

    let request = Arc::new(std::sync::Mutex::new(Value::Null));
    let provider_request = request.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(body): axum::Json<Value>| {
                    *provider_request.lock().unwrap() = body;
                    let arguments = json!({"fields": {"title": "Widget specification"}, "explanation": "From the PDF."}).to_string();
                    // Smart fill asks for one complete, non-streamed answer.
                    async move {
                        axum::Json(json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_fill","type":"function","function":{"name":"propose_record_form_values","arguments":arguments}}]}}]}))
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
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let proposal = api::smart_fill::propose_record_form_values(
        &repository,
        store.as_ref(),
        &config,
        BOOTSTRAP_OWNER_ID.parse().unwrap(),
        api::smart_fill::SmartFillRequest {
            record_id,
            context_id: None,
            is_default_context: true,
            content: "Fill the title from the specification".to_owned(),
            conversation_id: Some(conversation_id),
            draft_values: Default::default(),
            attachment_ids: vec![file_id],
            language: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(proposal.fields["title"], "Widget specification");
    let request = request.lock().unwrap().to_string();
    assert!(
        request.contains("Attachment specification.pdf:\\n--- Page 1 ---"),
        "{request}"
    );
    assert!(request.contains("brushed aluminium"), "{request}");
    server.abort();
    provider.abort();
}

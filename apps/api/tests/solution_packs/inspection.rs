//! Inspecting pack archives: authentication, permissions, media types, limits and safe summaries.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn inspection_requires_authentication_and_solution_pack_permission(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let archive = valid_archive();

    let unauthenticated = inspect(&Client::new(), &base_url, archive.clone()).await;
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauthenticated.json::<Value>().await.unwrap()["error"]["code"],
        "unauthenticated"
    );

    let viewer_id = create_principal_with_role(
        &pool,
        "solution-pack-viewer@example.test",
        "00000000-0000-4000-8000-000000000104",
    )
    .await;
    let unauthorized = inspect(&principal_client(viewer_id), &base_url, archive.clone()).await;
    assert_eq!(unauthorized.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        unauthorized.json::<Value>().await.unwrap()["error"]["code"],
        "forbidden"
    );

    assert_eq!(
        inspect(&authenticated_client(), &base_url, archive.clone())
            .await
            .status(),
        StatusCode::OK
    );

    let admin_id = create_principal_with_role(
        &pool,
        "solution-pack-admin@example.test",
        "00000000-0000-4000-8000-000000000102",
    )
    .await;
    assert_eq!(
        inspect(&principal_client(admin_id), &base_url, archive)
            .await
            .status(),
        StatusCode::OK
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn inspection_enforces_personal_access_token_permission_subset(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let owner = authenticated_client();
    let denied_secret = create_pat(&owner, &base_url, &["contexts.read"]).await;
    let permitted_secret = create_pat(&owner, &base_url, &["solution_packs.manage"]).await;

    let denied = inspect(&bearer_client(&denied_secret), &base_url, valid_archive()).await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        denied.json::<Value>().await.unwrap()["error"]["code"],
        "forbidden"
    );
    assert_eq!(
        inspect(
            &bearer_client(&permitted_secret),
            &base_url,
            valid_archive()
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        create_plan(
            &bearer_client(&denied_secret),
            &base_url,
            valid_archive(),
            "pat"
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let plan = create_plan(
        &bearer_client(&permitted_secret),
        &base_url,
        valid_archive(),
        "pat",
    )
    .await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    let plan_id = plan["id"].as_str().unwrap();
    assert_eq!(
        apply_plan(&bearer_client(&denied_secret), &base_url, plan_id)
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let application = apply_plan(&bearer_client(&permitted_secret), &base_url, plan_id).await;
    assert_eq!(application.status(), StatusCode::OK);
    let application = application.json::<Value>().await.unwrap();
    let checks_url = format!(
        "{base_url}/solution-packs/applications/{}/checks",
        application["id"].as_str().unwrap()
    );
    assert_eq!(
        bearer_client(&denied_secret)
            .post(&checks_url)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        bearer_client(&permitted_secret)
            .post(&checks_url)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn inspection_requires_browser_session_csrf(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let hash = hash_password(&Password::new("correct horse battery staple")).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let client = Client::new();
    let login = client
        .post(format!("{base_url}/auth/login"))
        .json(&json!({
            "login_identifier": "default.local",
            "email": "api-test-owner@example.test",
            "password": "correct horse battery staple"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let (session, csrf) = session_cookies(&login);
    let cookie = format!("{session}; {csrf}");

    let missing_csrf = client
        .post(format!("{base_url}/solution-packs/inspect"))
        .header("content-type", "application/zstd")
        .header("cookie", &cookie)
        .body(valid_archive())
        .send()
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        missing_csrf.json::<Value>().await.unwrap()["error"]["code"],
        "csrf_failed"
    );

    let csrf_value = csrf.split_once('=').unwrap().1;
    let valid_csrf = client
        .post(format!("{base_url}/solution-packs/inspect"))
        .header("content-type", "application/zstd")
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .body(valid_archive())
        .send()
        .await
        .unwrap();
    assert_eq!(valid_csrf.status(), StatusCode::OK);

    let missing_plan_csrf = client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix=csrf&blueprint_publication=draft"
        ))
        .header("content-type", "application/zstd")
        .header("cookie", &cookie)
        .body(valid_archive())
        .send()
        .await
        .unwrap();
    assert_eq!(missing_plan_csrf.status(), StatusCode::FORBIDDEN);
    let valid_plan_csrf = client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix=csrf&blueprint_publication=draft"
        ))
        .header("content-type", "application/zstd")
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .body(valid_archive())
        .send()
        .await
        .unwrap();
    assert_eq!(valid_plan_csrf.status(), StatusCode::CREATED);
    let multipart_form = || {
        reqwest::multipart::Form::new().part(
            "archive",
            reqwest::multipart::Part::bytes(valid_archive())
                .mime_str("application/zstd")
                .unwrap(),
        )
    };
    let missing_multipart_csrf = client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix=csrf_multi&blueprint_publication=draft"
        ))
        .header("cookie", &cookie)
        .multipart(multipart_form())
        .send()
        .await
        .unwrap();
    assert_eq!(missing_multipart_csrf.status(), StatusCode::FORBIDDEN);
    let valid_multipart_csrf = client
        .post(format!(
            "{base_url}/solution-packs/plans?prefix=csrf_multi&blueprint_publication=draft"
        ))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .multipart(multipart_form())
        .send()
        .await
        .unwrap();
    assert_eq!(valid_multipart_csrf.status(), StatusCode::CREATED);

    let plan = valid_plan_csrf.json::<Value>().await.unwrap();
    let apply_url = format!(
        "{base_url}/solution-packs/plans/{}/apply",
        plan["id"].as_str().unwrap()
    );
    let missing_apply_csrf = client
        .post(&apply_url)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(missing_apply_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        missing_apply_csrf.json::<Value>().await.unwrap()["error"]["code"],
        "csrf_failed"
    );
    let valid_apply_csrf = client
        .post(apply_url)
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .send()
        .await
        .unwrap();
    assert_eq!(valid_apply_csrf.status(), StatusCode::OK);
    let application = valid_apply_csrf.json::<Value>().await.unwrap();
    let checks_url = format!(
        "{base_url}/solution-packs/applications/{}/checks",
        application["id"].as_str().unwrap()
    );
    let missing_checks_csrf = client
        .post(&checks_url)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(missing_checks_csrf.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        missing_checks_csrf.json::<Value>().await.unwrap()["error"]["code"],
        "csrf_failed"
    );
    assert_eq!(
        client
            .post(checks_url)
            .header("cookie", &cookie)
            .header("x-attricat-csrf", csrf_value)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn inspection_rejects_missing_or_wrong_media_type_and_invalid_archives(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();

    for content_type in [None, Some("application/octet-stream")] {
        let mut request = client
            .post(format!("{base_url}/solution-packs/inspect"))
            .body(valid_archive());
        if let Some(content_type) = content_type {
            request = request.header("content-type", content_type);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"]["code"],
            "unsupported_media_type"
        );
    }

    let case_variant = client
        .post(format!("{base_url}/solution-packs/inspect"))
        .header("content-type", "Application/Zstd")
        .body(valid_archive())
        .send()
        .await
        .unwrap();
    assert_eq!(case_variant.status(), StatusCode::OK);

    let invalid = inspect(&client, &base_url, b"not a zstd archive".to_vec()).await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error = invalid.json::<Value>().await.unwrap();
    assert_eq!(error["error"]["code"], "invalid_input");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("solution-pack archive")
    );

    let invalid_blueprint = br#"
format_version: 1
code: product
name: Product
kind: record
leaked: SENSITIVE_MARKER
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;
    let invalid = inspect(
        &client,
        &base_url,
        archive_with_blueprint(invalid_blueprint),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = invalid.text().await.unwrap();
    assert!(!body.contains("SENSITIVE_MARKER"));
    let error: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        error["error"]["message"],
        "blueprint 'blueprints/product' is invalid"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn legacy_context_declarations_are_rejected_by_inspection_and_planning(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let contexts_before: i64 = sqlx::query_scalar("SELECT count(*) FROM attribute_contexts")
        .fetch_one(&pool)
        .await
        .unwrap();
    let plans_before: i64 = sqlx::query_scalar("SELECT count(*) FROM solution_pack_plans")
        .fetch_one(&pool)
        .await
        .unwrap();

    let inspection = inspect(&client, &base_url, archive_with_rejected_context_resource()).await;
    assert_eq!(inspection.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        inspection.json::<Value>().await.unwrap()["error"]["code"],
        "invalid_input"
    );
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_rejected_context_resource(),
        "rejected",
    )
    .await;
    assert_eq!(plan.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        plan.json::<Value>().await.unwrap()["error"]["code"],
        "invalid_input"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM attribute_contexts")
            .fetch_one(&pool)
            .await
            .unwrap(),
        contexts_before
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM solution_pack_plans")
            .fetch_one(&pool)
            .await
            .unwrap(),
        plans_before
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn valid_inspection_returns_only_safe_summaries_without_persisting(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let archive = valid_archive();
    let archive_sha256 = digest(&archive);
    let blueprints_before: i64 = sqlx::query_scalar("SELECT count(*) FROM blueprints")
        .fetch_one(&pool)
        .await
        .unwrap();
    let contexts_before: i64 = sqlx::query_scalar("SELECT count(*) FROM attribute_contexts")
        .fetch_one(&pool)
        .await
        .unwrap();

    let response = inspect(&authenticated_client(), &base_url, archive).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body_text = response.text().await.unwrap();
    assert!(body_text.len() <= MAX_SOLUTION_PACK_INSPECTION_RESPONSE_BYTES);
    assert!(
        body_text.len() <= 1024 * 1024,
        "response must fit the CLI limit"
    );
    assert!(!body_text.contains("BLUEPRINT_SOURCE_SECRET"));
    let body: Value = serde_json::from_str(&body_text).unwrap();
    assert_eq!(
        body.as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([
            "archive_sha256",
            "extensions",
            "guidance",
            "manifest",
            "resources",
            "sample_data",
            "seeds",
            "warnings",
        ])
    );
    assert_eq!(
        body["seeds"],
        json!({"prerequisites":[],"contexts":[],"rules":[],"workflows":[],"saved_searches":[]})
    );
    assert_eq!(body["guidance"]["setup_checklist_items"], 0);
    assert_eq!(body["guidance"]["checks"], json!([]));
    assert_eq!(body["archive_sha256"], archive_sha256);
    assert_eq!(body["manifest"]["id"], "attricat.ecommerce");
    assert_eq!(body["manifest"]["version"], "1.2.0");
    assert_eq!(
        body["resources"]["blueprints"][0]["key"],
        "blueprints/product"
    );
    assert_eq!(body["resources"]["blueprints"][0]["code"], "product");
    assert_eq!(body["resources"]["blueprints"][0]["includes"], json!([]));
    assert!(body["resources"].get("contexts").is_none());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM blueprints")
            .fetch_one(&pool)
            .await
            .unwrap(),
        blueprints_before
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM attribute_contexts")
            .fetch_one(&pool)
            .await
            .unwrap(),
        contexts_before
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn inspection_enforces_the_32_mib_compressed_body_limit(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let oversized = vec![0_u8; 32 * 1024 * 1024 + 1];
    let response = inspect(&authenticated_client(), &base_url, oversized).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "error": {
                "code": "payload_too_large",
                "message": "request body exceeds the configured size limit"
            }
        })
    );
    server.abort();
}

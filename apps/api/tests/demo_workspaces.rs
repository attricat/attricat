//! A demo workspace next to a normal one on the same installation: the demo
//! restrictions, sample sign-ins and resets apply to the demo workspace only,
//! and its public credentials reach nothing else.

use crate::{
    operator_solution_packs::{SAMPLE_PACK, finished, operator, start},
    support::*,
    workspace_isolation::{client, fingerprint},
};
use std::{sync::Arc, time::Duration};

use api::account::{Password, hash_password};
use reqwest::{Method, Response};
use sha2::{Digest, Sha256};

/// The login identifier of the workspace that becomes the demo.
const DEMO_IDENTIFIER: &str = "demo.example";
const SAMPLE_PASSWORD: &str = "visit-the-demo-1";
const OWNER_EMAIL: &str = "api-test-owner@example.test";
const OWNER_PASSWORD: &str = "correct horse battery staple 1";
const MAIL_ATTEMPTS: usize = 100;
const MAIL_INTERVAL: Duration = Duration::from_millis(20);
const INVITATION_SECRET: &str = "demo-test-invitation-secret";

fn editor() -> String {
    format!("editor@{DEMO_IDENTIFIER}")
}

async fn controls(base: &str, workspace: Uuid, demo: bool) -> Response {
    operator(
        base,
        Method::PUT,
        &format!("workspaces/{workspace}/controls"),
        Some(json!({"extension_allowlist": null, "agents_enabled": true, "demo": demo})),
    )
    .await
}

async fn sample_accounts(base: &str, workspace: Uuid, body: Value) -> Response {
    operator(
        base,
        Method::PUT,
        &format!("workspaces/{workspace}/sample-accounts"),
        Some(body),
    )
    .await
}

/// The bootstrap workspace stays a normal one; the second one, which the
/// bootstrap owner also owns, becomes a demo.
async fn demo_workspace(pool: &PgPool, base: &str) -> Uuid {
    let demo = create_workspace(pool, DEMO_IDENTIFIER, Some(bootstrap_owner_id())).await;
    expect_status(controls(base, demo, true).await, StatusCode::OK).await;
    demo
}

async fn session_server(pool: &PgPool, mail: Arc<TestMailDelivery>) -> (String, JoinHandle<()>) {
    start_configured_session_server(pool.clone(), mail, with_operator_token).await
}

async fn login(base: &str, identifier: Option<&str>, email: &str, password: &str) -> Response {
    let mut body = json!({"email": email, "password": password});
    if let Some(identifier) = identifier {
        body["login_identifier"] = json!(identifier);
    }
    Client::new()
        .post(format!("{base}/auth/login"))
        .json(&body)
        .send()
        .await
        .unwrap()
}

/// A browser signed in to the demo workspace as its sample editor.
async fn editor_session(base: &str) -> (String, String) {
    let response = login(base, Some(DEMO_IDENTIFIER), &editor(), SAMPLE_PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    session_cookies(&response)
}

async fn send(
    base: &str,
    (cookie, csrf): &(String, String),
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Response {
    let request = Client::new()
        .request(method, format!("{base}{path}"))
        .header("cookie", cookie)
        .header("x-attricat-csrf", csrf);
    match body {
        Some(body) => request.json(&body),
        None => request,
    }
    .send()
    .await
    .unwrap()
}

async fn sample_logins(base: &str, identifier: &str) -> Value {
    let response = Client::new()
        .get(format!("{base}/auth/sample-logins"))
        .query(&[("login_identifier", identifier)])
        .send()
        .await
        .unwrap();
    expect_status(response, StatusCode::OK).await
}

/// Every workspace change the demo restrictions cover, as the workspace's
/// owner makes it.
fn restricted_requests(
    client: &Client,
    base: &str,
    workspace: Uuid,
) -> Vec<reqwest::RequestBuilder> {
    let member = Uuid::new_v4();
    let grant = Uuid::new_v4();
    let role = Uuid::new_v4();
    let install = Uuid::new_v4();
    let application = Uuid::new_v4();
    let plan = Uuid::new_v4();
    vec![
        client
            .put(format!("{base}/workspace/members/{member}"))
            .json(&json!({ "state": "inactive" })),
        client
            .post(format!("{base}/workspace/members/{member}/grants"))
            .json(&json!({ "role_id": role, "scope_type": "workspace", "scope_target_id": workspace })),
        client.delete(format!("{base}/workspace/members/{member}/grants/{grant}")),
        client.post(format!("{base}/workspace/members/{member}/transfer-ownership")),
        client
            .post(format!("{base}/workspace/invitations"))
            .json(&json!({ "email": "someone@example.test", "role_id": role, "scope_type": "workspace",
                "scope_target_id": workspace, "expires_at": "2099-01-01T00:00:00Z" })),
        client
            .post(format!("{base}/workspace/users"))
            .json(&json!({ "email": "someone@example.test", "role_id": role, "scope_type": "workspace", "scope_target_id": workspace })),
        client.post(format!("{base}/extensions/sideload")),
        client
            .post(format!("{base}/extensions"))
            .json(&json!({ "owner": "acme", "repository": "extension", "release_id": 1 })),
        client
            .post(format!("{base}/extension-registries"))
            .json(&json!({ "source": "acme/extensions" })),
        client
            .put(format!("{base}/workspace/two-step-requirement"))
            .json(&json!({ "required": false })),
        client.delete(format!("{base}/workspace/identity-provider")),
        client
            .post(format!("{base}/solution-packs/installs"))
            .json(&json!({ "pack_id": "acme.crm" })),
        client.post(format!("{base}/solution-packs/installs/{install}/start")),
        client
            .post(format!("{base}/solution-packs/applications/{application}/undo"))
            .json(&json!({ "fingerprint": "unknown" })),
        client.post(format!("{base}/solution-packs/plans/{plan}/apply")),
    ]
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn demo_restrictions_apply_only_to_the_demo_workspace(pool: PgPool) {
    let (base, server, _catalog) = start(&pool).await;
    let normal = bootstrap_workspace_id();
    let demo = demo_workspace(&pool, &base).await;

    for request in restricted_requests(&client(demo), &base, demo) {
        let response = request.send().await.unwrap();
        let route = format!("{} {}", response.status(), response.url().path());
        let body = expect_status(response, StatusCode::FORBIDDEN).await;
        assert_eq!(body["error"]["code"], "disabled_in_demo", "{route}: {body}");
    }
    // The same owner, in a workspace that is not a demo, gets past the demo
    // check to the request's own answer.
    for request in restricted_requests(&client(normal), &base, normal) {
        let response = request.send().await.unwrap();
        let route = response.url().path().to_owned();
        let (_, body) = status_json(response).await;
        assert_ne!(body["error"]["code"], "disabled_in_demo", "{route}: {body}");
    }
    // A workspace setting is really changed in the normal workspace.
    let changed = client(normal)
        .put(format!("{base}/workspace/two-step-requirement"))
        .json(&json!({ "required": false }))
        .send()
        .await
        .unwrap();
    expect_status(changed, StatusCode::OK).await;

    // The web app offers no solutions in the demo workspace.
    for (workspace, offered) in [(demo, false), (normal, true)] {
        let response = client(workspace)
            .get(format!("{base}/auth/session"))
            .send()
            .await
            .unwrap();
        let body = expect_status(response, StatusCode::OK).await;
        assert_eq!(
            body["capabilities"]["solution_packs_manage"], offered,
            "{body}"
        );
    }

    // The agent only reads in the demo workspace.
    for (workspace, read_only) in [(demo, true), (normal, false)] {
        let conversation = Uuid::new_v4();
        sqlx::query("INSERT INTO conversations (id, workspace_id, created_by_user_id, title) VALUES ($1, $2, $3, 'Chat')")
            .bind(conversation)
            .bind(workspace)
            .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
            .execute(&pool)
            .await
            .unwrap();
        let response = client(workspace)
            .get(format!("{base}/agent/conversations/{conversation}"))
            .send()
            .await
            .unwrap();
        let body = expect_status(response, StatusCode::OK).await;
        assert_eq!(body["read_only"], read_only, "{body}");
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_logins_appear_only_on_the_demo_workspace_sign_in_page(pool: PgPool) {
    let (base, server, _catalog) = start(&pool).await;
    let normal = bootstrap_workspace_id();
    let demo = demo_workspace(&pool, &base).await;

    // Only a demo workspace takes sample accounts.
    expect_error(
        sample_accounts(&base, normal, json!({})).await,
        StatusCode::CONFLICT,
        "workspace_not_demo",
    )
    .await;
    expect_error(
        sample_accounts(&base, demo, json!({"password": "short"})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "password_missing_number",
    )
    .await;
    let generated = expect_status(
        sample_accounts(&base, demo, json!({})).await,
        StatusCode::OK,
    )
    .await;
    let generated_password = generated["password"].as_str().unwrap().to_owned();
    assert!(generated_password.len() >= 12, "{generated}");
    let published = expect_status(
        sample_accounts(&base, demo, json!({"password": SAMPLE_PASSWORD})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        published,
        json!({
            "login_identifier": DEMO_IDENTIFIER,
            "password": SAMPLE_PASSWORD,
            "accounts": [
                {"role": "viewer", "email": format!("viewer@{DEMO_IDENTIFIER}")},
                {"role": "editor", "email": editor()},
                {"role": "admin", "email": format!("admin@{DEMO_IDENTIFIER}")},
            ],
        })
    );
    // Repeating it changes nothing.
    let repeated = sample_accounts(&base, demo, json!({"password": SAMPLE_PASSWORD})).await;
    assert_eq!(expect_status(repeated, StatusCode::OK).await, published);
    let read = operator(
        &base,
        Method::GET,
        &format!("workspaces/{demo}/sample-accounts"),
        None,
    )
    .await;
    assert_eq!(expect_status(read, StatusCode::OK).await, published);

    let shown = sample_logins(&base, DEMO_IDENTIFIER).await;
    assert_eq!(shown["demo"], true);
    assert_eq!(shown["password"], SAMPLE_PASSWORD);
    assert_eq!(shown["accounts"], published["accounts"]);
    // Identifiers are matched as the sign-in page normalizes them.
    assert_eq!(sample_logins(&base, " Demo.Example ").await, shown);
    for other in ["default.local", "nobody.example"] {
        assert_eq!(sample_logins(&base, other).await, Value::Null, "{other}");
    }
    // Without an identifier only the deployment's own samples are offered,
    // and this deployment seeds none.
    let response = Client::new()
        .get(format!("{base}/auth/sample-logins"))
        .send()
        .await
        .unwrap();
    assert_eq!(expect_status(response, StatusCode::OK).await, Value::Null);

    // The published password is public, so demo stays on while it is.
    expect_error(
        controls(&base, demo, false).await,
        StatusCode::CONFLICT,
        "demo_sample_accounts_exist",
    )
    .await;
    let withdrawn = operator(
        &base,
        Method::DELETE,
        &format!("workspaces/{demo}/sample-accounts"),
        None,
    )
    .await;
    assert_eq!(withdrawn.status(), StatusCode::NO_CONTENT);
    assert_eq!(sample_logins(&base, DEMO_IDENTIFIER).await, Value::Null);
    let read = operator(
        &base,
        Method::GET,
        &format!("workspaces/{demo}/sample-accounts"),
        None,
    )
    .await;
    expect_error(read, StatusCode::NOT_FOUND, "not_found").await;
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM local_password_credentials c JOIN workspace_sample_accounts s ON s.user_id = c.user_id",
        )
        .await,
        0
    );
    expect_status(controls(&base, demo, false).await, StatusCode::OK).await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn demo_credentials_cannot_reach_the_other_workspace(pool: PgPool) {
    let (operator_base, operator_server, _catalog) = start(&pool).await;
    let mail = Arc::new(TestMailDelivery::default());
    let (base, server) = session_server(&pool, mail.clone()).await;
    let normal = bootstrap_workspace_id();
    let demo = demo_workspace(&pool, &operator_base).await;
    let owner_hash = hash_password(&Password::new(OWNER_PASSWORD)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .bind(owner_hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_verified_at = now() WHERE email = $1")
        .bind(OWNER_EMAIL)
        .execute(&pool)
        .await
        .unwrap();

    // An address that is already someone's in the normal workspace cannot
    // become a sample account.
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(Uuid::new_v4())
        .bind(format!("viewer@{DEMO_IDENTIFIER}"))
        .execute(&pool)
        .await
        .unwrap();
    let invited = client(normal)
        .post(format!("{operator_base}/workspace/invitations"))
        .json(&json!({ "email": format!("viewer@{DEMO_IDENTIFIER}"), "role_id": VIEWER_ROLE_ID,
            "scope_type": "workspace", "scope_target_id": normal, "expires_at": "2099-01-01T00:00:00Z" }))
        .send()
        .await
        .unwrap();
    assert!(invited.status().is_success(), "{}", invited.status());
    let body = expect_error(
        sample_accounts(&operator_base, demo, json!({"password": SAMPLE_PASSWORD})).await,
        StatusCode::CONFLICT,
        "sample_account_taken",
    )
    .await;
    assert_eq!(
        body["error"]["details"]["email"],
        format!("viewer@{DEMO_IDENTIFIER}")
    );
    sqlx::query("UPDATE workspace_invitations SET revoked_at = now() WHERE invitee_email = $1")
        .bind(format!("viewer@{DEMO_IDENTIFIER}"))
        .execute(&pool)
        .await
        .unwrap();
    expect_status(
        sample_accounts(&operator_base, demo, json!({"password": SAMPLE_PASSWORD})).await,
        StatusCode::OK,
    )
    .await;

    // The sample password opens the demo workspace and nothing else.
    let refused = login(&base, Some("default.local"), &editor(), SAMPLE_PASSWORD).await;
    assert!(refused.status().is_client_error(), "{}", refused.status());
    let editor_browser = editor_session(&base).await;
    let workspaces = send(
        &base,
        &editor_browser,
        Method::GET,
        "/auth/workspaces",
        None,
    )
    .await;
    let workspaces = expect_status(workspaces, StatusCode::OK).await;
    let listed: Vec<&str> = workspaces
        .as_array()
        .or_else(|| workspaces["workspaces"].as_array())
        .unwrap()
        .iter()
        .map(|workspace| workspace["login_identifier"].as_str().unwrap())
        .collect();
    assert_eq!(listed, [DEMO_IDENTIFIER]);
    let switched = send(
        &base,
        &editor_browser,
        Method::POST,
        "/auth/workspaces/switch",
        Some(json!({ "workspace_id": normal })),
    )
    .await;
    assert!(switched.status().is_client_error(), "{}", switched.status());

    // Account-wide changes are refused for the shared accounts.
    let session = send(&base, &editor_browser, Method::GET, "/auth/session", None).await;
    let session = expect_status(session, StatusCode::OK).await;
    assert_eq!(session["password_change_available"], false);
    let two_step = send(&base, &editor_browser, Method::GET, "/auth/two-step", None).await;
    assert_eq!(
        expect_status(two_step, StatusCode::OK).await["available"],
        false
    );
    for (method, path, body) in [
        (
            Method::POST,
            "/auth/password",
            json!({"current_password": SAMPLE_PASSWORD, "new_password": "a new password 1"}),
        ),
        (Method::POST, "/auth/two-step/totp", json!({})),
        (
            Method::POST,
            "/auth/two-step/disable",
            json!({"code": "000000"}),
        ),
        (Method::POST, "/auth/oidc/link", json!({})),
    ] {
        let response = send(&base, &editor_browser, method, path, Some(body)).await;
        expect_error(response, StatusCode::FORBIDDEN, "disabled_in_demo").await;
    }

    // A reset for the sample account sends nothing, and answers as for anyone.
    for email in [editor(), OWNER_EMAIL.to_owned()] {
        let response = Client::new()
            .post(format!("{base}/auth/password-reset"))
            .json(&json!({ "email": email }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    let mut delivered = 0;
    for _ in 0..MAIL_ATTEMPTS {
        delivered = mail.password_resets(OWNER_EMAIL).await;
        if delivered > 0 {
            break;
        }
        tokio::time::sleep(MAIL_INTERVAL).await;
    }
    assert_eq!(delivered, 1, "the normal account's reset is sent");
    assert_eq!(mail.password_resets(&editor()).await, 0);

    // The owner, who is also a member of the normal workspace, keeps account
    // changes outside the demo.
    let owner = login(&base, Some("default.local"), OWNER_EMAIL, OWNER_PASSWORD).await;
    let owner = session_cookies(&owner);
    let session = expect_status(
        send(&base, &owner, Method::GET, "/auth/session", None).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(session["password_change_available"], true);
    server.abort();
    operator_server.abort();
}

/// Anyone can sign in as a sample account, so an invitation from another
/// workspace, which signing in would accept, is refused.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_sample_account_cannot_accept_another_workspace_invitation(pool: PgPool) {
    let (base, server, _catalog) = start(&pool).await;
    let normal = bootstrap_workspace_id();
    let demo = demo_workspace(&pool, &base).await;
    expect_status(
        sample_accounts(&base, demo, json!({"password": SAMPLE_PASSWORD})).await,
        StatusCode::OK,
    )
    .await;
    let (session_base, session_server) =
        session_server(&pool, Arc::new(TestMailDelivery::default())).await;
    let invited = client(normal)
        .post(format!("{base}/workspace/invitations"))
        .json(
            &json!({ "email": editor(), "role_id": VIEWER_ROLE_ID, "scope_type": "workspace",
            "scope_target_id": normal, "expires_at": "2099-01-01T00:00:00Z" }),
        )
        .send()
        .await
        .unwrap();
    expect_success(invited).await;
    // The trusted-header server mailed the invitation to its own mailbox, so
    // the test gives it a secret it knows, digested as sign-in digests it.
    sqlx::query("UPDATE workspace_invitations SET token_digest = $2 WHERE invitee_email = $1")
        .bind(editor())
        .bind(Sha256::digest(INVITATION_SECRET.as_bytes()).to_vec())
        .execute(&pool)
        .await
        .unwrap();
    let response = Client::new()
        .post(format!("{session_base}/auth/login"))
        .json(&json!({
            "login_identifier": "default.local",
            "email": editor(),
            "password": SAMPLE_PASSWORD,
            "invitation_secret": INVITATION_SECRET,
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error(), "{}", response.status());
    assert_eq!(
        count(
            &pool,
            &format!(
                "SELECT count(*) FROM workspace_memberships m JOIN users u ON u.id = m.user_id \
                 WHERE u.email = '{}' AND m.workspace_id = '{normal}'",
                editor()
            ),
        )
        .await,
        0
    );
    session_server.abort();
    server.abort();
}

async fn demo_reset(base: &str, workspace: Uuid, solution_pack: Value) -> Response {
    operator(
        base,
        Method::POST,
        &format!("workspaces/{workspace}/demo-reset"),
        Some(json!({ "solution_pack": solution_pack })),
    )
    .await
}

/// The workspace's rows, without its usage counts, which background
/// reconciliation refreshes on its own.
async fn data(
    pool: &PgPool,
    workspace: Uuid,
) -> std::collections::BTreeMap<String, Option<String>> {
    let mut rows = fingerprint(pool, workspace).await;
    rows.remove("workspace_usage");
    rows
}

async fn record_count(pool: &PgPool, workspace: Uuid) -> i64 {
    count(
        pool,
        &format!("SELECT count(*) FROM records WHERE workspace_id = '{workspace}'"),
    )
    .await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_reset_returns_the_demo_to_its_starting_state(pool: PgPool) {
    let (base, server, _catalog) = start(&pool).await;
    let normal = bootstrap_workspace_id();
    let demo = demo_workspace(&pool, &base).await;
    expect_status(
        sample_accounts(&base, demo, json!({"password": SAMPLE_PASSWORD})).await,
        StatusCode::OK,
    )
    .await;
    let starting_pack = json!({ "pack_id": SAMPLE_PACK, "include_sample_data": true });

    // A normal workspace cannot be reset, and the request is checked first.
    let before = data(&pool, normal).await;
    expect_error(
        demo_reset(&base, normal, starting_pack.clone()).await,
        StatusCode::CONFLICT,
        "workspace_not_demo",
    )
    .await;
    assert_eq!(data(&pool, normal).await, before);
    expect_error(
        demo_reset(
            &base,
            demo,
            json!({ "pack_id": "acme.unknown", "include_sample_data": true }),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "solution_pack_not_in_catalog",
    )
    .await;
    let missing = operator(
        &base,
        Method::POST,
        &format!("workspaces/{demo}/demo-reset"),
        Some(json!({})),
    )
    .await;
    assert!(missing.status().is_client_error());

    let first = expect_status(
        demo_reset(&base, demo, starting_pack.clone()).await,
        StatusCode::OK,
    )
    .await;
    let install = first["solution_pack_install"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(finished(&base, demo, &install).await["state"], "completed");
    let starting_records = record_count(&pool, demo).await;
    assert!(
        starting_records > 0,
        "the pack's sample records are installed"
    );

    // While the starting pack still applies, a reset waits for it.
    let completed_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT completed_at FROM solution_pack_applications WHERE id = $1::uuid",
    )
    .bind(&install)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE solution_pack_applications SET state = 'running', completed_at = NULL WHERE id = $1::uuid")
        .bind(&install)
        .execute(&pool)
        .await
        .unwrap();
    let body = expect_error(
        demo_reset(&base, demo, starting_pack.clone()).await,
        StatusCode::CONFLICT,
        "solution_pack_install_running",
    )
    .await;
    assert_eq!(body["error"]["details"]["install_id"], install);
    sqlx::query("UPDATE solution_pack_applications SET state = 'completed', completed_at = $2 WHERE id = $1::uuid")
        .bind(&install)
        .bind(completed_at)
        .execute(&pool)
        .await
        .unwrap();

    // Visitors change things.
    let blueprint: Uuid =
        sqlx::query_scalar("SELECT blueprint_id FROM records WHERE workspace_id = $1 LIMIT 1")
            .bind(demo)
            .fetch_one(&pool)
            .await
            .unwrap();
    let blueprint = client(demo)
        .get(format!("{base}/blueprints/{blueprint}"))
        .send()
        .await
        .unwrap();
    let blueprint = expect_status(blueprint, StatusCode::OK).await;
    create_record(&client(demo), &base, &blueprint).await;
    assert_eq!(record_count(&pool, demo).await, starting_records + 1);
    let editor_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(editor())
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET display_name = 'Visitor' WHERE id = $1")
        .bind(editor_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversations (id, workspace_id, created_by_user_id, title) VALUES ($1, $2, $3, 'Visitor chat')")
        .bind(Uuid::new_v4())
        .bind(demo)
        .bind(editor_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO personal_api_tokens (id, user_id, workspace_id, label, token_digest) VALUES ($1, $2, $3, 'visitor', $4)")
        .bind(Uuid::new_v4())
        .bind(editor_id)
        .bind(demo)
        .bind(Sha256::digest(b"visitor token").to_vec())
        .execute(&pool)
        .await
        .unwrap();
    let other_workspace = data(&pool, normal).await;

    let second = expect_status(demo_reset(&base, demo, starting_pack).await, StatusCode::OK).await;
    assert!(
        second["reset"]["deleted"]["records"].as_u64().unwrap() > 0,
        "{second}"
    );
    let install = second["solution_pack_install"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(finished(&base, demo, &install).await["state"], "completed");
    assert_eq!(record_count(&pool, demo).await, starting_records);
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM conversations WHERE workspace_id = '{demo}'")
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            &format!("SELECT count(*) FROM personal_api_tokens WHERE workspace_id = '{demo}' AND revoked_at IS NULL"),
        )
        .await,
        0
    );
    let name: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(editor_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, None);
    // The sample sign-ins survive the reset, and the other workspace is as
    // it was.
    let (session_base, session_server) =
        session_server(&pool, Arc::new(TestMailDelivery::default())).await;
    let signed_in = login(
        &session_base,
        Some(DEMO_IDENTIFIER),
        &editor(),
        SAMPLE_PASSWORD,
    )
    .await;
    assert_eq!(signed_in.status(), StatusCode::OK);
    session_server.abort();
    assert_eq!(data(&pool, normal).await, other_workspace);

    // An empty starting state is a reset without a pack.
    let empty = expect_status(demo_reset(&base, demo, Value::Null).await, StatusCode::OK).await;
    assert_eq!(empty["solution_pack_install"], Value::Null);
    assert_eq!(record_count(&pool, demo).await, 0);
    server.abort();
}

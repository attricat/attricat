use crate::support;

use api::{
    account::{ActionTokenSecret, Password, SessionDigest, SessionSecret, hash_password},
    constants::LOGIN_ATTEMPTS_PER_WINDOW,
    repository::{AttricatRepository, NewOidcSession},
};
use chrono::{DateTime, Duration, Utc};
use reqwest::header::SET_COOKIE;
use support::*;

const OWNER_ID: &str = "00000000-0000-4000-8000-000000000201";

fn cookie_pair(response: &reqwest::Response) -> (String, String) {
    let cookies: Vec<_> = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| {
            value
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect();
    (cookies[0].clone(), cookies[1].clone())
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn login_rotates_sessions_and_csrf_protects_mutations(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let password = Password::new("correct horse battery staple");
    let hash = hash_password(&password).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let client = Client::new();
    let discovery = client
        .post(format!("{base_url}/auth/discover"))
        .json(&json!({ "login_identifier": " DEFAULT.LOCAL " }))
        .send()
        .await
        .unwrap();
    assert_eq!(discovery.status(), StatusCode::OK);
    assert_eq!(
        discovery.json::<Value>().await.unwrap()["sign_in_methods"],
        json!(["local_password"])
    );
    let login = client.post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send().await.unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let (session, csrf) = cookie_pair(&login);
    assert!(
        login
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .any(|value| value.to_str().unwrap().contains("HttpOnly"))
    );
    let login: Value = login.json().await.unwrap();
    assert_eq!(login["login_identifier"], "default.local");
    assert_eq!(login["workspace_name"], "Default workspace");
    assert_eq!(login["email"], "api-test-owner@example.test");
    assert!(login.get("display_name").is_some());
    let cookie = format!("{session}; {csrf}");
    let current: Value = client
        .get(format!("{base_url}/auth/session"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(current["user_id"], OWNER_ID);
    assert_eq!(current["email"], "api-test-owner@example.test");
    assert!(current.get("display_name").is_some());
    assert_eq!(current["login_identifier"], "default.local");
    assert_eq!(current["workspace_name"], "Default workspace");
    assert_eq!(
        client
            .post(format!("{base_url}/data-health/refresh"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let csrf_value = csrf.split_once('=').unwrap().1;
    assert_eq!(
        client
            .post(format!("{base_url}/data-health/refresh"))
            .header("cookie", &cookie)
            .header("x-attricat-csrf", csrf_value)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let renewed = client
        .post(format!("{base_url}/auth/renew"))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .send()
        .await
        .unwrap();
    assert_eq!(renewed.status(), StatusCode::OK);
    assert_eq!(
        renewed.json::<Value>().await.unwrap()["login_identifier"],
        json!("default.local")
    );
    assert_eq!(
        client
            .get(format!("{base_url}/auth/session"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn password_reset_requests_are_rate_limited_without_disclosing_or_issuing_more_tokens(
    pool: PgPool,
) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let hash = hash_password(&Password::new("correct horse battery staple")).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_verified_at = clock_timestamp() WHERE id = $1")
        .bind(OWNER_ID.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let client = Client::new();
    for _ in 0..6 {
        let response = client
            .post(format!("{base_url}/auth/password-reset"))
            .json(&json!({ "email": "api-test-owner@example.test" }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
    }
    let issued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_lifecycle_action_tokens WHERE purpose = 'password_reset'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(issued, 5);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_password_reset_link_names_its_account_until_it_is_used(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let owner_id = OWNER_ID.parse::<Uuid>().unwrap();
    let hash = hash_password(&Password::new("correct horse battery staple")).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET email_verified_at = clock_timestamp() WHERE id = $1")
        .bind(owner_id)
        .execute(&pool)
        .await
        .unwrap();
    let secret = ActionTokenSecret::generate();
    AttricatRepository::system(pool.clone())
        .issue_lifecycle_token(
            Uuid::new_v4(),
            owner_id,
            "password_reset",
            secret.digest().as_ref(),
            Utc::now() + Duration::minutes(30),
        )
        .await
        .unwrap();
    let token = secret.expose_for_delivery();
    let client = Client::new();
    let inspect = |token: &str| {
        client
            .post(format!("{base_url}/auth/password-reset/inspect"))
            .json(&json!({ "token": token }))
            .send()
    };

    let response = inspect(token).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body, json!({ "email": "api-test-owner@example.test" }));
    // Looking does not use the link up.
    assert_eq!(inspect(token).await.unwrap().status(), StatusCode::OK);

    let confirmed = client
        .post(format!("{base_url}/auth/password-reset/confirm"))
        .json(&json!({ "token": token, "password": "a brand new password 1!" }))
        .send()
        .await
        .unwrap();
    assert_eq!(confirmed.status(), StatusCode::NO_CONTENT);

    for token in [token, "not-a-token"] {
        let response = inspect(token).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let error: serde_json::Value = response.json().await.unwrap();
        assert_eq!(error["error"]["code"], "password_reset_invalid");
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn session_workspace_selects_the_explicit_attricat_scope(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let owner_id = OWNER_ID.parse::<Uuid>().unwrap();
    let workspace_id = Uuid::new_v4();
    let membership_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'second', 'Second workspace', 'second.local')",
    )
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(owner_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000101', 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(membership_id)
        .execute(&pool)
        .await
        .unwrap();
    let hash = hash_password(&Password::new("correct horse battery staple")).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();

    let client = Client::new();
    let default_login = client
        .post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send()
        .await
        .unwrap();
    let (default_session, default_csrf) = cookie_pair(&default_login);
    let second_login = client
        .post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "second.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send()
        .await
        .unwrap();
    assert_eq!(second_login.status(), StatusCode::OK);
    let (second_session, second_csrf) = cookie_pair(&second_login);
    let second_cookie = format!("{second_session}; {second_csrf}");
    let csrf_value = second_csrf.split_once('=').unwrap().1;
    let created = client
        .post(format!("{base_url}/blueprints"))
        .header("cookie", &second_cookie)
        .header("x-attricat-csrf", csrf_value)
        .json(&json!({ "definition": "format_version: 1\ncode: second_only\nname: Second only\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string" }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);

    let default_cookie = format!("{default_session}; {default_csrf}");
    let default_catalogue: Value = client
        .get(format!("{base_url}/blueprints/catalog"))
        .header("cookie", default_cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let second_catalogue: Value = client
        .get(format!("{base_url}/blueprints/catalog"))
        .header("cookie", second_cookie)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        !default_catalogue["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blueprint| blueprint["code"] == "second_only")
    );
    assert!(
        second_catalogue["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|blueprint| blueprint["code"] == "second_only")
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn stale_password_verification_cannot_issue_a_session(pool: PgPool) {
    let (_base_url, server) = start_session_server(pool.clone()).await;
    let password = Password::new("correct horse battery staple");
    let hash = hash_password(&password).unwrap();
    let owner_id = OWNER_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();

    let repository = AttricatRepository::system(pool.clone());
    let credential = repository
        .local_login_credential("api-test-owner@example.test")
        .await
        .unwrap()
        .unwrap();
    // This models a password reset completing after the password verifier read
    // the old credential but before it attempts to issue the login session.
    sqlx::query("UPDATE users SET security_version = security_version + 1 WHERE id = $1")
        .bind(owner_id)
        .execute(&pool)
        .await
        .unwrap();
    let result = repository
        .issue_login_session(
            Uuid::new_v4(),
            &credential,
            "00000000-0000-4000-8000-000000000002".parse().unwrap(),
            &SessionDigest::from_slice(&[7_u8; 32]).unwrap(),
            &SessionDigest::from_slice(&[8_u8; 32]).unwrap(),
            chrono::Utc::now() + chrono::Duration::hours(1),
        )
        .await;
    assert!(
        result.is_err(),
        "stale password verification must not create a session"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn login_rate_limit_rejects_attempts_after_the_fixed_window_threshold(pool: PgPool) {
    let (base_url, server) = start_session_server(pool).await;
    let client = Client::new();
    for _ in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        let response = client
            .post(format!("{base_url}/auth/login"))
            .json(&json!({ "login_identifier": "default.local", "email": "limited@example.test", "password": "wrong" }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let limited = client
        .post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "limited@example.test", "password": "wrong" }))
        .send()
        .await
        .unwrap();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn display_preferences_persist_on_the_account_and_reject_unknown_values(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let password = Password::new("correct horse battery staple");
    let hash = hash_password(&password).unwrap();
    let owner_id = OWNER_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let client = Client::new();
    let login = client.post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send().await.unwrap();
    let (session, csrf) = cookie_pair(&login);
    let login: Value = login.json().await.unwrap();
    assert_eq!(login["time_zone"], Value::Null);
    let cookie = format!("{session}; {csrf}");
    let csrf_value = csrf.split_once('=').unwrap().1;
    let patch = |body: Value, csrf: Option<&str>| {
        let mut request = client
            .patch(format!("{base_url}/auth/preferences"))
            .header("cookie", &cookie)
            .json(&body);
        if let Some(csrf) = csrf {
            request = request.header("x-attricat-csrf", csrf);
        }
        request.send()
    };

    assert_eq!(
        patch(json!({ "time_zone": "Europe/Warsaw" }), None)
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let updated = patch(json!({ "time_zone": "Europe/Warsaw" }), Some(csrf_value))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    let updated: Value = updated.json().await.unwrap();
    assert_eq!(updated["time_zone"], "Europe/Warsaw");
    assert_eq!(updated["user_id"], OWNER_ID);

    // The preference belongs to the account, so a separate login sees it.
    let second_login: Value = client.post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(second_login["time_zone"], "Europe/Warsaw");

    for invalid in [json!("Mars/Olympus"), json!(""), json!("+02:00")] {
        let rejected = patch(json!({ "time_zone": invalid }), Some(csrf_value))
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    let stored: Option<String> = sqlx::query_scalar("SELECT time_zone FROM users WHERE id = $1")
        .bind(owner_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored.as_deref(), Some("Europe/Warsaw"));

    let utc: Value = patch(json!({ "time_zone": "UTC" }), Some(csrf_value))
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(utc["time_zone"], "UTC");

    // A change names only the preferences it sets; the others stay.
    let display: Value = patch(
        json!({ "language": "pl", "color_mode": "dark", "format_locale": "pl-pl" }),
        Some(csrf_value),
    )
    .await
    .unwrap()
    .error_for_status()
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(display["language"], "pl");
    assert_eq!(display["color_mode"], "dark");
    assert_eq!(display["format_locale"], "pl-PL");
    assert_eq!(display["time_zone"], "UTC");
    let partly_cleared: Value = patch(json!({ "color_mode": null }), Some(csrf_value))
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(partly_cleared["color_mode"], Value::Null);
    assert_eq!(partly_cleared["language"], "pl");
    assert_eq!(partly_cleared["format_locale"], "pl-PL");
    for invalid in [
        json!({ "language": "de" }),
        json!({ "color_mode": "system" }),
        json!({ "format_locale": "pl_PL" }),
        json!({ "theme": "dark" }),
    ] {
        let rejected = patch(invalid, Some(csrf_value)).await.unwrap();
        assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    let cleared: Value = patch(json!({ "time_zone": null }), Some(csrf_value))
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cleared["time_zone"], Value::Null);
    let current: Value = client
        .get(format!("{base_url}/auth/session"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(current["time_zone"], Value::Null);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn display_name_updates_the_account_and_rejects_invalid_names(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let password = Password::new("correct horse battery staple");
    let hash = hash_password(&password).unwrap();
    let owner_id = OWNER_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner_id)
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let client = Client::new();
    let login = client.post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": "api-test-owner@example.test", "password": "correct horse battery staple" }))
        .send().await.unwrap();
    let (session, csrf) = cookie_pair(&login);
    let cookie = format!("{session}; {csrf}");
    let csrf_value = csrf.split_once('=').unwrap().1;
    let put = |body: Value, csrf: Option<&str>| {
        let mut request = client
            .put(format!("{base_url}/auth/display-name"))
            .header("cookie", &cookie)
            .json(&body);
        if let Some(csrf) = csrf {
            request = request.header("x-attricat-csrf", csrf);
        }
        request.send()
    };

    assert_eq!(
        put(json!({ "display_name": "Ada Lovelace" }), None)
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let updated = put(json!({ "display_name": "Ada Lovelace" }), Some(csrf_value))
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    let updated: Value = updated.json().await.unwrap();
    assert_eq!(updated["display_name"], "Ada Lovelace");
    assert_eq!(updated["user_id"], OWNER_ID);

    for invalid in [
        json!("A"),
        json!(" Ada"),
        json!("Ada "),
        json!("Ada-Lovelace"),
        json!("a".repeat(65)),
        Value::Null,
    ] {
        let rejected = put(json!({ "display_name": invalid }), Some(csrf_value))
            .await
            .unwrap();
        assert_eq!(
            rejected.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}"
        );
    }
    let stored: Option<String> = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(owner_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored.as_deref(), Some("Ada Lovelace"));

    let cleared = client
        .delete(format!("{base_url}/auth/display-name"))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", csrf_value)
        .send()
        .await
        .unwrap();
    assert_eq!(cleared.status(), StatusCode::OK);
    let cleared: Value = cleared.json().await.unwrap();
    assert_eq!(cleared["display_name"], Value::Null);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_accounts_hold_their_roles_and_are_published(pool: PgPool) {
    let client = Client::new();
    let (base_url, server) = start_server_with_config(pool.clone(), |_| {}).await;
    let body: serde_json::Value = client
        .get(format!("{base_url}/auth/sample-logins"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(body, serde_json::Value::Null);
    server.abort();

    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let system = AttricatRepository::system(pool.clone());
    // Seeding twice leaves one membership with one grant.
    for _ in 0..2 {
        system
            .ensure_sample_account(workspace_id, "Editor@Example.test", "editor")
            .await
            .unwrap();
    }
    let roles: Vec<String> = sqlx::query_scalar("SELECT r.code FROM users u JOIN workspace_memberships m ON m.user_id = u.id JOIN role_grants g ON g.membership_id = m.id JOIN roles r ON r.id = g.role_id WHERE u.email = 'editor@example.test' AND m.workspace_id = $1")
        .bind(workspace_id)
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(roles, ["editor"]);

    let logins = api::http::SampleLogins {
        demo: false,
        login_identifier: "default.local".to_owned(),
        password: "shared-password".to_owned(),
        accounts: vec![api::http::SampleAccount {
            role: "editor".to_owned(),
            email: "editor@example.test".to_owned(),
        }],
    };
    let (base_url, server) = start_server_with_config(pool, |state| {
        state.sample_logins = Some(logins);
    })
    .await;
    let body: serde_json::Value = client
        .get(format!("{base_url}/auth/sample-logins"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "demo": false,
            "login_identifier": "default.local",
            "password": "shared-password",
            "accounts": [{ "role": "editor", "email": "editor@example.test" }],
        })
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn client_config_is_public_and_follows_the_deployment(pool: PgPool) {
    let client = Client::new();
    let client_config = |base_url: String| {
        let client = client.clone();
        async move {
            client
                .get(format!("{base_url}/client-config"))
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let (base_url, server) = start_server_with_config(pool.clone(), |_| {}).await;
    assert_eq!(
        client_config(base_url).await,
        json!({ "default_language": null, "sign_in_workspace": null, "faro": null, "web_url": null, "billing_url": null })
    );
    server.abort();

    let (base_url, server) = start_server_with_config(pool, |state| {
        state.client_config = api::http::ClientConfig {
            default_language: Some(api::http::InterfaceLanguage::Pl),
            sign_in_workspace: Some("acme.example".to_owned()),
            faro: Some(
                api::http::FaroConfig {
                    url: "https://faro.example.test/collect/key".to_owned(),
                    environment: Some("staging".to_owned()),
                }
                .into(),
            ),
            web_url: Some("https://attricat.example.test".to_owned()),
            billing_url: Some("https://billing.example.test/workspaces/{workspace_id}".to_owned()),
        };
    })
    .await;
    assert_eq!(
        client_config(base_url).await,
        json!({
            "default_language": "pl",
            "sign_in_workspace": "acme.example",
            "faro": {
                "url": "https://faro.example.test/collect/key",
                "environment": "staging",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "web_url": "https://attricat.example.test",
            "billing_url": "https://billing.example.test/workspaces/{workspace_id}",
        })
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_configured_identifier_renames_the_bootstrap_workspace(pool: PgPool) {
    let system = AttricatRepository::system(pool.clone());
    let workspace_id = bootstrap_workspace_id();
    // Startup applies it every time, so an unchanged value is not an error.
    for _ in 0..2 {
        system
            .set_bootstrap_login_identifier(workspace_id, "acme.example")
            .await
            .unwrap();
    }
    let (base_url, server) = start_session_server(pool.clone()).await;
    let client = Client::new();
    let discover = |identifier: &'static str| {
        client
            .post(format!("{base_url}/auth/discover"))
            .json(&json!({ "login_identifier": identifier }))
            .send()
    };
    let discovered = discover("acme.example").await.unwrap();
    assert_eq!(discovered.status(), StatusCode::OK);
    let discovered: Value = discovered.json().await.unwrap();
    assert_eq!(discovered["login_identifier"], "acme.example");
    assert_eq!(discovered["name"], "Default workspace");
    assert_eq!(
        discover("default.local").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    server.abort();

    system
        .create_operator_workspace(&api::repository::NewOperatorWorkspace {
            id: Uuid::new_v4(),
            name: "Other",
            login_identifier: "other.example",
            owner_email: "other-owner@example.test",
        })
        .await
        .unwrap();
    assert!(matches!(
        system
            .set_bootstrap_login_identifier(workspace_id, "other.example")
            .await,
        Err(api::repository::RepositoryError::LoginIdentifierTaken)
    ));
    assert!(matches!(
        system
            .set_bootstrap_login_identifier(workspace_id, "Not An Identifier")
            .await,
        Err(api::repository::RepositoryError::InvalidLoginIdentifier)
    ));
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn demo_mode_refuses_changes_that_could_lock_visitors_out(pool: PgPool) {
    let (base_url, server) = start_server_with_config(pool, |state| state.demo_mode = true).await;
    let anonymous = Client::new();
    let owner = authenticated_client();
    let member = Uuid::new_v4();
    let grant = Uuid::new_v4();
    let role = Uuid::new_v4();
    let requests = [
        anonymous
            .post(format!("{base_url}/auth/password-reset"))
            .json(&serde_json::json!({ "email": "owner@example.test" })),
        anonymous
            .post(format!("{base_url}/auth/password-reset/inspect"))
            .json(&serde_json::json!({ "token": "any" })),
        anonymous
            .post(format!("{base_url}/auth/password-reset/confirm"))
            .json(&serde_json::json!({ "token": "any", "password": "a new password value" })),
        owner
            .put(format!("{base_url}/workspace/members/{member}"))
            .json(&serde_json::json!({ "state": "inactive" })),
        owner
            .post(format!("{base_url}/workspace/members/{member}/grants"))
            .json(&serde_json::json!({ "role_id": role, "scope_type": "workspace", "scope_target_id": BOOTSTRAP_WORKSPACE_ID })),
        owner.delete(format!("{base_url}/workspace/members/{member}/grants/{grant}")),
        owner.post(format!("{base_url}/workspace/members/{member}/transfer-ownership")),
        owner
            .post(format!("{base_url}/workspace/invitations"))
            .json(&serde_json::json!({ "email": "someone@example.test", "role_id": role, "scope_type": "workspace", "scope_target_id": BOOTSTRAP_WORKSPACE_ID,
                "expires_at": "2099-01-01T00:00:00Z" })),
        owner
            .post(format!("{base_url}/workspace/users"))
            .json(&serde_json::json!({ "email": "someone@example.test", "role_id": role, "scope_type": "workspace", "scope_target_id": BOOTSTRAP_WORKSPACE_ID })),
        owner.post(format!("{base_url}/extensions/sideload")),
        owner.post(format!("{base_url}/extensions")).json(&serde_json::json!({ "owner": "acme", "repository": "extension", "release_id": 1 })),
        owner
            .post(format!("{base_url}/extension-registries"))
            .json(&serde_json::json!({ "source": "acme/extensions" })),
    ];
    for request in requests {
        let response = request.send().await.unwrap();
        let path = response.url().path().to_owned();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
        let error: serde_json::Value = response.json().await.unwrap();
        assert_eq!(error["error"]["code"], "disabled_in_demo", "{path}");
    }
    server.abort();
}

/// An account with an active membership and no local credential, as a person
/// who only ever signs in through an identity provider would have.
async fn passwordless_member(pool: &PgPool) -> Uuid {
    let user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email, email_verified_at) VALUES ($1, 'sso-only@example.test', now())")
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(Uuid::new_v4())
    .bind(bootstrap_workspace_id())
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    user
}

async fn issue_passwordless_session(pool: &PgPool, user: Uuid) -> (String, String) {
    let session = SessionSecret::generate();
    let csrf = SessionSecret::generate();
    AttricatRepository::system(pool.clone())
        .issue_oidc_session(
            user,
            bootstrap_workspace_id(),
            NewOidcSession {
                id: Uuid::new_v4(),
                session: &session.digest(),
                csrf: &csrf.digest(),
                expires_at: Utc::now() + Duration::hours(8),
            },
        )
        .await
        .unwrap();
    (
        format!(
            "attricat_session={}; attricat_csrf={}",
            session.expose_for_delivery(),
            csrf.expose_for_delivery()
        ),
        csrf.expose_for_delivery().to_owned(),
    )
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_session_needs_no_local_credential_and_renewal_keeps_its_method(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let user = passwordless_member(&pool).await;
    let (cookie, csrf) = issue_passwordless_session(&pool, user).await;
    let client = Client::new();
    let session = client
        .get(format!("{base_url}/auth/session"))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(session.status(), StatusCode::OK);
    let signed_in_at: DateTime<Utc> =
        sqlx::query_scalar("SELECT authenticated_at FROM browser_sessions WHERE user_id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .unwrap();

    let renewed = client
        .post(format!("{base_url}/auth/renew"))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", &csrf)
        .send()
        .await
        .unwrap();
    assert_eq!(renewed.status(), StatusCode::OK);
    let (renewed_session, renewed_csrf) = cookie_pair(&renewed);
    let renewed_cookie = format!("{renewed_session}; {renewed_csrf}");
    assert_eq!(
        client
            .get(format!("{base_url}/auth/session"))
            .header("cookie", &renewed_cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let (method, version, authenticated_at): (String, Option<i32>, DateTime<Utc>) = sqlx::query_as(
        "SELECT auth_method, issued_credential_version, authenticated_at FROM browser_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(method, "oidc");
    assert_eq!(version, None);
    assert_eq!(authenticated_at, signed_in_at);

    // A security-version change still ends it, with no credential involved.
    sqlx::query("UPDATE users SET security_version = security_version + 1 WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        client
            .get(format!("{base_url}/auth/session"))
            .header("cookie", &renewed_cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_session_without_a_credential_requires_an_active_membership(pool: PgPool) {
    let user = passwordless_member(&pool).await;
    sqlx::query("UPDATE workspace_memberships SET state = 'inactive' WHERE user_id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let session = SessionSecret::generate();
    let csrf = SessionSecret::generate();
    let issued = AttricatRepository::system(pool.clone())
        .issue_oidc_session(
            user,
            bootstrap_workspace_id(),
            NewOidcSession {
                id: Uuid::new_v4(),
                session: &session.digest(),
                csrf: &csrf.digest(),
                expires_at: Utc::now() + Duration::hours(8),
            },
        )
        .await;
    assert!(issued.is_err());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn renewal_stops_at_the_maximum_session_age(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let user = passwordless_member(&pool).await;
    let (cookie, csrf) = issue_passwordless_session(&pool, user).await;
    let client = Client::new();

    // Close to the limit, a renewal only reaches the limit.
    sqlx::query("UPDATE browser_sessions SET authenticated_at = now() - interval '23 hours' WHERE user_id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let renewed = client
        .post(format!("{base_url}/auth/renew"))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", &csrf)
        .send()
        .await
        .unwrap();
    assert_eq!(renewed.status(), StatusCode::OK);
    let (renewed_session, renewed_csrf) = cookie_pair(&renewed);
    let remaining: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - now())::float8 FROM browser_sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(remaining < 3_700.0, "{remaining}");

    // Past it, the session still reads but cannot renew.
    sqlx::query("UPDATE browser_sessions SET authenticated_at = now() - interval '25 hours' WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let refused = client
        .post(format!("{base_url}/auth/renew"))
        .header("cookie", format!("{renewed_session}; {renewed_csrf}"))
        .header(
            "x-attricat-csrf",
            renewed_csrf.strip_prefix("attricat_csrf=").unwrap(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_password_session_still_follows_its_credential_version(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let owner = OWNER_ID.parse::<Uuid>().unwrap();
    let password = "correct horse battery staple";
    let hash = hash_password(&Password::new(password)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(owner)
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
            "password": password,
        }))
        .send()
        .await
        .unwrap();
    let (session, csrf) = cookie_pair(&login);
    let cookie = format!("{session}; {csrf}");
    let method: String =
        sqlx::query_scalar("SELECT auth_method FROM browser_sessions WHERE user_id = $1")
            .bind(owner)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(method, "local_password");
    sqlx::query("UPDATE local_password_credentials SET credential_version = credential_version + 1 WHERE user_id = $1")
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        client
            .get(format!("{base_url}/auth/session"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn discovery_limits_unknown_identifiers_but_never_a_real_workspace(pool: PgPool) {
    let (base_url, server) = start_session_server(pool).await;
    let client = Client::new();
    let discover = |identifier: &'static str| {
        client
            .post(format!("{base_url}/auth/discover"))
            .json(&json!({ "login_identifier": identifier }))
            .send()
    };
    for _ in 0..30 {
        assert_eq!(
            discover("default.local").await.unwrap().status(),
            StatusCode::OK
        );
    }
    for _ in 0..20 {
        assert_eq!(
            discover("missing.example").await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        discover("missing.example").await.unwrap().status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        discover("default.local").await.unwrap().status(),
        StatusCode::OK
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_demo_owner_keeps_no_way_to_sign_in(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = api::repository::AttricatRepository::system(pool.clone());
    let (owner_id, _) = add_workspace_user(&pool).await;
    let owner: (Uuid, String) = sqlx::query_as("SELECT id, email FROM users WHERE id = $1")
        .bind(owner_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    repository
        .ensure_bootstrap_local_password(&owner.1, "published demo password".to_owned())
        .await
        .unwrap();
    sqlx::query("INSERT INTO personal_api_tokens (id, user_id, workspace_id, label, token_digest) VALUES ($1, $2, $3, 'left behind', $4)")
        .bind(Uuid::new_v4())
        .bind(owner.0)
        .bind(workspace)
        .bind(Uuid::new_v4().as_bytes().repeat(2))
        .execute(&pool)
        .await
        .unwrap();

    repository
        .revoke_bootstrap_owner_access(workspace, &owner.1)
        .await
        .unwrap();

    let (credentials, tokens): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM local_password_credentials WHERE user_id = $1), (SELECT count(*) FROM personal_api_tokens WHERE user_id = $1 AND revoked_at IS NULL)",
    )
    .bind(owner.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((credentials, tokens), (0, 0));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn unknown_api_routes_are_not_found_and_responses_carry_security_headers(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let response = Client::new()
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.headers()["referrer-policy"], "same-origin");
    assert_eq!(
        response.headers()["content-security-policy"],
        "frame-ancestors 'none'"
    );
    let unknown = Client::new()
        .get(format!("{base_url}/no-such-route"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    server.abort();
}

/// A signed-in browser: its cookie header and CSRF token.
struct Browser {
    cookie: String,
    csrf: String,
}

impl Browser {
    fn from_response(response: &reqwest::Response) -> Self {
        let (session, csrf) = cookie_pair(response);
        Self {
            csrf: csrf.split_once('=').unwrap().1.to_owned(),
            cookie: format!("{session}; {csrf}"),
        }
    }

    async fn sign_in(base_url: &str, password: &str) -> reqwest::Response {
        Client::new()
            .post(format!("{base_url}/auth/login"))
            .json(&json!({
                "login_identifier": "default.local",
                "email": "api-test-owner@example.test",
                "password": password,
            }))
            .send()
            .await
            .unwrap()
    }

    async fn session(&self, base_url: &str) -> reqwest::Response {
        Client::new()
            .get(format!("{base_url}/auth/session"))
            .header("cookie", &self.cookie)
            .send()
            .await
            .unwrap()
    }

    async fn change_password(&self, base_url: &str, current: &str, new: &str) -> reqwest::Response {
        Client::new()
            .post(format!("{base_url}/auth/password"))
            .header("cookie", &self.cookie)
            .header("x-attricat-csrf", &self.csrf)
            .json(&json!({ "current_password": current, "new_password": new }))
            .send()
            .await
            .unwrap()
    }
}

async fn error_code(response: reqwest::Response) -> (StatusCode, Value) {
    let status = response.status();
    (
        status,
        response.json::<Value>().await.unwrap()["error"]["code"].clone(),
    )
}

const OLD_PASSWORD: &str = "correct horse battery staple";
const NEW_PASSWORD: &str = "a different horse, 2 batteries";

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn changing_the_password_ends_other_sessions_but_keeps_tokens(pool: PgPool) {
    let mail = std::sync::Arc::new(TestMailDelivery::default());
    let (base_url, server) =
        start_configured_session_server(pool.clone(), mail.clone(), |_| {}).await;
    let hash = hash_password(&Password::new(OLD_PASSWORD)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let this = Browser::from_response(&Browser::sign_in(&base_url, OLD_PASSWORD).await);
    let other = Browser::from_response(&Browser::sign_in(&base_url, OLD_PASSWORD).await);
    let session: Value = this.session(&base_url).await.json().await.unwrap();
    assert_eq!(session["password_change_available"], true);
    let token: Value = Client::new()
        .post(format!("{base_url}/personal-access-tokens"))
        .header("cookie", &this.cookie)
        .header("x-attricat-csrf", &this.csrf)
        .json(&json!({ "label": "integration", "permissions": ["records.read"] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let bearer = format!("Bearer {}", token["secret"].as_str().unwrap());

    assert_eq!(
        error_code(
            this.change_password(&base_url, "not my password", NEW_PASSWORD)
                .await
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("current_password_incorrect")
        )
    );
    assert_eq!(
        error_code(
            this.change_password(&base_url, OLD_PASSWORD, OLD_PASSWORD)
                .await
        )
        .await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("password_unchanged")
        )
    );
    assert_eq!(
        error_code(this.change_password(&base_url, OLD_PASSWORD, "a1!b").await).await,
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("password_too_short")
        )
    );
    // A token cannot change the password: only a signed-in browser can.
    assert_eq!(
        Client::new()
            .post(format!("{base_url}/auth/password"))
            .header("authorization", &bearer)
            .json(&json!({ "current_password": OLD_PASSWORD, "new_password": NEW_PASSWORD }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        mail.password_changed_notices("api-test-owner@example.test")
            .await,
        0
    );

    let changed = this
        .change_password(&base_url, OLD_PASSWORD, NEW_PASSWORD)
        .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let renewed = Browser::from_response(&changed);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'auth.password_change' AND workspace_id = $1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(
        changed.json::<Value>().await.unwrap()["email"],
        "api-test-owner@example.test"
    );
    // This browser stays signed in through its replacement session.
    assert_eq!(renewed.session(&base_url).await.status(), StatusCode::OK);
    assert_eq!(
        this.session(&base_url).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        other.session(&base_url).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        Client::new()
            .get(format!("{base_url}/auth/session"))
            .header("authorization", &bearer)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        Browser::sign_in(&base_url, OLD_PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        Browser::sign_in(&base_url, NEW_PASSWORD).await.status(),
        StatusCode::OK
    );
    for _ in 0..50 {
        if mail
            .password_changed_notices("api-test-owner@example.test")
            .await
            == 1
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(
        mail.password_changed_notices("api-test-owner@example.test")
            .await,
        1
    );

    // Wrong guesses share the sign-in limit, so a borrowed session cannot
    // be used to guess the password.
    for _ in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        assert_eq!(
            renewed
                .change_password(&base_url, "guess", "another strong password 3")
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        renewed
            .change_password(&base_url, NEW_PASSWORD, "another strong password 3")
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    server.abort();

    let (base_url, server) =
        start_configured_session_server(pool, mail, |state| state.demo_mode = true).await;
    assert_eq!(
        error_code(
            renewed
                .change_password(&base_url, NEW_PASSWORD, "another strong password 3")
                .await
        )
        .await,
        (StatusCode::FORBIDDEN, json!("disabled_in_demo"))
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_account_without_a_password_is_not_offered_a_change(pool: PgPool) {
    let (base_url, server) = start_configured_session_server(
        pool.clone(),
        std::sync::Arc::new(TestMailDelivery::default()),
        |_| {},
    )
    .await;
    let user = passwordless_member(&pool).await;
    let (cookie, csrf) = issue_passwordless_session(&pool, user).await;
    let browser = Browser { cookie, csrf };
    let session: Value = browser.session(&base_url).await.json().await.unwrap();
    assert_eq!(session["password_change_available"], false);
    assert_eq!(
        error_code(
            browser
                .change_password(&base_url, "anything", NEW_PASSWORD)
                .await
        )
        .await,
        (StatusCode::FORBIDDEN, json!("password_not_available"))
    );
    server.abort();
}

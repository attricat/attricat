use crate::support;

use api::account::{Password, hash_password};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use reqwest::header::SET_COOKIE;
use sha2::{Digest, Sha256};
use support::*;

const OWNER_ID: &str = "00000000-0000-4000-8000-000000000201";
const PASSWORD: &str = "correct horse battery staple";
const CALLBACK_PORT: u16 = 49152;

/// A signed-in browser of the bootstrap owner.
struct Browser {
    cookie: String,
    csrf: String,
}

impl Browser {
    async fn sign_in(pool: &PgPool, base_url: &str) -> Self {
        let hash = hash_password(&Password::new(PASSWORD)).unwrap();
        sqlx::query(
            "INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)",
        )
        .bind(OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(pool)
        .await
        .unwrap();
        let response = Client::new()
            .post(format!("{base_url}/auth/login"))
            .json(&json!({
                "login_identifier": "default.local",
                "email": "api-test-owner@example.test",
                "password": PASSWORD,
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cookies: Vec<String> = response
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
        Self {
            csrf: cookies[1].split_once('=').unwrap().1.to_owned(),
            cookie: cookies.join("; "),
        }
    }

    async fn show(&self, base_url: &str, user_code: &str) -> reqwest::Response {
        Client::new()
            .get(format!("{base_url}/auth/cli-login/requests/{user_code}"))
            .header("cookie", &self.cookie)
            .send()
            .await
            .unwrap()
    }

    async fn decide(&self, base_url: &str, user_code: &str, decision: &str) -> reqwest::Response {
        Client::new()
            .post(format!(
                "{base_url}/auth/cli-login/requests/{user_code}/{decision}"
            ))
            .header("cookie", &self.cookie)
            .header("x-attricat-csrf", &self.csrf)
            .send()
            .await
            .unwrap()
    }
}

/// A command-line client's side of a login.
struct Cli {
    verifier: String,
}

impl Cli {
    fn new() -> Self {
        Self {
            verifier: URL_SAFE_NO_PAD.encode(Uuid::new_v4().as_bytes().repeat(2)),
        }
    }

    async fn start(&self, base_url: &str, callback_port: Option<u16>) -> Value {
        let response = Client::new()
            .post(format!("{base_url}/auth/cli-login/requests"))
            .json(&json!({
                "client_name": "build-box",
                "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes())),
                "callback_port": callback_port,
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        response.json().await.unwrap()
    }

    async fn redeem(&self, base_url: &str, approval_code: Option<&str>) -> reqwest::Response {
        Client::new()
            .post(format!("{base_url}/auth/cli-login/token"))
            .json(&json!({
                "code_verifier": self.verifier,
                "approval_code": approval_code,
            }))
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

fn approval_code(redirect_url: &str) -> String {
    let url = url::Url::parse(redirect_url).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(url.port(), Some(CALLBACK_PORT));
    assert_eq!(url.path(), "/callback");
    url.query_pairs()
        .find(|(name, _)| name == "code")
        .unwrap()
        .1
        .into_owned()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_listening_client_needs_the_code_the_browser_hands_it(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let browser = Browser::sign_in(&pool, &base_url).await;
    let cli = Cli::new();
    let started = cli.start(&base_url, Some(CALLBACK_PORT)).await;
    let user_code = started["user_code"].as_str().unwrap();
    assert_eq!(
        started["verification_url"],
        format!("http://127.0.0.1/cli-login?code={user_code}")
    );

    let shown: Value = browser
        .show(&base_url, user_code)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(shown["client_name"], "build-box");
    assert_eq!(shown["listening"], true);
    assert_eq!(shown["decision"], Value::Null);
    // The code reads the same however it is typed.
    let typed = user_code.replace('-', " ").to_lowercase();
    assert_eq!(
        browser.show(&base_url, &typed).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        error_code(cli.redeem(&base_url, None).await).await,
        (StatusCode::BAD_REQUEST, json!("cli_login_pending"))
    );

    let approval: Value = browser
        .decide(&base_url, user_code, "approve")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = approval_code(approval["redirect_url"].as_str().unwrap());
    // Whoever started the request cannot take the token without the code the
    // browser sends to its own machine.
    assert_eq!(
        error_code(cli.redeem(&base_url, None).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    assert_eq!(
        error_code(cli.redeem(&base_url, Some("not the code")).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    let issued: Value = cli
        .redeem(&base_url, Some(&code))
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(issued["user_id"], OWNER_ID);
    let expires_at: DateTime<Utc> = issued["expires_at"].as_str().unwrap().parse().unwrap();
    assert!(expires_at > Utc::now() + Duration::days(29));
    assert!(expires_at <= Utc::now() + Duration::days(30));

    let bearer = format!("Bearer {}", issued["secret"].as_str().unwrap());
    let session: Value = Client::new()
        .get(format!("{base_url}/auth/session"))
        .header("authorization", &bearer)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(session["user_id"], OWNER_ID);
    // The token carries everything the owner may do, so tokens it lists are
    // the owner's own.
    let tokens: Value = Client::new()
        .get(format!("{base_url}/personal-access-tokens"))
        .header("authorization", &bearer)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = tokens["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|token| token["id"] == issued["token_id"])
        .unwrap();
    assert_eq!(token["label"], "acli on build-box");
    assert!(
        token["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("tokens.manage"))
    );

    // A request is redeemed once.
    assert_eq!(
        error_code(cli.redeem(&base_url, Some(&code)).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    assert_eq!(
        error_code(browser.show(&base_url, user_code).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE action LIKE 'auth.cli_login.%' ORDER BY occurred_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(audited, ["auth.cli_login.approve", "auth.cli_login.token"]);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_polling_client_receives_its_token_once_approved(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let browser = Browser::sign_in(&pool, &base_url).await;
    let cli = Cli::new();
    let started = cli.start(&base_url, None).await;
    let user_code = started["user_code"].as_str().unwrap();
    assert_eq!(started["interval"], 5);
    let shown: Value = browser
        .show(&base_url, user_code)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(shown["listening"], false);

    assert_eq!(
        error_code(cli.redeem(&base_url, None).await).await,
        (StatusCode::BAD_REQUEST, json!("cli_login_pending"))
    );
    let approval: Value = browser
        .decide(&base_url, user_code, "approve")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approval["redirect_url"], Value::Null);
    // A decided request cannot be decided again.
    assert_eq!(
        error_code(browser.decide(&base_url, user_code, "deny").await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    let issued = cli.redeem(&base_url, None).await;
    assert_eq!(issued.status(), StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_denied_login_tells_the_client_once(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let browser = Browser::sign_in(&pool, &base_url).await;
    let cli = Cli::new();
    let started = cli.start(&base_url, Some(CALLBACK_PORT)).await;
    let user_code = started["user_code"].as_str().unwrap();
    let denial: Value = browser
        .decide(&base_url, user_code, "deny")
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        denial["redirect_url"],
        format!("http://127.0.0.1:{CALLBACK_PORT}/callback?error=access_denied")
    );
    let shown: Value = browser
        .show(&base_url, user_code)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(shown["decision"], "denied");
    assert_eq!(
        error_code(cli.redeem(&base_url, None).await).await,
        (StatusCode::FORBIDDEN, json!("cli_login_denied"))
    );
    assert_eq!(
        error_code(cli.redeem(&base_url, None).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    let tokens: i64 = sqlx::query_scalar("SELECT count(*) FROM personal_api_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tokens, 0);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn only_a_browser_session_decides_and_only_while_the_request_lives(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let browser = Browser::sign_in(&pool, &base_url).await;
    let first = Cli::new();
    let started = first.start(&base_url, None).await;
    let user_code = started["user_code"].as_str().unwrap();
    browser
        .decide(&base_url, user_code, "approve")
        .await
        .error_for_status()
        .unwrap();
    let issued: Value = first.redeem(&base_url, None).await.json().await.unwrap();

    // A token cannot approve another login: that would let one credential
    // mint the next forever.
    let second = Cli::new();
    let started = second.start(&base_url, None).await;
    let user_code = started["user_code"].as_str().unwrap();
    let response = Client::new()
        .post(format!(
            "{base_url}/auth/cli-login/requests/{user_code}/approve"
        ))
        .header(
            "authorization",
            format!("Bearer {}", issued["secret"].as_str().unwrap()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    sqlx::query("UPDATE cli_login_requests SET created_at = clock_timestamp() - interval '1 hour', expires_at = clock_timestamp() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        error_code(browser.decide(&base_url, user_code, "approve").await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    assert_eq!(
        error_code(second.redeem(&base_url, None).await).await,
        (StatusCode::GONE, json!("cli_login_expired"))
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_login_starts_only_with_a_digest_and_a_name(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    for body in [
        json!({ "client_name": "host", "code_challenge": "too short" }),
        json!({ "client_name": " ", "code_challenge": URL_SAFE_NO_PAD.encode([0u8; 32]) }),
        json!({ "client_name": "host", "code_challenge": URL_SAFE_NO_PAD.encode([0u8; 32]), "callback_port": 80 }),
    ] {
        let response = Client::new()
            .post(format!("{base_url}/auth/cli-login/requests"))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert!(response.status().is_client_error(), "{body}");
    }
    server.abort();
}

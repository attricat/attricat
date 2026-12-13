//! `acli login`, `acli logout` and the saved token.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Json, Router, extract::State, http::HeaderMap, http::StatusCode, routing};
use chrono::{Duration, Utc};

use super::*;
use crate::credentials::{Credentials, StoredLogin};

const TOKEN_ID: &str = "00000000-0000-4000-8000-000000000501";

#[derive(Clone, Default)]
struct FakeServer {
    started: Arc<Mutex<Option<Value>>>,
    redeemed: Arc<Mutex<Vec<Value>>>,
    pending_polls: Arc<AtomicUsize>,
    revoked: Arc<Mutex<Vec<String>>>,
    authorizations: Arc<Mutex<Vec<String>>>,
}

fn api_error(status: StatusCode, code: &str) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({ "error": { "code": code, "message": code } })),
    )
}

async fn start(
    State(server): State<FakeServer>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if let Some(port) = body["callback_port"].as_u64() {
        // The browser approves and comes back to the listening client.
        tokio::spawn(async move {
            reqwest::get(format!("http://127.0.0.1:{port}/favicon.ico"))
                .await
                .unwrap();
            reqwest::get(format!(
                "http://127.0.0.1:{port}/callback?code=approved%2Bcode"
            ))
            .await
            .unwrap();
        });
    }
    *server.started.lock().unwrap() = Some(body);
    (
        StatusCode::CREATED,
        Json(json!({
            "user_code": "ABCD-EFGH",
            "verification_url": "http://127.0.0.1/cli-login?code=ABCD-EFGH",
            "expires_at": Utc::now() + Duration::minutes(10),
            "interval": 0,
        })),
    )
}

async fn redeem(
    State(server): State<FakeServer>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    server.redeemed.lock().unwrap().push(body.clone());
    if body["approval_code"].is_null() && server.pending_polls.fetch_sub(1, Ordering::SeqCst) > 0 {
        return api_error(StatusCode::BAD_REQUEST, "cli_login_pending");
    }
    (
        StatusCode::OK,
        Json(json!({
            "token_id": TOKEN_ID,
            "secret": "cat_pat_issued",
            "expires_at": Utc::now() + Duration::days(30),
            "user_id": Uuid::nil(),
            "workspace_id": Uuid::nil(),
        })),
    )
}

async fn session(
    State(server): State<FakeServer>,
    headers: HeaderMap,
) -> (StatusCode, Json<Value>) {
    let Some(authorization) = headers.get("authorization") else {
        return api_error(StatusCode::UNAUTHORIZED, "unauthenticated");
    };
    server
        .authorizations
        .lock()
        .unwrap()
        .push(authorization.to_str().unwrap().to_owned());
    (
        StatusCode::OK,
        Json(json!({
            "email": "person@example.test",
            "workspace_name": "Example",
            "login_identifier": "example",
        })),
    )
}

async fn revoke(
    State(server): State<FakeServer>,
    axum::extract::Path(token_id): axum::extract::Path<String>,
) -> StatusCode {
    server.revoked.lock().unwrap().push(token_id);
    StatusCode::NO_CONTENT
}

async fn serve(server: FakeServer) -> (Url, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/auth/cli-login/requests", routing::post(start))
        .route("/auth/cli-login/token", routing::post(redeem))
        .route("/auth/session", routing::get(session))
        .route(
            "/personal-access-tokens/{token_id}",
            routing::delete(revoke),
        )
        .with_state(server);
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (Url::parse(&format!("http://{address}/")).unwrap(), handle)
}

fn cli(server: &Url, credentials_file: &std::path::Path, command: Command) -> Cli {
    Cli {
        server: server.clone(),
        token: None,
        token_stdin: false,
        session_file: None,
        credentials_file: Some(credentials_file.to_path_buf()),
        no_env: false,
        command,
    }
}

#[tokio::test]
async fn device_login_polls_until_approved_and_saves_the_token() {
    let fake = FakeServer::default();
    fake.pending_polls.store(2, Ordering::SeqCst);
    let (server, handle) = serve(fake.clone()).await;
    let directory = tempfile::tempdir().unwrap();
    // A login in a directory that does not exist yet creates it.
    let path = directory.path().join("attricat").join("credentials.json");

    let output: Value = serde_json::from_str(
        &run(cli(
            &server,
            &path,
            Command::Login {
                device: true,
                no_browser: false,
            },
        ))
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(output["email"], "person@example.test");
    assert_eq!(output["token_id"], TOKEN_ID);

    let started = fake.started.lock().unwrap().clone().unwrap();
    assert_eq!(started["callback_port"], Value::Null);
    let challenge = started["code_challenge"].as_str().unwrap();
    let redeemed = fake.redeemed.lock().unwrap().clone();
    assert_eq!(redeemed.len(), 3);
    let verifier = redeemed[0]["code_verifier"].as_str().unwrap();
    use base64::Engine as _;
    use sha2::Digest as _;
    assert_eq!(
        challenge,
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(sha2::Sha256::digest(verifier.as_bytes()))
    );

    let saved = Credentials::load(&path).unwrap();
    assert_eq!(saved.get(&server).unwrap().token, "cat_pat_issued");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Later commands send the saved token.
    run(cli(
        &server,
        &path,
        Command::Auth {
            command: crate::commands::auth::AuthCommand::Session,
        },
    ))
    .await
    .unwrap();
    assert_eq!(
        fake.authorizations.lock().unwrap().last().unwrap(),
        "Bearer cat_pat_issued"
    );

    // Logging out revokes it and forgets it.
    let output: Value =
        serde_json::from_str(&run(cli(&server, &path, Command::Logout)).await.unwrap()).unwrap();
    assert_eq!(output["revoked"], true);
    assert_eq!(*fake.revoked.lock().unwrap(), [TOKEN_ID]);
    assert!(Credentials::load(&path).unwrap().get(&server).is_none());
    assert!(matches!(
        run(cli(&server, &path, Command::Logout)).await,
        Err(CliError::Input(_))
    ));
    handle.abort();
}

#[tokio::test]
async fn browser_login_takes_the_code_the_browser_brings_back() {
    let fake = FakeServer::default();
    let (server, handle) = serve(fake.clone()).await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("credentials.json");
    run(cli(
        &server,
        &path,
        Command::Login {
            device: false,
            no_browser: true,
        },
    ))
    .await
    .unwrap();
    let started = fake.started.lock().unwrap().clone().unwrap();
    assert!(started["callback_port"].as_u64().unwrap() >= 1024);
    let redeemed = fake.redeemed.lock().unwrap().clone();
    assert_eq!(redeemed.len(), 1);
    assert_eq!(redeemed[0]["approval_code"], "approved+code");
    handle.abort();
}

#[tokio::test]
async fn an_explicit_token_wins_and_an_expired_login_says_so() {
    let fake = FakeServer::default();
    let (server, handle) = serve(fake.clone()).await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("credentials.json");
    let mut credentials = Credentials::default();
    credentials.insert(
        &server,
        StoredLogin {
            token: "cat_pat_saved".to_owned(),
            token_id: TOKEN_ID.parse().unwrap(),
            expires_at: Utc::now() + Duration::days(1),
        },
    );
    credentials.save(&path).unwrap();

    let mut explicit = cli(
        &server,
        &path,
        Command::Auth {
            command: crate::commands::auth::AuthCommand::Session,
        },
    );
    explicit.token = Some("cat_pat_explicit".to_owned());
    run(explicit).await.unwrap();
    assert_eq!(
        fake.authorizations.lock().unwrap().last().unwrap(),
        "Bearer cat_pat_explicit"
    );

    credentials.insert(
        &server,
        StoredLogin {
            token: "cat_pat_saved".to_owned(),
            token_id: TOKEN_ID.parse().unwrap(),
            expires_at: Utc::now() - Duration::days(1),
        },
    );
    credentials.save(&path).unwrap();
    // The expired token is not sent at all, and the refusal says what to do.
    let error = run(cli(
        &server,
        &path,
        Command::Auth {
            command: crate::commands::auth::AuthCommand::Session,
        },
    ))
    .await
    .unwrap_err();
    assert!(
        matches!(&error, CliError::Api { status: 401, message, .. } if message.contains("run acli login")),
        "{error:?}"
    );
    assert_eq!(fake.authorizations.lock().unwrap().len(), 1);
    handle.abort();
}

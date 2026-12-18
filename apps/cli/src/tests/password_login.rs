//! `acli auth login`: the password, then a two-step code, without naming a
//! workspace when the account has only one.

use std::sync::{Arc, Mutex};

use axum::{Json, Router, extract::State, http::header, response::IntoResponse, routing};

use super::*;
use crate::commands::auth::password_login;

const SESSION_COOKIES: [&str; 2] = [
    "attricat_session=session-secret; Path=/; HttpOnly",
    "attricat_csrf=csrf-secret; Path=/",
];

#[derive(Clone, Default)]
struct FakeServer {
    requests: Arc<Mutex<Vec<(String, Value)>>>,
    /// The workspaces a sign-in without one is offered.
    workspaces: Vec<&'static str>,
}

fn session() -> axum::response::Response {
    (
        axum::response::AppendHeaders([
            (header::SET_COOKIE, SESSION_COOKIES[0]),
            (header::SET_COOKIE, SESSION_COOKIES[1]),
        ]),
        Json(json!({ "login_identifier": "acme.example" })),
    )
        .into_response()
}

async fn login(
    State(server): State<FakeServer>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    server
        .requests
        .lock()
        .unwrap()
        .push(("login".to_owned(), body.clone()));
    if body["email"] == "two-step@example.test" {
        return Json(json!({ "sign_in_step": "two_step", "ticket": "ticket-1", "expires_at": "2026-01-01T00:00:00Z" })).into_response();
    }
    if body["login_identifier"].is_null() && server.workspaces.len() > 1 {
        let workspaces = server
            .workspaces
            .iter()
            .map(|identifier| json!({ "login_identifier": identifier }))
            .collect::<Vec<_>>();
        return Json(json!({ "sign_in_step": "choose_workspace", "ticket": "ticket-2", "expires_at": "2026-01-01T00:00:00Z", "workspaces": workspaces })).into_response();
    }
    session()
}

async fn two_step(
    State(server): State<FakeServer>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    server
        .requests
        .lock()
        .unwrap()
        .push(("two-step".to_owned(), body));
    session()
}

async fn serve(server: FakeServer) -> (Api, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new()
        .route("/auth/login", routing::post(login))
        .route("/auth/login/two-step", routing::post(two_step))
        .with_state(server);
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        Api::new(
            Client::new(),
            Url::parse(&format!("http://{address}")).unwrap(),
        ),
        handle,
    )
}

#[tokio::test]
async fn an_account_with_one_workspace_needs_no_identifier() {
    let server = FakeServer {
        workspaces: vec!["acme.example"],
        ..FakeServer::default()
    };
    let (api, handle) = serve(server.clone()).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_path_buf();
    let output = password_login(
        &api,
        json!({ "email": "one@example.test", "password": "secret" }),
        None,
        Some(&path),
    )
    .await
    .unwrap();
    assert!(output.contains("acme.example"));
    let saved = SessionFile::load(Some(&path)).unwrap().unwrap();
    assert_eq!(saved.session, "session-secret");
    assert!(
        server.requests.lock().unwrap()[0]
            .1
            .get("login_identifier")
            .is_none()
    );
    handle.abort();
}

#[tokio::test]
async fn a_two_step_account_sends_the_code_after_the_password() {
    let server = FakeServer::default();
    let (api, handle) = serve(server.clone()).await;
    let error = password_login(
        &api,
        json!({ "email": "two-step@example.test", "password": "secret" }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(
        error.to_string().contains("--two-step-code-stdin"),
        "{error}"
    );
    password_login(
        &api,
        json!({ "email": "two-step@example.test", "password": "secret" }),
        Some(" 123456 ".to_owned()),
        None,
    )
    .await
    .unwrap();
    let requests = server.requests.lock().unwrap();
    let (path, body) = requests.last().unwrap();
    assert_eq!(path, "two-step");
    assert_eq!(body, &json!({ "ticket": "ticket-1", "code": "123456" }));
    handle.abort();
}

#[tokio::test]
async fn an_account_in_several_workspaces_names_one() {
    let server = FakeServer {
        workspaces: vec!["acme.example", "other.example"],
        ..FakeServer::default()
    };
    let (api, handle) = serve(server).await;
    let error = password_login(
        &api,
        json!({ "email": "many@example.test", "password": "secret" }),
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(
        error.to_string().contains("acme.example, other.example"),
        "{error}"
    );
    password_login(
        &api,
        json!({ "email": "many@example.test", "password": "secret", "login_identifier": "other.example" }),
        None,
        None,
    )
    .await
    .unwrap();
    handle.abort();
}

#[test]
fn the_identifier_is_optional_and_a_code_comes_after_the_password() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "login",
            "--email",
            "user@example.test",
            "--password-stdin",
            "--two-step-code-stdin",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "login",
            "--email",
            "user@example.test",
            "--two-step-code-stdin",
        ])
        .is_err()
    );
}

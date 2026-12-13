//! Transport safety, paths, credentials, stdin secrets, bounded responses and exit codes.

use super::*;

#[test]
fn only_allows_plaintext_credential_transport_to_loopback() {
    for url in [
        "https://attricat.example.test",
        "http://localhost:3000",
        "http://127.0.0.1:3000",
        "http://[::1]:3000",
    ] {
        assert!(
            is_secure_credential_transport(&Url::parse(url).unwrap()),
            "{url}"
        );
    }
    assert!(!is_secure_credential_transport(
        &Url::parse("http://attricat.example.test").unwrap()
    ));
}

#[test]
fn preserves_base_path_and_encodes_dynamic_segments() {
    let server = Url::parse("https://example.test/attricat-api/").unwrap();
    let url = endpoint(&server, &format!("/contexts/{}", segment("en/GB?#"))).unwrap();
    assert_eq!(
        url.as_str(),
        "https://example.test/attricat-api/contexts/en%2FGB%3F%23"
    );
    // A path segment keeps `+` literal, so spaces must not become `+`.
    assert_eq!(segment("a b+c~d"), "a%20b%2Bc~d");
}

#[test]
fn explorer_links_need_the_web_apps_origin() {
    for web in ["https://app.example.test", "https://app.example.test/"] {
        assert_eq!(
            explorer_link(web, "view", "v1").unwrap().as_str(),
            "https://app.example.test/explore?view=v1"
        );
    }
    for web in [
        "https://example.test/attricat",
        "https://example.test/attricat/",
        "https://example.test/?tab=1",
        "https://example.test/#top",
    ] {
        assert!(
            matches!(explorer_link(web, "view", "v1"), Err(CliError::Input(_))),
            "{web}"
        );
    }
}

#[test]
fn rejects_dot_path_arguments_instead_of_resolving_them() {
    let server = Url::parse("https://example.test/api/").unwrap();
    for value in [".", ".."] {
        let path = format!("/workspace/secrets/{}", segment(value));
        assert!(
            matches!(endpoint(&server, &path), Err(CliError::Input(_))),
            "{value}"
        );
    }
    for value in ["...", ".hidden", "a..b"] {
        let path = format!("/workspace/secrets/{}?q=..", segment(value));
        assert!(endpoint(&server, &path).is_ok(), "{value}");
    }
}

#[test]
fn maps_api_errors_to_exit_code_four() {
    let error = CliError::Api {
        status: reqwest::StatusCode::UNPROCESSABLE_ENTITY.as_u16(),
        code: "invalid_input".to_owned(),
        message: "bad value".to_owned(),
        details: None,
    };
    assert_eq!(error.exit_code(), 4);
    assert_eq!(error.json()["error"]["status"], 422);
    assert!(error.json()["error"].get("details").is_none());
    let conflict = CliError::Api {
        status: reqwest::StatusCode::CONFLICT.as_u16(),
        code: "unique_key_conflict".to_owned(),
        message: "taken".to_owned(),
        details: Some(json!({ "conflicting_record_id": "e" })),
    };
    assert_eq!(
        conflict.json()["error"]["details"]["conflicting_record_id"],
        "e"
    );
}

#[test]
fn auth_commands_require_stdin_secrets_and_support_a_session_file() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "--session-file",
            "session.json",
            "auth",
            "login",
            "workspace",
            "--email",
            "user@example.test",
            "--password-stdin",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "password-reset-confirm",
            "--reset-token-stdin",
            "--password-stdin",
        ])
        .is_ok()
    );

    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_path_buf();
    SessionFile::save(&path, "session-secret".to_owned(), "csrf-secret".to_owned()).unwrap();
    let loaded = SessionFile::load(Some(&path)).unwrap().unwrap();
    assert_eq!(loaded.session, "session-secret");
    assert_eq!(loaded.csrf, "csrf-secret");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[tokio::test]
async fn raw_responses_are_bounded_before_buffering() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/large",
            axum::routing::get(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    "x".repeat(MAX_RESPONSE_BYTES + 1),
                )
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let response = Client::new()
        .get(format!("http://{address}/large"))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        raw_response(response).await,
        Err(CliError::ResponseTooLarge)
    ));
    server.abort();
}

#[tokio::test]
async fn failed_download_leaves_the_existing_output_unchanged() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/download",
            axum::routing::get(|| async {
                axum::response::Response::new(axum::body::Body::from_stream(
                    futures_util::stream::iter(vec![
                        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"partial")),
                        Err(std::io::Error::other("interrupted transfer")),
                    ]),
                ))
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("artifact.bin");
    fs::write(&output, "previous").unwrap();
    let result = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    )
    .download("/download", &output, None)
    .await;
    assert!(matches!(result, Err(CliError::Transport(_))));
    assert_eq!(fs::read_to_string(output).unwrap(), "previous");
    server.abort();
}

#[tokio::test]
async fn bearer_token_skips_a_saved_browser_session() {
    let session_file = tempfile::NamedTempFile::new().unwrap();
    fs::write(session_file.path(), "not JSON").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route(
                "/health",
                axum::routing::get(|| async { axum::Json(json!({ "status": "ok" })) }),
            ),
        )
        .await
        .unwrap()
    });

    let body = run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: Some("personal-token".to_owned()),
        token_stdin: false,
        session_file: Some(session_file.path().to_path_buf()),
        credentials_file: Some(no_saved_login()),
        no_env: false,
        command: Command::Health { command: None },
    })
    .await
    .unwrap();
    assert_eq!(body, r#"{"status":"ok"}"#);
    server.abort();
}

#[tokio::test]
async fn forwards_http_json_without_reformatting() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route(
                "/health",
                axum::routing::get(|| async { axum::Json(json!({ "status": "ok" })) }),
            ),
        )
        .await
        .unwrap()
    });

    let body = run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: None,
        token_stdin: false,
        session_file: None,
        credentials_file: Some(no_saved_login()),
        no_env: false,
        command: Command::Health { command: None },
    })
    .await
    .unwrap();
    assert_eq!(body, r#"{"status":"ok"}"#);

    server.abort();
}

#[test]
fn stdin_secrets_need_exactly_one_non_empty_line_each() {
    assert_eq!(
        parse_stdin_lines("token\nsecret\n", ["reset token", "password"]).unwrap(),
        ["token".to_owned(), "secret".to_owned()]
    );
    let error = parse_stdin_lines("token\n\n", ["reset token", "password"]).unwrap_err();
    assert_eq!(error.to_string(), "password must be stdin line 2");
    assert!(parse_stdin_lines("a\nb\nc\n", ["reset token", "password"]).is_err());
}

/// Runs an `acli` command line against a server that answers every request
/// with `{method, path, query, body}` and returns that echo.
pub(super) async fn echo(args: &[&str]) -> Value {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new().fallback(
        |method: axum::http::Method, uri: axum::http::Uri, body: axum::body::Bytes| async move {
            let body = serde_json::from_slice::<Value>(&body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
            axum::Json(json!({
                "method": method.as_str(),
                "path": uri.path(),
                "query": uri.query(),
                "body": body,
            }))
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let url = format!("http://{address}");
    let mut command = vec!["acli", "--server", &url];
    command.extend_from_slice(args);
    let output = run(Cli::try_parse_from(command).unwrap()).await.unwrap();
    server.abort();
    serde_json::from_str(&output).unwrap()
}

#[test]
fn token_stdin_rejects_commands_that_also_read_stdin() {
    use clap::CommandFactory;

    let check = |args: &[&str]| {
        let matches = Cli::command().try_get_matches_from(args).unwrap();
        reject_shared_stdin(&matches)
    };
    let error = check(&[
        "acli",
        "--token-stdin",
        "extension",
        "secret",
        "set",
        "acme.erp",
        "token",
        "--value-stdin",
    ])
    .unwrap_err();
    assert!(matches!(&error, CliError::Input(_)));
    assert!(error.to_string().contains("--token-stdin"), "{error}");
    assert!(error.to_string().contains("--value-stdin"), "{error}");
    let error = check(&[
        "acli",
        "--token-stdin",
        "rule",
        "run-now",
        "00000000-0000-4000-8000-000000000001",
        "--idempotency-key",
        "check",
        "--dry-run",
        "--definition-stdin",
    ])
    .unwrap_err();
    assert!(error.to_string().contains("--definition-stdin"), "{error}");
    let error = check(&[
        "acli",
        "auth",
        "login",
        "acme",
        "--email",
        "a@example.com",
        "--password-stdin",
        "--token-stdin",
    ])
    .unwrap_err();
    assert!(error.to_string().contains("--password-stdin"), "{error}");
    let error = check(&[
        "acli",
        "--token-stdin",
        "rule",
        "validate",
        "--blueprint-id",
        "00000000-0000-4000-8000-000000000001",
        "--stdin",
    ]);
    assert!(error.is_err());
    check(&["acli", "--token-stdin", "extension", "list"]).unwrap();
    check(&[
        "acli",
        "auth",
        "login",
        "acme",
        "--email",
        "a@example.com",
        "--password-stdin",
    ])
    .unwrap();
}

//! Server-sent event parsing and following agent runs.

use super::*;

#[test]
fn event_parser_frames_server_sent_events_across_chunks() {
    let mut parser = EventParser::default();
    assert!(parser.push(b": keep-alive\n\nid: 1\nevent: sta").is_empty());
    let events = parser.push(b"tus\ndata: {\"a\":\r\ndata: 1}\n\nevent: terminal\ndata: {}\n\n");
    assert_eq!(
        events,
        vec![
            ServerEvent {
                id: Some("1".to_owned()),
                event: Some("status".to_owned()),
                data: "{\"a\":\n1}".to_owned(),
            },
            ServerEvent {
                id: None,
                event: Some("terminal".to_owned()),
                data: "{}".to_owned()
            },
        ]
    );
}

#[tokio::test]
async fn agent_run_events_resume_after_the_last_event_until_terminal() {
    use std::sync::{Arc, Mutex};

    let resumed_after = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/agent/runs/{run_id}/events",
            axum::routing::get({
                let resumed_after = resumed_after.clone();
                move |headers: axum::http::HeaderMap| {
                    let resumed_after = resumed_after.clone();
                    async move {
                        let last = headers
                            .get("last-event-id")
                            .map(|value| value.to_str().unwrap().to_owned());
                        resumed_after.lock().unwrap().push(last.clone());
                        let body = match last {
                            None => "id: 7\nevent: status\ndata: {\"status\":\"running\"}\n\n",
                            Some(_) => {
                                "id: 8\nevent: terminal\ndata: {\"status\":\"completed\"}\n\n"
                            }
                        };
                        (
                            [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                            body,
                        )
                    }
                }
            }),
        )
        .route(
            "/agent/runs/{run_id}",
            axum::routing::get(|| async { axum::Json(json!({"status": "running"})) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    assert_eq!(
        follow_run(&api, Uuid::from_u128(1), None).await.unwrap(),
        ""
    );
    assert_eq!(
        *resumed_after.lock().unwrap(),
        vec![None, Some("7".to_owned())]
    );
    server.abort();
}

/// Serves fixed SSE bodies for one run's events, one per connection, and the
/// run itself with `run_status`, and returns the API pointed at it.
pub(super) async fn sse_server(
    bodies: Vec<&'static str>,
    run_status: &'static str,
) -> (Api, tokio::task::JoinHandle<()>) {
    use std::sync::{Arc, Mutex};

    let bodies = Arc::new(Mutex::new(bodies.into_iter()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/agent/runs/{run_id}/events",
            axum::routing::get(move || {
                let body = bodies.lock().unwrap().next().expect("no further stream");
                async move {
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        body,
                    )
                }
            }),
        )
        .route(
            "/agent/runs/{run_id}",
            axum::routing::get(move || async move { axum::Json(json!({"status": run_status})) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    (api, server)
}

#[tokio::test]
async fn agent_run_events_stop_when_a_finished_runs_stream_ends_without_terminal() {
    // The run's events were purged, or the stream resumed after its terminal
    // event: the server closes cleanly with nothing to send.
    let (api, server) = sse_server(vec![": keep-alive\n\n", ""], "completed").await;
    let followed = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        follow_run(&api, Uuid::from_u128(1), Some("8".to_owned())),
    )
    .await
    .expect("follow_run kept reconnecting");
    assert_eq!(followed.unwrap(), "");
    server.abort();
}

#[tokio::test]
async fn agent_run_events_print_a_failed_runs_error_event_and_continue_to_terminal() {
    let (api, server) = sse_server(vec![
        "id: 7\nevent: error\ndata: {\"type\":\"error\"}\n\nid: 8\nevent: terminal\ndata: {\"status\":\"failed\"}\n\n",
    ], "failed")
    .await;
    assert_eq!(
        follow_run(&api, Uuid::from_u128(1), None).await.unwrap(),
        ""
    );
    let (api2, server2) = sse_server(
        vec!["event: error\ndata: agent run event stream failed\n\n"],
        "running",
    )
    .await;
    assert!(matches!(
        follow_run(&api2, Uuid::from_u128(1), None).await,
        Err(CliError::Transport(message)) if message == "agent run event stream failed"
    ));
    server.abort();
    server2.abort();
}

#[test]
fn a_closed_stdout_ends_streamed_output_cleanly() {
    struct ClosedPipe;
    impl std::io::Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(write_line(&mut ClosedPipe, "{}").unwrap(), Output::Closed);
    let mut open = Vec::new();
    assert_eq!(write_line(&mut open, "{}").unwrap(), Output::Open);
    assert_eq!(open, b"{}\n");
}

#[tokio::test]
async fn agent_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let sent = echo(&[
        "agent",
        "message",
        "send",
        id,
        "--content",
        "Fix titles",
        "--attachment-id",
        id,
    ])
    .await;
    assert_eq!(sent["path"], format!("/agent/conversations/{id}/messages"));
    assert_eq!(
        sent["body"],
        json!({ "content": "Fix titles", "attachment_ids": [id] })
    );
    let search = echo(&["agent", "conversation", "search", "--query", "linen shirts"]).await;
    assert_eq!(search["query"], "q=linen+shirts");
    let record = echo(&["agent", "conversation", "list", "--record-id", id]).await;
    assert_eq!(record["path"], "/agent/conversations/search");
    assert_eq!(record["query"], format!("record_id={id}"));
    let every = echo(&["agent", "conversation", "list", "--all"]).await;
    assert_eq!(every["query"], "scope=all");
    let approve = echo(&["agent", "approval", "approve", id]).await;
    assert_eq!(approve["path"], format!("/agent/tool-calls/{id}/approve"));
    let fill = echo(&[
        "agent",
        "smart-fill",
        "--record-id",
        id,
        "--default-context",
        "--content",
        "100% linen",
    ])
    .await;
    assert_eq!(
        fill["body"],
        json!({
            "record_id": id, "context_id": null, "is_default_context": true,
            "content": "100% linen", "conversation_id": null, "attachment_ids": [],
        })
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "agent",
            "conversation",
            "create",
            "--context-id",
            id
        ])
        .is_err()
    );
}

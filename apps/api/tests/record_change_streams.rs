use crate::support;

use std::time::Duration;

use api::{http::StreamControl, repository::AttricatRepository};
use support::*;

const BLUEPRINT: &str = "format_version: 1\ncode: streamed\nname: Streamed\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string";

async fn streamed_record(client: &Client, base: &str) -> Uuid {
    let blueprint = create_blueprint(client, base, BLUEPRINT).await;
    create_record(client, base, &blueprint).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn open(client: &Client, base: &str, record: Uuid) -> reqwest::Response {
    client
        .get(format!("{base}/records/{record}/events"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
}

/// Reads the stream into `received` until `done` holds for what was read.
async fn read_until(
    response: &mut reqwest::Response,
    received: &mut String,
    done: impl Fn(&str) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(15), async {
        while !done(received) {
            let chunk = response
                .chunk()
                .await
                .unwrap()
                .unwrap_or_else(|| panic!("stream ended early: {received}"));
            received.push_str(&String::from_utf8_lossy(&chunk));
        }
    })
    .await
    .unwrap_or_else(|_| panic!("stream did not deliver in time: {received}"));
}

fn has(needle: &str) -> impl Fn(&str) -> bool + '_ {
    move |received| received.contains(needle)
}

/// The status a new stream on `record` opens with.
async fn stream_status(client: &Client, base: &str, record: Uuid) -> StatusCode {
    client
        .get(format!("{base}/records/{record}/events"))
        .send()
        .await
        .unwrap()
        .status()
}

async fn set_title(client: &Client, base: &str, record: Uuid, title: &str) {
    client
        .post(format!("{base}/records/{record}/values"))
        .json(&json!({ "values": [{
            "kind": "scalar", "attribute_code": "title", "value": title
        }] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_streams_report_each_change_and_the_deletion(pool: PgPool) {
    let (base, server) = start_server(pool).await;
    let client = authenticated_client();
    let record = streamed_record(&client, &base).await;
    let mut response = open(&client, &base, record).await;
    let mut received = String::new();
    read_until(&mut response, &mut received, has("event: record.changed")).await;
    assert!(received.contains(&format!("\"record_id\":\"{record}\"")));

    set_title(&client, &base, record, "Changed elsewhere").await;
    read_until(&mut response, &mut received, |received| {
        received.matches("event: record.changed").count() >= 2
    })
    .await;

    client
        .delete(format!("{base}/records/{record}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    read_until(&mut response, &mut received, has("event: record.deleted")).await;
    let tail = tokio::time::timeout(Duration::from_secs(5), response.text())
        .await
        .expect("the stream stays open after the deletion")
        .unwrap();
    assert!(!tail.contains("event: record.changed"), "{tail}");
    assert_eq!(
        stream_status(&client, &base, record).await,
        StatusCode::NOT_FOUND
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_streams_stop_when_the_record_becomes_unreadable(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let record = streamed_record(&owner, &base).await;
    let (user, membership) = add_workspace_user(&pool).await;
    let grant = grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(record),
    )
    .await;
    let client = client_for(user);
    let mut response = open(&client, &base, record).await;
    let mut received = String::new();
    read_until(&mut response, &mut received, has("event: record.changed")).await;
    owner
        .delete(format!(
            "{base}/workspace/members/{membership}/grants/{grant}"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // A quiet stream checks access again within the re-authorization
    // interval plus one poll.
    let tail = tokio::time::timeout(Duration::from_secs(30), response.text())
        .await
        .expect("an open stream kept withdrawn access")
        .unwrap();
    assert!(tail.contains("event: error"), "{tail}");
    assert_eq!(
        stream_status(&client, &base, record).await,
        StatusCode::FORBIDDEN
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_streams_have_their_own_admission(pool: PgPool) {
    let agents = StreamControl::new(4, 1, Duration::from_secs(5));
    let records = StreamControl::new(4, 1, Duration::from_secs(5));
    let (base, server) = start_server_with_config(pool.clone(), |state| {
        state.stream_control = agents.clone();
        state.record_stream_control = records.clone();
    })
    .await;
    let owner = authenticated_client();
    let record = streamed_record(&owner, &base).await;
    let _first = open(&owner, &base, record).await;
    assert_eq!(
        stream_status(&owner, &base, record).await,
        StatusCode::SERVICE_UNAVAILABLE
    );

    // An agent run stream is still admitted beside the record stream.
    let repository = AttricatRepository::new(pool.clone(), bootstrap_workspace_id());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "stream")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            api::repository::ProviderSnapshot::chat_completions("http://127.0.0.1:1/v1", "test"),
        )
        .await
        .unwrap();
    assert_eq!(
        owner
            .get(format!("{base}/agent/runs/{}/events", run.id))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    records.shutdown();
    assert_eq!(
        stream_status(&owner, &base, record).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
    server.abort();
}

use crate::support;

use api::{
    account::{Password, hash_password},
    activity_metrics::{RATE_LIMITED_REQUESTS_METRIC, RECORD_MUTATIONS_METRIC},
    constants::LOGIN_ATTEMPTS_PER_WINDOW,
};
use support::*;

const SIGN_INS_METRIC: &str = "attricat_auth_sign_ins_total";
const OWNER_EMAIL: &str = "api-test-owner@example.test";
const OWNER_PASSWORD: &str = "correct horse battery staple";
const BLUEPRINT: &str = r#"
format_version: 1
code: om_item
name: Metrics item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: name, label: Name}
attributes:
  - code: name
    value_type: string
"#;

async fn scrape(base_url: &str) -> String {
    Client::new()
        .get(format!("{base_url}/metrics"))
        .bearer_auth(METRICS_TOKEN)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .text()
        .await
        .unwrap()
}

/// The value of the `name` series carrying every one of `labels`, or zero.
fn series(metrics: &str, name: &str, labels: &[(&str, &str)]) -> f64 {
    metrics
        .lines()
        .filter(|line| line.starts_with(&format!("{name}{{")))
        .filter(|line| {
            labels
                .iter()
                .all(|(key, value)| line.contains(&format!("{key}=\"{value}\"")))
        })
        .filter_map(|line| line.rsplit_once(' ')?.1.parse::<f64>().ok())
        .sum()
}

async fn sign_in(base_url: &str, email: &str, password: &str) -> StatusCode {
    Client::new()
        .post(format!("{base_url}/auth/login"))
        .json(&json!({ "login_identifier": "default.local", "email": email, "password": password }))
        .send()
        .await
        .unwrap()
        .status()
}

// Every test in this binary shares one recorder and the bootstrap workspace,
// so the assertions are on increases of at least what this test caused.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sign_ins_rate_limits_and_record_mutations_are_counted(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let hash = hash_password(&Password::new(OWNER_PASSWORD)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .bind(hash.as_phc())
        .execute(&pool)
        .await
        .unwrap();
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url, BLUEPRINT).await;
    let before = scrape(&base_url).await;

    assert_eq!(
        sign_in(&base_url, OWNER_EMAIL, "wrong password").await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        sign_in(&base_url, OWNER_EMAIL, OWNER_PASSWORD).await,
        StatusCode::OK
    );
    // Guesses at another account exhaust its own window.
    let guessed = "nobody@example.test";
    for _ in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        sign_in(&base_url, guessed, "guess").await;
    }
    assert_eq!(
        sign_in(&base_url, guessed, "guess").await,
        StatusCode::TOO_MANY_REQUESTS
    );

    let batch: Value = client
        .post(format!("{base_url}/v1/records/batch"))
        .json(&json!({ "operations": [
            {"op": "create", "blueprint": {"code": "om_item"}, "values": []},
            {"op": "create", "blueprint": {"code": "om_item"}, "values": []},
            {"op": "create", "blueprint": {"code": "om_item"}, "values": []},
        ]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let record = create_record(&client, &base_url, &blueprint).await;
    let id = record["id"].as_str().unwrap();
    client
        .put(format!("{base_url}/v1/records/{id}"))
        .json(&json!({ "values": [] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let deleted = batch["operations"][0]["record"]["id"].as_str().unwrap();
    client
        .delete(format!("{base_url}/records/{deleted}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let after = scrape(&base_url).await;
    let increase = |name: &str, labels: &[(&str, &str)]| {
        series(&after, name, labels) - series(&before, name, labels)
    };
    let password = ("method", "local_password");
    assert!(increase(SIGN_INS_METRIC, &[password, ("outcome", "succeeded")]) >= 1.0);
    assert!(
        increase(
            SIGN_INS_METRIC,
            &[password, ("outcome", "invalid_credentials")]
        ) >= 1.0 + f64::from(LOGIN_ATTEMPTS_PER_WINDOW)
    );
    assert!(increase(SIGN_INS_METRIC, &[password, ("outcome", "rate_limited")]) >= 1.0);
    assert!(increase(RATE_LIMITED_REQUESTS_METRIC, &[("limiter", "login")]) >= 1.0);
    let workspace = ("workspace_id", BOOTSTRAP_WORKSPACE_ID);
    // A batch counts each record it writes.
    assert!(
        increase(
            RECORD_MUTATIONS_METRIC,
            &[workspace, ("operation", "created")]
        ) >= 4.0
    );
    assert!(
        increase(
            RECORD_MUTATIONS_METRIC,
            &[workspace, ("operation", "updated")]
        ) >= 1.0
    );
    assert!(
        increase(
            RECORD_MUTATIONS_METRIC,
            &[workspace, ("operation", "deleted")]
        ) >= 1.0
    );
    assert!(!after.contains(OWNER_EMAIL));

    server.abort();
}

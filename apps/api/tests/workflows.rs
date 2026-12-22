use crate::support;
use std::time::Duration;

use api::{
    event_dispatcher::{self, DispatcherConfig, EventHandlerRegistry},
    repository::AttricatRepository,
    task_worker::{self, TaskHandlerRegistry, TaskWorkerConfig},
    workflow_runtime,
};
use support::*;
use tokio::sync::watch;

const DEFINITION: &str = "format_version: 1\ncode: tag_new_products\nname: Tag new products\ntriggers:\n  - event_type: record.created.v1\nactions:\n  - type: system_tags_add\n    tags: [new]";

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workflow_lifecycle_keeps_immutable_revisions(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let invalid = client.post(format!("{base_url}/workflows/validate")).json(&json!({"definition":"format_version: 1\ncode: x\nname: x\nscript: 'no'\ntriggers: []\nactions: []"})).send().await.unwrap();
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let created: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition":DEFINITION}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = created["id"].as_str().unwrap();
    assert_eq!(created["status"], "draft");
    let enabled = client
        .post(format!("{base_url}/workflows/{id}/versions/1/enable"))
        .send()
        .await
        .unwrap();
    assert_eq!(enabled.status(), StatusCode::UNPROCESSABLE_ENTITY);
    client
        .post(format!("{base_url}/workflows/{id}/versions/1/publish"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let enabled: Value = client
        .post(format!("{base_url}/workflows/{id}/versions/1/enable"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(enabled["enabled_version"], 1);
    let revised: Value = client
        .post(format!("{base_url}/workflows/{id}/versions"))
        .json(&json!({"definition":DEFINITION.replace("Tag new products", "Tag products") }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(revised["version"], 2);
    assert_eq!(revised["status"], "draft");
    let disabled: Value = client
        .post(format!("{base_url}/workflows/{id}/disable"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(disabled["enabled_version"].is_null());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn completion_failure_on_final_attempt_dead_letters_workflow_run_and_replays_generation(
    pool: PgPool,
) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: workflow_completion_failure_product
name: Workflow completion failure product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: untitled
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    let definition = "format_version: 2\ncode: completion_failure\nname: Completion failure\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [completed]";
    let workflow: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition": definition}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let workflow_id = workflow["id"].as_str().unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/enable"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let run: Value = client
        .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
        .json(&json!({"record_id": record_id, "idempotency_key": "completion-final-failure"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let run_id: Uuid = run["id"].as_str().unwrap().parse().unwrap();
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );

    // This constraint fails only the post-action completion update. The
    // terminal fallback must atomically dead-letter its run and envelope.
    sqlx::query(
        "ALTER TABLE workflow_runs ADD CONSTRAINT completion_failure CHECK (status <> 'completed')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE tasks SET failures=max_failures-1 WHERE kind='workflow_run.v1' AND subject_id=$1",
    )
    .bind(run_id)
    .execute(&pool)
    .await
    .unwrap();
    let task = repository
        .claim_task("completion-final", Duration::from_secs(30))
        .await
        .unwrap()
        .unwrap();

    assert!(matches!(
        workflow_runtime::task_handler(repository.clone())
            .handle(task)
            .await
            .unwrap(),
        task_worker::TaskOutcome::DeadLettered
    ));
    let (run_status, task_status, run_attempts): (String, String, i32) = sqlx::query_as(
        "SELECT r.status,t.status,r.attempts FROM workflow_runs r JOIN tasks t ON t.subject_id=r.id AND t.kind='workflow_run.v1' WHERE r.id=$1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (run_status.as_str(), task_status.as_str(), run_attempts),
        ("dead_letter", "dead_letter", 1)
    );

    assert!(
        repository
            .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap())
            .replay_workflow_run(run_id)
            .await
            .unwrap()
    );
    let (generation, status): (i32, String) = sqlx::query_as(
        "SELECT generation,status FROM tasks WHERE kind='workflow_run.v1' AND subject_id=$1 ORDER BY generation DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((generation, status.as_str()), (1, "queued"));
    server.abort();
}

async fn wait_for_completed_retry(pool: &PgPool, run_id: Uuid) {
    for _ in 0..100 {
        let (status, attempts, run_attempts): (String, i32, i32) = sqlx::query_as(
            "SELECT r.status, t.attempts, r.attempts FROM workflow_runs r JOIN tasks t ON t.subject_id=r.id AND t.kind='workflow_run.v1' WHERE r.id=$1",
        )
                .bind(run_id)
                .fetch_one(pool)
                .await
                .unwrap();
        if status == "completed" && attempts >= 2 {
            // The run reports the attempts it took, not the default zero.
            assert_eq!(run_attempts, attempts);
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("workflow run {run_id} was not reclaimed after its action committed");
}

async fn wait_for_tag(pool: &PgPool, record_id: Uuid, tag: &str) {
    for _ in 0..100 {
        let tags: Vec<String> = sqlx::query_scalar("SELECT system_tags FROM records WHERE id=$1")
            .bind(record_id)
            .fetch_one(pool)
            .await
            .unwrap();
        if tags.iter().any(|current| current == tag) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let runs: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT status, last_error FROM workflow_runs ORDER BY created_at")
            .fetch_all(pool)
            .await
            .unwrap();
    panic!("workflow action did not add {tag}; runs: {runs:?}");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_marker_is_preserved_by_ordinary_tag_add_automation(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: sample_workflow_product
name: Sample workflow product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: untitled
"#,
    )
    .await;
    let workflow: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition":DEFINITION}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let workflow_id = workflow["id"].as_str().unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/enable"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let (shutdown_tx, shutdown_rx) = watch::channel(());
    let dispatcher = event_dispatcher::start(
        repository.clone(),
        workflow_runtime::add_to_registry(EventHandlerRegistry::default_handlers()),
        DispatcherConfig::new(
            Duration::from_millis(50),
            Duration::from_millis(10),
            Duration::from_millis(50),
            5,
            Duration::from_millis(10),
        )
        .unwrap(),
        shutdown_rx.clone(),
    );
    tokio::time::sleep(Duration::from_millis(50)).await;

    let ordinary = create_record(&client, &base_url, &blueprint).await;
    let ordinary_id = Uuid::parse_str(ordinary["id"].as_str().unwrap()).unwrap();
    let rejected = client
        .put(format!("{base_url}/records/{ordinary_id}"))
        .json(&json!({"system_tags":["attricat.sample"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let sample = create_record(&client, &base_url, &blueprint).await;
    let sample_id = Uuid::parse_str(sample["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE records SET system_tags=ARRAY['attricat.sample']::text[] WHERE id=$1")
        .bind(sample_id)
        .execute(&pool)
        .await
        .unwrap();

    let worker = task_worker::start(
        repository.clone(),
        TaskHandlerRegistry::new(vec![workflow_runtime::task_handler(repository)]).unwrap(),
        TaskWorkerConfig {
            worker_id: "sample-workflow-test-worker".into(),
            concurrency: 1,
            poll_interval: Duration::from_millis(10),
            shutdown_grace: Duration::from_secs(1),
        },
        shutdown_rx,
    );
    wait_for_tag(&pool, sample_id, "new").await;
    let tags: Vec<String> = sqlx::query_scalar("SELECT system_tags FROM records WHERE id=$1")
        .bind(sample_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(tags.contains(&"attricat.sample".to_owned()));
    assert!(tags.contains(&"new".to_owned()));

    let preserved = client
        .put(format!("{base_url}/records/{sample_id}"))
        .json(&json!({"system_tags":["attricat.sample","new","manual"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(preserved.status(), StatusCode::OK);
    let removed = client
        .put(format!("{base_url}/records/{sample_id}"))
        .json(&json!({"system_tags":["new","manual"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::OK);
    assert_eq!(removed.json::<Value>().await.unwrap()["is_sample"], false);

    shutdown_tx.send(()).unwrap();
    for handle in dispatcher {
        handle.await.unwrap();
    }
    worker.await.unwrap().unwrap();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workflow_outbox_dispatcher_and_worker_are_idempotent_and_disable_safe(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let (shutdown_tx, shutdown_rx) = watch::channel(());
    let dispatcher = event_dispatcher::start(
        repository.clone(),
        workflow_runtime::add_to_registry(EventHandlerRegistry::default_handlers()),
        DispatcherConfig::new(
            Duration::from_millis(50),
            Duration::from_millis(10),
            Duration::from_millis(50),
            5,
            Duration::from_millis(10),
        )
        .unwrap(),
        shutdown_rx.clone(),
    );
    let worker = task_worker::start(
        repository.clone(),
        TaskHandlerRegistry::new(vec![workflow_runtime::task_handler(repository)]).unwrap(),
        TaskWorkerConfig {
            worker_id: "workflow-test-worker".into(),
            concurrency: 1,
            poll_interval: Duration::from_millis(10),
            shutdown_grace: Duration::from_secs(1),
        },
        shutdown_rx,
    );

    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: workflow_test_product
name: Workflow test product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: untitled
"#,
    )
    .await;
    // This record predates activation and must never be selected by the
    // trigger record's action.
    let untouched = create_record(&client, &base_url, &blueprint).await;
    let untouched_id = Uuid::parse_str(untouched["id"].as_str().unwrap()).unwrap();

    let created: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition": DEFINITION}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let workflow_id = Uuid::parse_str(created["id"].as_str().unwrap()).unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/enable"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = Uuid::parse_str(record["id"].as_str().unwrap()).unwrap();
    wait_for_tag(&pool, record_id, "new").await;
    let untouched_tags: Vec<String> =
        sqlx::query_scalar("SELECT system_tags FROM records WHERE id=$1")
            .bind(untouched_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!untouched_tags.iter().any(|tag| tag == "new"));

    let (run_id, trigger_event_id): (Uuid, Uuid) = sqlx::query_as(
        "SELECT id, trigger_event_id FROM workflow_runs WHERE workflow_id=$1 AND workflow_version=1",
    )
    .bind(workflow_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_run_actions WHERE run_id=$1 AND action_index=0",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    let action_events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM domain_events WHERE causation_id=$1 AND source_name=$2 AND aggregate_id=$3",
    )
    .bind(trigger_event_id)
    .bind(format!("workflow:{workflow_id}"))
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(action_events, 1);
    let workflow_audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE metadata->>'workflow_run_id'=$1",
    )
    .bind(run_id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(workflow_audits, 1);

    // Re-delivering the durable trigger after completion exercises intake's
    // unique run key; it must not produce another mutation, audit, or outbox row.
    sqlx::query(
        "UPDATE event_deliveries SET status='pending', completed_at=NULL, next_attempt_at=clock_timestamp(), lease_owner=NULL, lease_until=NULL WHERE event_id=$1",
    )
    .bind(trigger_event_id)
    .execute(&pool)
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_runs WHERE workflow_id=$1 AND trigger_event_id=$2",
        )
        .bind(workflow_id)
        .bind(trigger_event_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE metadata->>'workflow_run_id'=$1",
        )
        .bind(run_id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM domain_events WHERE causation_id=$1 AND source_name=$2 AND aggregate_id=$3",
        )
        .bind(trigger_event_id)
        .bind(format!("workflow:{workflow_id}"))
        .bind(record_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );

    // Model a worker crash after the action transaction commits but before run
    // acknowledgement. Reclaiming this expired lease reaches the action marker
    // and must only acknowledge, never write a second effect or audit record.
    assert_eq!(
        sqlx::query(
            "UPDATE workflow_runs SET status='pending', completed_at=NULL WHERE id=$1 AND status='completed'",
        )
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap()
        .rows_affected(),
        1
    );
    assert_eq!(
        sqlx::query(
            "UPDATE tasks SET status='leased', lease_owner='crashed-worker', lease_token=$2, lease_until=clock_timestamp()-interval '1 millisecond' WHERE kind='workflow_run.v1' AND subject_id=$1 AND status='succeeded'",
        )
        .bind(run_id)
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap()
        .rows_affected(),
        1
    );
    wait_for_completed_retry(&pool, run_id).await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_run_actions WHERE run_id=$1 AND action_index=0",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE metadata->>'workflow_run_id'=$1",
        )
        .bind(run_id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM domain_events WHERE causation_id=$1 AND source_name=$2 AND aggregate_id=$3",
        )
        .bind(trigger_event_id)
        .bind(format!("workflow:{workflow_id}"))
        .bind(record_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );

    // Stop the worker so the next durable run remains pending, then disable it.
    // Disable atomically cancels queued/leased runs and no action marker is written.
    let _ = shutdown_tx.send(());
    worker.await.unwrap().unwrap();
    for handle in dispatcher {
        handle.await.unwrap();
    }

    // Workflow replay creates a new task generation, not another domain run.
    // It is safe to replay after a lease loss because action markers remain the
    // durable exactly-once boundary.
    sqlx::query("UPDATE workflow_runs SET status='dead_letter',failed_at=clock_timestamp(),completed_at=NULL WHERE id=$1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tasks SET status='dead_letter',lease_owner=NULL,lease_token=NULL,lease_until=NULL,failed_at=clock_timestamp() WHERE kind='workflow_run.v1' AND subject_id=$1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        AttricatRepository::system(pool.clone())
            .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap())
            .replay_workflow_run(run_id)
            .await
            .unwrap()
    );
    let (generation, status): (i32, String) = sqlx::query_as(
        "SELECT generation,status FROM tasks WHERE kind='workflow_run.v1' AND subject_id=$1 ORDER BY generation DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((generation, status.as_str()), (1, "queued"));

    let blocked = create_record(&client, &base_url, &blueprint).await;
    let blocked_id = Uuid::parse_str(blocked["id"].as_str().unwrap()).unwrap();
    let blocked_event_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM domain_events WHERE aggregate_id=$1 AND event_type='record.created.v1' ORDER BY sequence DESC LIMIT 1",
    )
    .bind(blocked_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap())
        .fan_out_workflow_runs(&support::domain_event(&pool, blocked_event_id).await)
        .await
        .unwrap();
    // Hold the task lease while leaving the run pending. Disable cancels the
    // domain row, and a leased task checks that fence before another action.
    assert_eq!(
        sqlx::query(
            "UPDATE tasks t SET status='leased', lease_owner='test-claim', lease_token=$3, lease_until=clock_timestamp()+interval '1 minute' FROM workflow_runs r WHERE t.kind='workflow_run.v1' AND t.subject_id=r.id AND r.workflow_id=$1 AND r.trigger_event_id=$2 AND t.status='queued'",
        )
        .bind(workflow_id)
        .bind(blocked_event_id)
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap()
        .rows_affected(),
        1
    );
    client
        .post(format!("{base_url}/workflows/{workflow_id}/disable"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let (status, actions): (String, i64) = sqlx::query_as(
        "SELECT r.status, (SELECT count(*) FROM workflow_run_actions a WHERE a.run_id=r.id) FROM workflow_runs r WHERE r.workflow_id=$1 AND r.trigger_event_id=$2",
    )
    .bind(workflow_id)
    .bind(blocked_event_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "cancelled");
    assert_eq!(actions, 0);
    let tags: Vec<String> = sqlx::query_scalar("SELECT system_tags FROM records WHERE id=$1")
        .bind(blocked_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!tags.iter().any(|tag| tag == "new"));
    server.abort();
}

async fn enabled_workflow(client: &Client, base_url: &str, definition: &str) -> Uuid {
    let response = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap();
    assert!(
        response.status().is_success(),
        "{}",
        response.text().await.unwrap()
    );
    let workflow: Value = response.json().await.unwrap();
    let id = workflow["id"].as_str().unwrap();
    for step in ["publish", "enable"] {
        client
            .post(format!("{base_url}/workflows/{id}/versions/1/{step}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    id.parse().unwrap()
}

/// Fans out the record's most recent outbox event and returns the runs created.
async fn fan_out_latest_event(pool: &PgPool, record_id: &str) -> (String, u64) {
    let event = support::latest_domain_event(pool, Uuid::parse_str(record_id).unwrap(), None).await;
    let created = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap())
        .fan_out_workflow_runs(&event)
        .await
        .unwrap();
    (event.event_type, created)
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn event_triggers_run_only_when_a_listed_attribute_changed(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: reviewed_document
name: Reviewed document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: body
    value_type: string
  - code: license
    value_type: relationship
"#,
    )
    .await;
    enabled_workflow(
        &client,
        &base_url,
        r#"format_version: 2
code: rereview_on_content_change
name: Re-review on content change
triggers:
  - event_type: attribute_value.changed.v1
    attributes: [body, license]
  - event_type: relationship.changed.v1
    attributes: [body, license]
actions:
  - type: system_tags_add
    tags: [needs-review]"#,
    )
    .await;
    let document = create_record(&client, &base_url, &blueprint).await;
    let id = document["id"].as_str().unwrap();
    let license = create_record(&client, &base_url, &blueprint).await;
    let write = |code: &str, value: &str| {
        client
            .post(format!("{base_url}/records/{id}/values"))
            .json(&json!({"values":[scalar(code, value)]}))
    };

    write("title", "Spec")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("attribute_value.changed.v1".into(), 0),
        "an unlisted attribute must not start a run"
    );
    write("body", "v1")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("attribute_value.changed.v1".into(), 1)
    );
    // Re-saving the same value produces no fact, so the filter does not match.
    write("body", "v1")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(fan_out_latest_event(&pool, id).await.1, 0);
    client
        .post(format!("{base_url}/records/{id}/relationships/replace"))
        .json(&json!({"relationships":[{"attribute_code":"license","target_record_ids":[license["id"]]}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("relationship.changed.v1".into(), 1),
        "adding a relationship target is a change to that attribute"
    );
    client
        .post(format!("{base_url}/records/{id}/relationships/remove"))
        .json(&json!({"relationships":[{"attribute_code":"license","target_record_ids":[license["id"]]}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("relationship.changed.v1".into(), 1),
        "removing a relationship target is a change to that attribute"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn event_triggers_filter_on_relationship_change_kinds(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: licensed_document
name: Licensed document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: license
    value_type: relationship
"#,
    )
    .await;
    enabled_workflow(
        &client,
        &base_url,
        r#"format_version: 2
code: license_added
name: License added
triggers:
  - event_type: relationship.changed.v1
    attributes: [license]
    change_kinds: [relationship_add]
actions:
  - type: system_tags_add
    tags: [licensed]"#,
    )
    .await;
    let document = create_record(&client, &base_url, &blueprint).await;
    let id = document["id"].as_str().unwrap();
    let license = create_record(&client, &base_url, &blueprint).await;
    let relationships = |action: &str| {
        client
            .post(format!("{base_url}/records/{id}/relationships/{action}"))
            .json(&json!({"relationships":[{"attribute_code":"license","target_record_ids":[license["id"]]}]}))
    };

    relationships("replace")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("relationship.changed.v1".into(), 1),
        "adding a target matches relationship_add"
    );
    relationships("remove")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("relationship.changed.v1".into(), 0),
        "removing a target does not match relationship_add"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn event_triggers_filter_on_added_and_removed_tags(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: tagged_document
name: Tagged document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#,
    )
    .await;
    enabled_workflow(
        &client,
        &base_url,
        r#"format_version: 2
code: approval_changed
name: Approval changed
triggers:
  - event_type: record.updated.v1
    tags_added: [approved]
  - event_type: record.updated.v1
    tags_removed: [approved]
actions:
  - type: system_tags_add
    tags: [approval-changed]"#,
    )
    .await;
    let document = create_record(&client, &base_url, &blueprint).await;
    let id = document["id"].as_str().unwrap();
    let set_tags = |tags: Value| {
        client
            .put(format!("{base_url}/records/{id}"))
            .json(&json!({ "system_tags": tags }))
    };

    set_tags(json!(["draft"]))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await,
        ("record.updated.v1".into(), 0),
        "an unlisted tag must not start a run"
    );
    set_tags(json!(["draft", "approved"]))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let event = support::latest_domain_event(&pool, Uuid::parse_str(id).unwrap(), None).await;
    assert_eq!(event.payload["tags_added"], json!(["approved"]));
    assert_eq!(fan_out_latest_event(&pool, id).await.1, 1);
    set_tags(json!(["draft", "approved"]))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(
        fan_out_latest_event(&pool, id).await.1,
        0,
        "re-saving the same tags changes none"
    );
    set_tags(json!(["draft"]))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let event = support::latest_domain_event(&pool, Uuid::parse_str(id).unwrap(), None).await;
    assert_eq!(event.payload["tags_removed"], json!(["approved"]));
    assert_eq!(fan_out_latest_event(&pool, id).await.1, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn event_triggers_run_only_for_listed_blueprints(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = |code: &str| {
        format!(
            r#"
format_version: 1
code: '{code}'
name: '{code}'
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#
        )
    };
    let product = create_blueprint(&client, &base_url, &blueprint("scoped_product")).await;
    let service = create_blueprint(&client, &base_url, &blueprint("scoped_service")).await;
    let other = create_blueprint(&client, &base_url, &blueprint("scoped_other")).await;
    let definition = |blueprints: &str| {
        format!(
            r#"format_version: 2
code: tag_catalogue_changes
name: Tag catalogue changes
triggers:
  - event_type: attribute_value.changed.v1
    blueprints: [{blueprints}]
actions:
  - type: system_tags_add
    tags: [catalogue-changed]"#
        )
    };

    // A typo would silently stop the workflow, so unknown codes are refused.
    let unknown = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({ "definition": definition(r#""scoped_product", "scoped_typo""#) }))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let error: Value = unknown.json().await.unwrap();
    assert_eq!(error["error"]["code"], "invalid_workflow_definition");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("scoped_typo"),
        "{error}"
    );

    // With every trigger scoped, writes to the trigger record must name an
    // attribute those blueprints declare, or a reusable attribute.
    client
        .post(format!("{base_url}/reusable-attributes"))
        .json(&json!({ "definition": "code: reviewer\nname: Reviewer\nvalue_type: string\n" }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let writing = |code: &str, attribute: &str| {
        json!({ "definition": format!(
            r#"format_version: 2
code: '{code}'
name: 'Write {attribute}'
triggers:
  - event_type: record.created.v1
    blueprints: [scoped_product]
actions:
  - type: attribute_write
    attribute_code: '{attribute}'
    fixed: x"#
        ) })
    };
    // The editor's live check runs the same rule as a save.
    for path in ["workflows/validate", "workflows"] {
        let misspelt = client
            .post(format!("{base_url}/{path}"))
            .json(&writing("write_titel", "titel"))
            .send()
            .await
            .unwrap();
        assert_eq!(
            misspelt.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{path}"
        );
        let error: Value = misspelt.json().await.unwrap();
        assert_eq!(
            error["error"]["message"],
            "invalid workflow definition: action writes attribute 'titel' that none of the trigger blueprints (scoped_product) declares",
            "{path}"
        );
    }
    for (code, attribute) in [("write_title", "title"), ("write_reviewer", "reviewer")] {
        client
            .post(format!("{base_url}/workflows"))
            .json(&writing(code, attribute))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    enabled_workflow(
        &client,
        &base_url,
        &definition(r#""scoped_product", "scoped_service""#),
    )
    .await;
    for (blueprint, runs) in [(&product, 1), (&service, 1), (&other, 0)] {
        let record = create_record(&client, &base_url, blueprint).await;
        let id = record["id"].as_str().unwrap();
        client
            .post(format!("{base_url}/records/{id}/values"))
            .json(&json!({"values":[scalar("title", "Changed")]}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        assert_eq!(
            fan_out_latest_event(&pool, id).await,
            ("attribute_value.changed.v1".into(), runs),
            "{}",
            blueprint["code"]
        );
    }
    server.abort();
}

const LICENSED_PRODUCT: &str = r#"
format_version: 1
code: licensed_product
name: Licensed product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: license
    value_type: relationship
  - code: status
    value_type: string
    value_schema: '{"type":"string","enum":["draft","approved","in_review","retired"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"approved","label":"Approved"},{"code":"in_review","label":"In review"},{"code":"retired","label":"Retired"}],"transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"approved"},{"from":"approved","to":"in_review"},{"from":"draft","to":"retired"}]}}'
"#;

async fn licensed_product(
    client: &Client,
    base_url: &str,
    license: Option<&Value>,
    status: &str,
) -> Uuid {
    let mut values = vec![scalar("status", "draft")];
    if let Some(license) = license {
        values.push(relationship("license", license));
    }
    let record =
        create_record_with(client, base_url, "licensed_product", Value::from(values)).await;
    let id = record["id"].as_str().unwrap();
    if status != "draft" {
        client
            .put(format!("{base_url}/records/{id}"))
            .json(&json!({"expected_updated_at":record["updated_at"],"values":[scalar("status", status)]}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    id.parse().unwrap()
}

async fn product_state(pool: &PgPool, id: Uuid) -> (Option<String>, bool) {
    let (status, tags): (Option<String>, Vec<String>) = sqlx::query_as(
        "SELECT e.projections->'preview'->'default'->>'status', e.system_tags FROM records e WHERE e.id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    (status, tags.iter().any(|tag| tag == "needs-review"))
}

/// Claims and handles the run's task once, then requeues it if it failed.
async fn handle_workflow_task_once(repository: &AttricatRepository) -> bool {
    let task = repository
        .claim_task("referencing-test", Duration::from_secs(30))
        .await
        .unwrap()
        .expect("a queued workflow task");
    let (id, owner, token) = (task.id, task.lease_owner.clone(), task.lease_token);
    match workflow_runtime::task_handler(repository.clone())
        .handle(task)
        .await
    {
        Ok(_) => true,
        Err(error) => {
            let message: String = error.message.chars().take(1000).collect();
            repository
                .retry_task_at(
                    id,
                    &owner,
                    token,
                    // Backdated: claims compare against the database clock, which can trail this one.
                    chrono::Utc::now() - chrono::Duration::seconds(1),
                    "workflow_run",
                    &message,
                )
                .await
                .unwrap();
            false
        }
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn referencing_update_validates_each_target_and_retries_only_failures(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: license_record
name: License
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#,
    )
    .await;
    create_blueprint(&client, &base_url, LICENSED_PRODUCT).await;
    let license = create_record_with(&client, &base_url, "license_record", json!([])).await;
    let other_license = create_record_with(&client, &base_url, "license_record", json!([])).await;
    let first = licensed_product(&client, &base_url, Some(&license), "approved").await;
    let second = licensed_product(&client, &base_url, Some(&license), "approved").await;
    let retired = licensed_product(&client, &base_url, Some(&license), "retired").await;
    let unrelated = licensed_product(&client, &base_url, Some(&other_license), "approved").await;
    let unlinked = licensed_product(&client, &base_url, None, "approved").await;

    let workflow_id = enabled_workflow(
        &client,
        &base_url,
        r#"format_version: 2
code: license_changed
name: Send licensed products back to review
triggers:
  - type: manual
actions:
  - type: referencing_records_update
    relationship_attribute: license
    max_targets: 10
    actions:
      - type: attribute_write
        attribute_code: status
        fixed: in_review
      - type: system_tags_add
        tags: [needs-review]"#,
    )
    .await;
    let run: Value = client
        .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
        .json(&json!({"record_id": license["id"], "idempotency_key": "license-changed"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let run_id = run["id"].as_str().unwrap();
    let repository = AttricatRepository::new(pool.clone(), BOOTSTRAP_WORKSPACE_ID.parse().unwrap());

    // The retired product has no transition to in_review: it fails on its own
    // while the other targets commit, and the run stays pending for a retry.
    assert!(!handle_workflow_task_once(&repository).await);
    for id in [first, second] {
        assert_eq!(
            product_state(&pool, id).await,
            (Some("in_review".into()), true)
        );
    }
    assert_eq!(
        product_state(&pool, retired).await,
        (Some("retired".into()), false)
    );
    for id in [unrelated, unlinked] {
        assert_eq!(
            product_state(&pool, id).await,
            (Some("approved".into()), false)
        );
    }
    let targets = get_json(
        &client,
        format!("{base_url}/workflow-runs/{run_id}/targets"),
    )
    .await;
    let targets = targets["items"].as_array().unwrap();
    assert_eq!(targets.len(), 3);
    let target = |id: Uuid| {
        targets
            .iter()
            .find(|target| target["record_id"] == id.to_string())
            .unwrap()
            .clone()
    };
    assert_eq!(target(first)["status"], "completed");
    assert_eq!(target(second)["status"], "completed");
    assert_eq!(target(retired)["status"], "failed");
    assert!(
        target(retired)["last_error"]
            .as_str()
            .unwrap()
            .contains("status"),
        "{targets:?}"
    );
    let audits_after_first_attempt: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE metadata->>'workflow_run_id'=$1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits_after_first_attempt, 2);

    // A retry revisits only the failed target and never repeats completed writes.
    assert!(!handle_workflow_task_once(&repository).await);
    let retried = get_json(
        &client,
        format!("{base_url}/workflow-runs/{run_id}/targets"),
    )
    .await;
    let retried = retried["items"].as_array().unwrap();
    let attempts = |id: Uuid| {
        retried
            .iter()
            .find(|target| target["record_id"] == id.to_string())
            .unwrap()["attempts"]
            .clone()
    };
    assert_eq!((attempts(first), attempts(retired)), (json!(1), json!(2)));

    // Once the failing record stops referencing the license, the retry settles
    // it as skipped and the action completes.
    client
        .post(format!("{base_url}/records/{retired}/relationships/remove"))
        .json(&json!({"relationships":[{"attribute_code":"license","target_record_ids":[license["id"]]}]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(handle_workflow_task_once(&repository).await);
    let (status, actions): (String, i64) = sqlx::query_as(
        "SELECT r.status,(SELECT count(*) FROM workflow_run_actions a WHERE a.run_id=r.id) FROM workflow_runs r WHERE r.id=$1::uuid",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((status.as_str(), actions), ("completed", 1));
    let settled: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT record_id,status FROM workflow_run_action_targets WHERE run_id=$1::uuid ORDER BY record_id",
    )
    .bind(run_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(settled.contains(&(retired, "skipped".into())));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE metadata->>'workflow_run_id'=$1",
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );
    let missing = client
        .get(format!(
            "{base_url}/workflow-runs/{}/targets",
            Uuid::new_v4()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn referencing_update_refuses_more_targets_than_its_limit(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let license_blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: limited_license\nname: License\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    create_blueprint(&client, &base_url, LICENSED_PRODUCT).await;
    let license = create_record(&client, &base_url, &license_blueprint).await;
    let first = licensed_product(&client, &base_url, Some(&license), "approved").await;
    let second = licensed_product(&client, &base_url, Some(&license), "approved").await;
    let workflow_id = enabled_workflow(
        &client,
        &base_url,
        "format_version: 2\ncode: limited\nname: Limited\ntriggers:\n  - type: manual\nactions:\n  - type: referencing_records_update\n    relationship_attribute: license\n    max_targets: 1\n    actions:\n      - type: system_tags_add\n        tags: [needs-review]",
    )
    .await;
    client
        .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
        .json(&json!({"record_id": license["id"], "idempotency_key": "limited"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let repository = AttricatRepository::new(pool.clone(), BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    assert!(!handle_workflow_task_once(&repository).await);
    for id in [first, second] {
        assert!(!product_state(&pool, id).await.1);
    }
    let error: String = sqlx::query_scalar(
        "SELECT last_error_message FROM tasks WHERE kind='workflow_run.v1' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(error.contains("more than 1 records"), "{error}");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workflow_writes_withdraw_changed_publications(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: published_document
name: Published document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: body
    value_type: string
"#,
    )
    .await;
    enabled_workflow(
        &client,
        &base_url,
        r#"format_version: 2
code: retitle_on_body_change
name: Retitle on body change
triggers:
  - event_type: attribute_value.changed.v1
    attributes: [body]
actions:
  - type: attribute_write
    attribute_code: title
    fixed: Reworked"#,
    )
    .await;
    let document = create_record(&client, &base_url, &blueprint).await;
    let id = document["id"].as_str().unwrap();
    client
        .post(format!("{base_url}/records/{id}/values"))
        .json(&json!({"values":[scalar("body", "v1")]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // Publish after the triggering write, so only the workflow's own write
    // can withdraw the publication.
    let channel = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code": "web_channel", "data": {}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let record_id: Uuid = id.parse().unwrap();
    publish_in_channel(&pool, record_id, channel).await;
    assert_eq!(fan_out_latest_event(&pool, id).await.1, 1);
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    assert!(handle_workflow_task_once(&repository).await);
    let title: Option<String> = sqlx::query_scalar(
        "SELECT projections->'preview'->'default'->>'title' FROM records WHERE id = $1",
    )
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(title.as_deref(), Some("Reworked"));
    assert!(
        !is_published(&pool, record_id).await,
        "a workflow write withdraws a changed publication"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn manual_run_of_a_disabled_workflow_explains_it_is_not_enabled(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: disabled_workflow_product
name: Disabled workflow product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: untitled
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let workflow_id = enabled_workflow(
        &client,
        &base_url,
        "format_version: 2\ncode: disabled_manual\nname: Disabled manual\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [never]",
    )
    .await;
    client
        .post(format!("{base_url}/workflows/{workflow_id}/disable"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let refused = client
        .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
        .json(&json!({"record_id": record["id"], "idempotency_key": "disabled"}))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 422);
    let body: Value = refused.json().await.unwrap();
    assert_eq!(body["error"]["code"], "workflow_not_enabled");
    assert_eq!(
        body["error"]["message"],
        "workflow has no enabled revision to run; enable it first"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabling_a_newer_version_lets_a_queued_run_finish(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: queued_item\nname: Queued item\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n",
    )
    .await;
    let definition = |name: &str, tag: &str| {
        format!(
            "format_version: 2\ncode: queued_tagger\nname: {name}\ntriggers:\n  - event_type: record.created.v1\nactions:\n  - type: system_tags_add\n    tags: [{tag}]\n"
        )
    };
    let workflow = enabled_workflow(&client, &base_url, &definition("First", "first")).await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    assert_eq!(fan_out_latest_event(&pool, record_id).await.1, 1);

    client
        .post(format!("{base_url}/workflows/{workflow}/versions"))
        .json(&json!({ "definition": definition("Second", "second") }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    for step in ["publish", "enable"] {
        client
            .post(format!("{base_url}/workflows/{workflow}/versions/2/{step}"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    assert!(handle_workflow_task_once(&repository).await);
    let cancelled_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT cancelled_at FROM workflow_runs WHERE workflow_id = $1")
            .bind(workflow)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(cancelled_at.is_none());
    let tags: Vec<String> = sqlx::query_scalar("SELECT system_tags FROM records WHERE id = $1")
        .bind(Uuid::parse_str(record_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tags, ["first"]);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_can_be_listed_and_summarized_per_workflow(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: filtered_item\nname: Filtered item\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n",
    )
    .await;
    let definition = |code: &str| {
        format!(
            "format_version: 2\ncode: {code}\nname: {code}\ntriggers:\n  - event_type: record.created.v1\nactions:\n  - type: system_tags_add\n    tags: [seen]\n"
        )
    };
    let quiet = enabled_workflow(&client, &base_url, &definition("quiet_flow")).await;
    let busy = enabled_workflow(&client, &base_url, &definition("busy_flow")).await;
    let record = create_record(&client, &base_url, &blueprint).await;
    assert_eq!(
        fan_out_latest_event(&pool, record["id"].as_str().unwrap())
            .await
            .1,
        2
    );
    sqlx::query("UPDATE workflow_runs SET status = 'dead_letter', failed_at = clock_timestamp() WHERE workflow_id = $1")
        .bind(quiet)
        .execute(&pool)
        .await
        .unwrap();

    let listed: Vec<Value> = client
        .get(format!("{base_url}/workflow-runs?workflow_id={quiet}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["workflow_id"], json!(quiet));

    let summaries: Vec<Value> = client
        .get(format!("{base_url}/workflow-runs/summary"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    let of = |id: Uuid| {
        summaries
            .iter()
            .find(|summary| summary["workflow_id"] == json!(id))
            .unwrap()
    };
    assert_eq!(of(quiet)["dead_letters"], 1);
    assert_eq!(of(busy)["dead_letters"], 0);
    assert_eq!(of(busy)["latest_status"], "pending");
    server.abort();
}

/// A revision that waits for a concurrent one takes the next version after
/// it, instead of reusing the version its predecessor took.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_waiting_workflow_revision_takes_the_next_version(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let created: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition":DEFINITION}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    // Hold the only revision locked, as a concurrent revision would, and
    // add version 2 once the request waits on it.
    let mut concurrent = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM workflows WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *concurrent)
        .await
        .unwrap();
    let request = tokio::spawn(
        client
            .post(format!("{base_url}/workflows/{id}/versions"))
            .json(&json!({"definition":DEFINITION.replace("Tag new products", "Tag products")}))
            .send(),
    );
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if waiting > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sqlx::query(
        "INSERT INTO workflows (id, workspace_id, code, name, version, definition, definition_hash, compiled_plan) SELECT id, workspace_id, code, name, 2, definition, 'concurrent', compiled_plan FROM workflows WHERE id = $1 AND version = 1",
    )
    .bind(id)
    .execute(&mut *concurrent)
    .await
    .unwrap();
    concurrent.commit().await.unwrap();
    let revision: Value = request
        .await
        .unwrap()
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(revision["version"], 3);
    server.abort();
}

/// A manual run that waits while another revision is enabled runs that
/// revision instead of reporting the workflow as not enabled.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_manual_run_waiting_for_an_enable_runs_the_enabled_revision(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: switching_item\nname: Switching item\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n",
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let definition = |name: &str| {
        format!(
            "format_version: 2\ncode: switching_manual\nname: {name}\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [ran]"
        )
    };
    let workflow_id = enabled_workflow(&client, &base_url, &definition("First")).await;
    client
        .post(format!("{base_url}/workflows/{workflow_id}/versions"))
        .json(&json!({ "definition": definition("Second") }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/2/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    // Hold the lifecycle as enabling version 2 would, and switch it once the
    // run waits on it.
    let mut concurrent = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM workflow_lifecycles WHERE workflow_id = $1 FOR UPDATE")
        .bind(workflow_id)
        .execute(&mut *concurrent)
        .await
        .unwrap();
    let run = tokio::spawn(
        client
            .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
            .json(&json!({"record_id": record["id"], "idempotency_key": "switching"}))
            .send(),
    );
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if waiting > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sqlx::query("UPDATE workflow_lifecycles SET enabled_version = 2 WHERE workflow_id = $1")
        .bind(workflow_id)
        .execute(&mut *concurrent)
        .await
        .unwrap();
    concurrent.commit().await.unwrap();
    run.await.unwrap().unwrap().error_for_status().unwrap();
    server.abort();
}

/// The scheduler asks once per tick which workspaces have a due cursor, so an
/// idle tick does not grow with the number of workspaces.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_scheduler_finds_workspaces_with_due_workflow_schedules(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: scheduled_target\nname: Scheduled target\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n",
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let definition = format!(
        "format_version: 2\ncode: hourly_retag\nname: Hourly retag\ntriggers:\n  - type: schedule\n    cron: '0 0 * * * *'\n    timezone: UTC\n    target_record_id: '{}'\nactions:\n  - type: system_tags_add\n    tags: [hourly]",
        record["id"].as_str().unwrap()
    );
    let workflow: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let workflow_id = workflow["id"].as_str().unwrap();
    for step in ["publish", "enable"] {
        client
            .post(format!(
                "{base_url}/workflows/{workflow_id}/versions/1/{step}"
            ))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    let system = AttricatRepository::system(pool.clone());
    let workspace: Uuid = support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    // A full pass creates the cursor, at the next hour.
    system
        .for_workspace(workspace)
        .schedule_workflow_runs()
        .await
        .unwrap();
    assert!(
        system
            .workspaces_with_due_workflow_schedules()
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query(
        "UPDATE workflow_schedule_states SET next_run_at = clock_timestamp() - interval '1 second'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        system
            .workspaces_with_due_workflow_schedules()
            .await
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        vec![workspace]
    );
    server.abort();
}

/// Sessions of this test database waiting on a lock.
async fn lock_waiters(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A running action holds its workflow's lifecycle shared: a fan-out for the
/// same workflow goes ahead, while disabling waits for the action and then
/// cancels the run the fan-out queued.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_running_action_lets_fan_out_proceed_and_holds_off_disable(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: locking_item\nname: Locking item\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n",
    )
    .await;
    let workflow_id = enabled_workflow(&client, &base_url, DEFINITION).await;
    let running = create_record(&client, &base_url, &blueprint).await;
    let running_id = running["id"].as_str().unwrap().to_owned();
    assert_eq!(fan_out_latest_event(&pool, &running_id).await.1, 1);

    // Keep the run's action waiting for its record, inside its lifecycle lock.
    let mut record_lock = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM records WHERE id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(&running_id).unwrap())
        .execute(&mut *record_lock)
        .await
        .unwrap();
    let action = tokio::spawn({
        let repository = repository.clone();
        async move { handle_workflow_task_once(&repository).await }
    });
    assert!(
        support::wait_until(|| async { lock_waiters(&pool).await >= 1 }).await,
        "the action never waited for the record lock"
    );

    let queued = create_record(&client, &base_url, &blueprint).await;
    let queued_id = queued["id"].as_str().unwrap().to_owned();
    let fanned_out = tokio::time::timeout(
        Duration::from_secs(10),
        fan_out_latest_event(&pool, &queued_id),
    )
    .await
    .expect("fan-out was blocked by the running action");
    assert_eq!(fanned_out.1, 1);

    let disable = tokio::spawn(
        client
            .post(format!("{base_url}/workflows/{workflow_id}/disable"))
            .send(),
    );
    assert!(
        support::wait_until(|| async { lock_waiters(&pool).await >= 2 }).await,
        "disable never waited for the running action"
    );
    assert!(
        !disable.is_finished(),
        "disable did not wait for the action"
    );
    record_lock.commit().await.unwrap();
    assert!(action.await.unwrap(), "the running action failed");
    disable.await.unwrap().unwrap().error_for_status().unwrap();

    // The running action committed before disable went ahead; disable then
    // cancelled the queued run before any of its actions.
    let runs: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT (r.trigger_event->>'aggregate_id')::uuid, r.status, EXISTS (SELECT 1 FROM workflow_run_actions a WHERE a.run_id = r.id) FROM workflow_runs r WHERE r.workflow_id = $1",
    )
    .bind(workflow_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let run = |id: &str| {
        runs.iter()
            .find(|(record, _, _)| record.to_string() == id)
            .map(|(_, status, acted)| (status.as_str(), *acted))
    };
    assert!(matches!(
        run(&running_id),
        Some(("completed" | "cancelled", true))
    ));
    assert_eq!(run(&queued_id), Some(("cancelled", false)));
    let tags: Vec<String> = sqlx::query_scalar("SELECT system_tags FROM records WHERE id = $1")
        .bind(Uuid::parse_str(&running_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(tags.iter().any(|tag| tag == "new"));
    server.abort();
}

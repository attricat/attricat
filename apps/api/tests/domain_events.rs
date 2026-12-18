use crate::support;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use api::{
    domain_events::{
        BLUEPRINT_CREATED_V1, BLUEPRINT_PUBLISHED_V1, BLUEPRINT_REVISION_CREATED_V1,
        CONTEXT_CREATED_V1, CONTEXT_DELETED_V1, CONTEXT_UPDATED_V1,
    },
    event_dispatcher::{
        DispatcherConfig, EventHandler, EventHandlerCommandContext, EventHandlerRegistry,
    },
    model::CreateAttributeContext,
    repository::AttricatRepository,
};
use async_trait::async_trait;
use support::{StatusCode, Uuid, authenticated_client, start_server};

struct FollowOnContextHandler {
    calls: Arc<AtomicUsize>,
}

struct StalledHandler;

#[async_trait]
impl EventHandler for StalledHandler {
    fn name(&self) -> &'static str {
        "test.stalled"
    }
    fn event_types(&self) -> &'static [&'static str] {
        &[CONTEXT_CREATED_V1]
    }
    async fn handle(
        &self,
        _event: api::domain_events::DomainEvent,
        _context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        std::future::pending().await
    }
}

#[async_trait]
impl EventHandler for FollowOnContextHandler {
    fn name(&self) -> &'static str {
        "test-follow-on-context"
    }

    fn event_types(&self) -> &'static [&'static str] {
        &[CONTEXT_CREATED_V1]
    }

    async fn handle(
        &self,
        event: api::domain_events::DomainEvent,
        context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if event.source_kind == "worker" && event.source_name == self.name() {
            return Ok(());
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        context
            .repository()
            .create_context(CreateAttributeContext {
                code: "dispatcher_follow_on".to_owned(),
                data: support::json!({}),
                parent_id: None,
            })
            .await?;
        Ok(())
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn context_creation_commits_a_typed_outbox_event(pool: sqlx::PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let correlation_id = Uuid::new_v4();
    let response = authenticated_client()
        .post(format!("{base_url}/contexts"))
        .header("x-correlation-id", correlation_id.to_string())
        .json(&support::json!({"code": "evented", "data": {}}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let context = response.json::<support::Value>().await.unwrap();

    let event = sqlx::query_as::<_, (String, String, Uuid, Uuid, String, String, support::Value, support::Value)>(
        "SELECT event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload, metadata FROM domain_events",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(event.0, CONTEXT_CREATED_V1);
    assert_eq!(event.1, "context");
    assert_eq!(event.2.to_string(), context["id"].as_str().unwrap());
    assert_eq!(event.3, correlation_id);
    assert_eq!(event.4, "api");
    assert_eq!(event.5, "attricat_api");
    assert_eq!(event.6["code"], "evented");
    let audit_actor_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT actor_user_id FROM audit_events WHERE actor_user_id IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        event.7["initiating_actor_user_id"],
        audit_actor_id.to_string()
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_events")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn context_updates_and_deletes_emit_lifecycle_events(pool: sqlx::PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let contexts = client
        .get(format!("{base_url}/contexts"))
        .send()
        .await
        .unwrap()
        .json::<Vec<support::Value>>()
        .await
        .unwrap();
    let default_id = contexts
        .iter()
        .find(|context| context["code"] == "default")
        .unwrap()["id"]
        .clone();
    let context = client
        .post(format!("{base_url}/contexts"))
        .json(&support::json!({"code": "lifecycle", "data": {}}))
        .send()
        .await
        .unwrap()
        .json::<support::Value>()
        .await
        .unwrap();
    let id = context["id"].as_str().unwrap();
    client
        .put(format!("{base_url}/contexts/id/{id}"))
        .json(&support::json!({"parent_id": default_id, "data": {"changed": true}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .delete(format!("{base_url}/contexts/id/{id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let event_types =
        sqlx::query_scalar::<_, String>("SELECT event_type FROM domain_events ORDER BY sequence")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        event_types,
        vec![CONTEXT_CREATED_V1, CONTEXT_UPDATED_V1, CONTEXT_DELETED_V1]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn blueprint_lifecycle_emits_versioned_events(pool: sqlx::PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let first = client.post(format!("{base_url}/blueprints"))
        .json(&support::json!({"definition": "format_version: 1\ncode: evented\nname: Evented\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string"}))
        .send().await.unwrap().error_for_status().unwrap().json::<support::Value>().await.unwrap();
    let id = first["blueprint"]["id"].as_str().unwrap();
    client.post(format!("{base_url}/blueprints/{id}/versions"))
        .json(&support::json!({"definition": "format_version: 1\ncode: evented\nname: Evented revision\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string"}))
        .send().await.unwrap().error_for_status().unwrap();
    client
        .post(format!("{base_url}/blueprints/{id}/versions/2/publish"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let event_types =
        sqlx::query_scalar::<_, String>("SELECT event_type FROM domain_events ORDER BY sequence")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        event_types,
        vec![
            BLUEPRINT_CREATED_V1,
            BLUEPRINT_REVISION_CREATED_V1,
            BLUEPRINT_PUBLISHED_V1
        ]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn outbox_insert_failure_rolls_back_the_attricat_mutation(pool: sqlx::PgPool) {
    sqlx::query(
        "ALTER TABLE domain_events ADD CONSTRAINT domain_events_test_reject CHECK (false) NOT VALID",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let response = authenticated_client()
        .post(format!("{base_url}/contexts"))
        .json(&support::json!({"code": "outbox_rollback", "data": {}}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM attribute_contexts WHERE code = 'outbox_rollback'",
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM domain_events")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_events")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn consumer_starts_at_the_current_workspace_watermark(pool: sqlx::PgPool) {
    let repository = api::repository::AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    sqlx::query(
        "INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)",
    )
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();
    let consumer = repository
        .ensure_event_consumer("test.consumer")
        .await
        .unwrap();
    assert_eq!(consumer.watermark, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn registration_waits_for_an_uncommitted_outbox_append(pool: sqlx::PgPool) {
    let workspace_id = Uuid::parse_str("00000000-0000-4000-8000-000000000002").unwrap();
    let mut append = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("workflow-activation-boundary:{workspace_id}"))
        .execute(&mut *append)
        .await
        .unwrap();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1,$2,'context.created.v1','context',$3,$4,'api','attricat_api','{}'::jsonb)")
        .bind(Uuid::new_v4()).bind(workspace_id).bind(Uuid::new_v4()).bind(Uuid::new_v4())
        .execute(&mut *append).await.unwrap();
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let registration = tokio::spawn(async move {
        repository
            .ensure_event_consumer("test.concurrent")
            .await
            .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !registration.is_finished(),
        "registration must wait for the outbox boundary"
    );
    append.commit().await.unwrap();
    assert_eq!(registration.await.unwrap().watermark, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn delivery_claims_are_exclusive_and_completion_is_durable(pool: sqlx::PgPool) {
    use std::time::Duration;

    let repository = api::repository::AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test.dispatcher")
        .await
        .unwrap();
    let event_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)",
    )
    .bind(event_id)
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .execute(&pool)
    .await
    .unwrap();

    let first = repository.clone();
    let second = repository.clone();
    let (left, right) = tokio::join!(
        first.claim_event_delivery(
            "test.dispatcher",
            &[CONTEXT_CREATED_V1],
            "one",
            Duration::from_secs(30)
        ),
        second.claim_event_delivery(
            "test.dispatcher",
            &[CONTEXT_CREATED_V1],
            "two",
            Duration::from_secs(30)
        ),
    );
    let delivery = match (left.unwrap(), right.unwrap()) {
        (Some(delivery), None) | (None, Some(delivery)) => delivery,
        other => panic!("expected exactly one lease, got {other:?}"),
    };
    assert_eq!(delivery.event.id, event_id);
    repository.complete_event_delivery(&delivery).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM event_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        "completed"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn expired_leases_redeliver_the_same_event_and_reject_stale_acknowledgements(
    pool: sqlx::PgPool,
) {
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test.lease_expiry")
        .await
        .unwrap();
    let event_id = Uuid::new_v4();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(event_id).bind(Uuid::new_v4()).bind(Uuid::new_v4()).execute(&pool).await.unwrap();

    let first = repository
        .claim_event_delivery(
            "test.lease_expiry",
            &[CONTEXT_CREATED_V1],
            "crashed-replica",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    sqlx::query(
        "UPDATE event_deliveries SET lease_until = clock_timestamp() - interval '1 second'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let retry = repository
        .claim_event_delivery(
            "test.lease_expiry",
            &[CONTEXT_CREATED_V1],
            "recovery-replica",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(retry.event.id, event_id);
    assert_eq!(
        retry.attempts, 2,
        "an expired lease is at-least-once delivery"
    );
    repository.complete_event_delivery(&first).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM event_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        "leased",
        "a crashed replica cannot acknowledge a later replica's lease"
    );
    repository.complete_event_delivery(&retry).await.unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn deliveries_can_complete_out_of_order_without_losing_the_deferred_event(
    pool: sqlx::PgPool,
) {
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test.reordering")
        .await
        .unwrap();
    for _ in 0..2 {
        sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
            .bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    }
    let deferred = repository
        .claim_event_delivery(
            "test.reordering",
            &[CONTEXT_CREATED_V1],
            "one",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .retry_event_delivery(
            &deferred,
            "temporarily unavailable",
            Duration::from_secs(3600),
            3,
        )
        .await
        .unwrap();
    let later = repository
        .claim_event_delivery(
            "test.reordering",
            &[CONTEXT_CREATED_V1],
            "two",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    assert_ne!(deferred.event.id, later.event.id);
    repository.complete_event_delivery(&later).await.unwrap();
    let mut health = repository.event_delivery_health().await.unwrap();
    health.sort();
    assert_eq!(
        health,
        vec![("completed".to_owned(), 1), ("pending".to_owned(), 1)]
    );
    sqlx::query("UPDATE event_deliveries SET next_attempt_at = clock_timestamp() - interval '1 second' WHERE event_id = $1")
        .bind(deferred.event.id).execute(&pool).await.unwrap();
    let recovered = repository
        .claim_event_delivery(
            "test.reordering",
            &[CONTEXT_CREATED_V1],
            "three",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(recovered.event.id, deferred.event.id);
    repository
        .complete_event_delivery(&recovered)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn dispatcher_preserves_causal_lineage_and_suppresses_its_own_follow_on_event(
    pool: sqlx::PgPool,
) {
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test-follow-on-context")
        .await
        .unwrap();
    let event_id = Uuid::new_v4();
    let correlation_id = Uuid::new_v4();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(event_id).bind(Uuid::new_v4()).bind(correlation_id).execute(&pool).await.unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let registry = EventHandlerRegistry::new(vec![Arc::new(FollowOnContextHandler {
        calls: calls.clone(),
    })])
    .unwrap();
    let (shutdown, receiver) = tokio::sync::watch::channel(());
    let handles = api::event_dispatcher::start(
        repository,
        registry,
        DispatcherConfig::new(
            Duration::from_secs(2),
            Duration::from_millis(5),
            Duration::from_millis(20),
            3,
            Duration::from_millis(5),
        )
        .unwrap(),
        receiver,
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if calls.load(Ordering::SeqCst) == 1
                && sqlx::query_scalar::<_, i64>("SELECT count(*) FROM domain_events WHERE source_kind = 'worker' AND source_name = 'test-follow-on-context'")
                    .fetch_one(&pool).await.unwrap() == 1
                && sqlx::query_scalar::<_, String>("SELECT status FROM event_deliveries WHERE consumer_id = (SELECT id FROM event_consumers WHERE name = 'test-follow-on-context') AND event_id = $1")
                    .bind(event_id).fetch_one(&pool).await.unwrap() == "completed"
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    shutdown.send(()).unwrap();
    for handle in handles {
        handle.await.unwrap();
    }

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let follow_on: (Uuid, Uuid, String, String) = sqlx::query_as("SELECT correlation_id, causation_id, source_kind, source_name FROM domain_events WHERE source_kind = 'worker'")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(follow_on.0, correlation_id);
    assert_eq!(follow_on.1, event_id);
    assert_eq!(follow_on.2, "worker");
    assert_eq!(follow_on.3, "test-follow-on-context");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn stalled_handler_is_timed_out_and_delivery_is_retried(pool: sqlx::PgPool) {
    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test.stalled")
        .await
        .unwrap();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    let registry = EventHandlerRegistry::new(vec![Arc::new(StalledHandler)]).unwrap();
    let (shutdown, receiver) = tokio::sync::watch::channel(());
    let handles = api::event_dispatcher::start(
        repository,
        registry,
        DispatcherConfig::new(
            Duration::from_millis(200),
            Duration::from_millis(5),
            Duration::from_millis(20),
            1,
            Duration::from_millis(5),
        )
        .unwrap(),
        receiver,
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM event_deliveries WHERE consumer_id = (SELECT id FROM event_consumers WHERE name = 'test.stalled')"
            ).fetch_optional(&pool).await.unwrap();
            if status.as_deref() == Some("dead_letter") { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    shutdown.send(()).unwrap();
    for handle in handles {
        handle.await.unwrap();
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn failed_deliveries_wait_until_due_then_dead_letter(pool: sqlx::PgPool) {
    use std::time::Duration;

    let repository = api::repository::AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    repository
        .ensure_event_consumer("test.retry")
        .await
        .unwrap();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    let first = repository
        .claim_event_delivery(
            "test.retry",
            &[CONTEXT_CREATED_V1],
            "one",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .retry_event_delivery(&first, "first failure", Duration::from_secs(3600), 2)
        .await
        .unwrap();
    assert!(
        repository
            .claim_event_delivery(
                "test.retry",
                &[CONTEXT_CREATED_V1],
                "two",
                Duration::from_secs(30)
            )
            .await
            .unwrap()
            .is_none()
    );
    sqlx::query(
        "UPDATE event_deliveries SET next_attempt_at = clock_timestamp() - interval '1 second'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let second = repository
        .claim_event_delivery(
            "test.retry",
            &[CONTEXT_CREATED_V1],
            "two",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .retry_event_delivery(&second, "second failure", Duration::from_secs(1), 2)
        .await
        .unwrap();
    let row: (String, i32, String) =
        sqlx::query_as("SELECT status, attempts, last_error FROM event_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        row,
        ("dead_letter".to_owned(), 2, "second failure".to_owned())
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn dead_letter_can_be_replayed_without_changing_event(pool: sqlx::PgPool) {
    let repository = api::repository::AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let consumer = repository
        .ensure_event_consumer("test.replay")
        .await
        .unwrap();
    let event_id = Uuid::new_v4();
    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, '00000000-0000-4000-8000-000000000002', 'context.created.v1', 'context', $2, $3, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(event_id).bind(Uuid::new_v4()).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO event_deliveries (consumer_id, event_id, status, attempts, last_error, failed_at) VALUES ($1, $2, 'dead_letter', 5, 'boom', clock_timestamp())").bind(consumer.id).bind(event_id).execute(&pool).await.unwrap();
    assert_eq!(
        repository
            .list_failed_event_deliveries()
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        repository
            .replay_event_delivery(consumer.id, event_id)
            .await
            .unwrap()
    );
    let row: (String, i32, String) = sqlx::query_as("SELECT d.status, d.attempts, e.event_type FROM event_deliveries d JOIN domain_events e ON e.id = d.event_id WHERE d.consumer_id = $1 AND d.event_id = $2").bind(consumer.id).bind(event_id).fetch_one(&pool).await.unwrap();
    assert_eq!(
        row,
        ("pending".to_owned(), 5, "context.created.v1".to_owned())
    );
}

/// Background loops ask once per pass which workspaces have work, so idle
/// workspaces cost nothing: only a workspace with an event after the
/// consumer's watermark, or a delivery the consumer can claim now, is named.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn only_workspaces_with_event_work_are_polled(pool: sqlx::PgPool) {
    const CONSUMER: &str = "test.busy_workspaces";
    let system = AttricatRepository::system(pool.clone());
    let busy: Uuid = support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let idle = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'idle-events', 'Idle', 'idle-events.example')")
        .bind(idle)
        .execute(&pool)
        .await
        .unwrap();
    system.initialize_workspace(idle).await.unwrap();
    for workspace in [busy, idle] {
        system
            .for_workspace(workspace)
            .ensure_event_consumer(CONSUMER)
            .await
            .unwrap();
    }
    assert!(
        system
            .workspaces_with_unread_events(CONSUMER)
            .await
            .unwrap()
            .is_empty()
    );

    sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, $2, 'context.created.v1', 'context', $3, $4, 'api', 'attricat_api', '{}'::jsonb)")
        .bind(Uuid::new_v4())
        .bind(busy)
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&pool)
        .await
        .unwrap();
    let unread = system
        .workspaces_with_unread_events(CONSUMER)
        .await
        .unwrap();
    assert_eq!(unread.into_iter().collect::<Vec<_>>(), vec![busy]);

    // Claiming moves the watermark; the leased delivery is not claimable
    // until its lease runs out.
    let repository = system.for_workspace(busy);
    let delivery = repository
        .claim_event_delivery(
            CONSUMER,
            &[CONTEXT_CREATED_V1],
            "owner",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        system
            .workspaces_with_unread_events(CONSUMER)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        system
            .workspaces_with_claimable_deliveries(CONSUMER)
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query(
        "UPDATE event_deliveries SET lease_until = clock_timestamp() - interval '1 second'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let claimable = system
        .workspaces_with_claimable_deliveries(CONSUMER)
        .await
        .unwrap();
    assert_eq!(claimable.into_iter().collect::<Vec<_>>(), vec![busy]);
    let retry = repository
        .claim_event_delivery(
            CONSUMER,
            &[CONTEXT_CREATED_V1],
            "recovery",
            Duration::from_secs(30),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retry.event.id, delivery.event.id);
    repository.complete_event_delivery(&retry).await.unwrap();
    assert!(
        system
            .workspaces_with_claimable_deliveries(CONSUMER)
            .await
            .unwrap()
            .is_empty()
    );
    // Another consumer of the same workspace has its own watermark.
    system
        .for_workspace(busy)
        .ensure_event_consumer("test.other_consumer")
        .await
        .unwrap();
    assert!(
        system
            .workspaces_with_unread_events("test.other_consumer")
            .await
            .unwrap()
            .is_empty()
    );
}

/// Records which workspace each delivery came from, taking a while for each.
struct SlowRecordingHandler {
    handled: Arc<std::sync::Mutex<Vec<Uuid>>>,
}

#[async_trait]
impl EventHandler for SlowRecordingHandler {
    fn name(&self) -> &'static str {
        "test.slow_recording"
    }
    fn event_types(&self) -> &'static [&'static str] {
        &[CONTEXT_CREATED_V1]
    }
    async fn handle(
        &self,
        event: api::domain_events::DomainEvent,
        _context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        tokio::time::sleep(SLOW_DELIVERY).await;
        self.handled.lock().unwrap().push(event.workspace_id);
        Ok(())
    }
}

const SLOW_DELIVERY: Duration = Duration::from_millis(40);

/// A workspace with a backlog of slow deliveries yields to the next
/// workspace after a time slice instead of after a full batch, so one busy
/// workspace does not delay every other workspace's events by seconds.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_workspace_backlog_yields_to_other_workspaces(pool: sqlx::PgPool) {
    const BACKLOG: usize = 40;
    let system = AttricatRepository::system(pool.clone());
    let first: Uuid = support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let second = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'second-backlog', 'Second', 'second-backlog.example')")
        .bind(second)
        .execute(&pool)
        .await
        .unwrap();
    system.initialize_workspace(second).await.unwrap();
    for workspace in [first, second] {
        system
            .for_workspace(workspace)
            .ensure_event_consumer("test.slow_recording")
            .await
            .unwrap();
        for _ in 0..BACKLOG {
            sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, $2, 'context.created.v1', 'context', $3, $4, 'api', 'attricat_api', '{}'::jsonb)")
                .bind(Uuid::new_v4())
                .bind(workspace)
                .bind(Uuid::new_v4())
                .bind(Uuid::new_v4())
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    let handled = Arc::new(std::sync::Mutex::new(Vec::new()));
    let registry = EventHandlerRegistry::new(vec![Arc::new(SlowRecordingHandler {
        handled: handled.clone(),
    })])
    .unwrap();
    let (shutdown, receiver) = tokio::sync::watch::channel(());
    let handles = api::event_dispatcher::start(
        system,
        registry,
        DispatcherConfig::new(
            Duration::from_secs(30),
            Duration::from_millis(5),
            Duration::from_millis(20),
            3,
            Duration::from_millis(5),
        )
        .unwrap(),
        receiver,
    );
    tokio::time::timeout(Duration::from_secs(30), async {
        while handled.lock().unwrap().len() < 2 * BACKLOG {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    shutdown.send(()).unwrap();
    for handle in handles {
        handle.await.unwrap();
    }

    let handled = handled.lock().unwrap();
    let visited_first = handled[0];
    let before_switch = handled
        .iter()
        .take_while(|workspace| **workspace == visited_first)
        .count();
    // A 250 ms slice fits about six 40 ms deliveries; a whole batch would be
    // every one of the backlog.
    assert!(
        before_switch <= 10,
        "{before_switch} deliveries before switching"
    );
}

/// Inserts `count` `context.created.v1` events into `workspace_id`.
async fn insert_context_events(pool: &sqlx::PgPool, workspace_id: Uuid, count: usize) {
    for _ in 0..count {
        sqlx::query("INSERT INTO domain_events (id, workspace_id, event_type, aggregate_kind, aggregate_id, correlation_id, source_kind, source_name, payload) VALUES ($1, $2, 'context.created.v1', 'context', $3, $4, 'api', 'attricat_api', '{}'::jsonb)")
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(Uuid::new_v4())
            .bind(Uuid::new_v4())
            .execute(pool)
            .await
            .unwrap();
    }
}

/// Creates and initializes another workspace.
async fn another_workspace(pool: &sqlx::PgPool, slug: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, $2, $2, $3)",
    )
    .bind(id)
    .bind(slug)
    .bind(format!("{slug}.example"))
    .execute(pool)
    .await
    .unwrap();
    AttricatRepository::system(pool.clone())
        .initialize_workspace(id)
        .await
        .unwrap();
    id
}

/// A batch claim leases deliveries no other claimer gets; completing a batch
/// acknowledges only the leases it still owns, and releasing unhandled ones
/// makes them claimable again without spending an attempt.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn batch_claims_are_exclusive_and_released_claims_keep_their_attempts(pool: sqlx::PgPool) {
    const CONSUMER: &str = "test.batch";
    let workspace_id: Uuid = support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let repository = AttricatRepository::new(pool.clone(), workspace_id);
    repository.ensure_event_consumer(CONSUMER).await.unwrap();
    insert_context_events(&pool, workspace_id, 5).await;
    let lease = Duration::from_secs(30);

    let first = repository
        .claim_event_deliveries(CONSUMER, &[CONTEXT_CREATED_V1], "one", lease, 3)
        .await
        .unwrap();
    let second = repository
        .claim_event_deliveries(CONSUMER, &[CONTEXT_CREATED_V1], "two", lease, 10)
        .await
        .unwrap();
    assert_eq!((first.len(), second.len()), (3, 2));
    let mut events: Vec<Uuid> = first.iter().chain(&second).map(|d| d.event.id).collect();
    events.sort();
    events.dedup();
    assert_eq!(events.len(), 5, "no event is leased twice");
    assert!(first.iter().chain(&second).all(|d| d.attempts == 1));

    // Neither owner can acknowledge or release the other's leases.
    repository.complete_event_deliveries(&first).await.unwrap();
    repository.release_event_deliveries(&second).await.unwrap();
    let counts: Vec<(String, i32, i64)> = sqlx::query_as(
        "SELECT status, attempts, count(*) FROM event_deliveries GROUP BY 1, 2 ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        counts,
        vec![("completed".to_owned(), 1, 3), ("pending".to_owned(), 0, 2)]
    );
    // A stale acknowledgement of a released delivery changes nothing.
    repository.complete_event_deliveries(&second).await.unwrap();
    let again = repository
        .claim_event_deliveries(CONSUMER, &[CONTEXT_CREATED_V1], "three", lease, 10)
        .await
        .unwrap();
    assert_eq!(again.len(), 2);
    assert!(again.iter().all(|d| d.attempts == 1));
    // Nothing is left to claim, and an idle claim moves no watermark.
    let watermark = |pool: sqlx::PgPool| async move {
        sqlx::query_as::<_, (i64, chrono::DateTime<chrono::Utc>)>(
            "SELECT watermark, updated_at FROM event_consumers WHERE name = $1",
        )
        .bind(CONSUMER)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = watermark(pool.clone()).await;
    assert!(
        repository
            .claim_event_deliveries(CONSUMER, &[CONTEXT_CREATED_V1], "four", lease, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(watermark(pool.clone()).await, before);
}

/// Tracks deliveries in flight overall and per workspace.
struct ConcurrencyHandler {
    name: &'static str,
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
    per_workspace: std::sync::Mutex<std::collections::HashMap<Uuid, usize>>,
    max_per_workspace: AtomicUsize,
    handled: AtomicUsize,
}

impl ConcurrencyHandler {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
            per_workspace: Default::default(),
            max_per_workspace: AtomicUsize::new(0),
            handled: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl EventHandler for ConcurrencyHandler {
    fn name(&self) -> &'static str {
        self.name
    }
    fn event_types(&self) -> &'static [&'static str] {
        &[CONTEXT_CREATED_V1]
    }
    async fn handle(
        &self,
        event: api::domain_events::DomainEvent,
        _context: EventHandlerCommandContext,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        let in_workspace = {
            let mut map = self.per_workspace.lock().unwrap();
            let count = map.entry(event.workspace_id).or_default();
            *count += 1;
            *count
        };
        self.max_per_workspace
            .fetch_max(in_workspace, Ordering::SeqCst);
        tokio::time::sleep(SLOW_DELIVERY).await;
        *self
            .per_workspace
            .lock()
            .unwrap()
            .get_mut(&event.workspace_id)
            .unwrap() -= 1;
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.handled.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Runs `handler` over four workspaces with a backlog each, at the given
/// workspace concurrency, until every delivery is completed.
async fn dispatch_four_workspaces(
    pool: &sqlx::PgPool,
    handler: Arc<ConcurrencyHandler>,
    concurrency: usize,
) {
    const PER_WORKSPACE: usize = 6;
    let mut workspaces = vec![support::BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap()];
    for index in 0..3 {
        workspaces.push(
            another_workspace(pool, &format!("{}-{index}", handler.name.replace('.', "-"))).await,
        );
    }
    let system = AttricatRepository::system(pool.clone());
    for &workspace in &workspaces {
        system
            .for_workspace(workspace)
            .ensure_event_consumer(handler.name)
            .await
            .unwrap();
        insert_context_events(pool, workspace, PER_WORKSPACE).await;
    }
    let registry = EventHandlerRegistry::new(vec![handler.clone()]).unwrap();
    let (shutdown, receiver) = tokio::sync::watch::channel(());
    let handles = api::event_dispatcher::start(
        system,
        registry,
        DispatcherConfig::new(
            Duration::from_secs(30),
            Duration::from_millis(5),
            Duration::from_millis(20),
            3,
            Duration::from_millis(5),
        )
        .unwrap()
        .with_throughput(concurrency, 4)
        .unwrap(),
        receiver,
    );
    let total = workspaces.len() * PER_WORKSPACE;
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let completed: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id WHERE c.name = $1 AND d.status = 'completed'",
            )
            .bind(handler.name)
            .fetch_one(pool)
            .await
            .unwrap();
            if completed as usize == total {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    shutdown.send(()).unwrap();
    for handle in handles {
        handle.await.unwrap();
    }
    assert_eq!(handler.handled.load(Ordering::SeqCst), total);
}

/// Several workspaces are delivered at once, up to the configured
/// concurrency, while each workspace's deliveries stay one at a time.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspaces_are_dispatched_concurrently_and_each_one_serially(pool: sqlx::PgPool) {
    let handler = Arc::new(ConcurrencyHandler::new("test.concurrent"));
    dispatch_four_workspaces(&pool, handler.clone(), 4).await;
    assert!(
        handler.max_in_flight.load(Ordering::SeqCst) > 1,
        "workspaces were dispatched one at a time"
    );
    assert_eq!(handler.max_per_workspace.load(Ordering::SeqCst), 1);
}

/// A workspace concurrency of one delivers a single event at a time.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspace_concurrency_bounds_deliveries_in_flight(pool: sqlx::PgPool) {
    let handler = Arc::new(ConcurrencyHandler::new("test.sequential"));
    dispatch_four_workspaces(&pool, handler.clone(), 1).await;
    assert_eq!(handler.max_in_flight.load(Ordering::SeqCst), 1);
}

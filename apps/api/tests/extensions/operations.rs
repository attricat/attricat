//! Operation runs, HTTP routes, schedules, connectors and dead-lettered tasks.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_runs_keep_a_batch_key_across_crash_reclaim_and_fence_stale_checkpoints(
    pool: sqlx::PgPool,
) {
    use api::repository::StartExtensionOperation;
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.operations"))
        .await
        .unwrap();
    repository
        .enable_extension("acme.operations")
        .await
        .unwrap();
    let request = StartExtensionOperation {
        extension_id: "acme.operations".into(),
        expected_release_id: repository
            .installed_extension("acme.operations")
            .await
            .unwrap()
            .installed_release_id,
        operation_id: "import".into(),
        input: json!({}),
        source_reference: json!({"token": "hidden"}),
        destination_reference: json!({}),
        idempotency_key: "same-request".into(),
        schedule_id: None,

        configuration_snapshot: None,
    };
    let run_id = repository
        .start_extension_operation(request.clone())
        .await
        .unwrap();
    assert_eq!(
        run_id,
        repository.start_extension_operation(request).await.unwrap()
    );
    let (page, has_more) = repository
        .extension_operation_runs_page(Some("acme.operations"), None, 1, 0)
        .await
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, run_id);
    assert!(!has_more);
    assert!(
        repository
            .extension_operation_run(run_id)
            .await
            .unwrap()
            .is_some()
    );
    let (_, server) = support::start_server(pool.clone()).await;
    let owner = support::BOOTSTRAP_OWNER_ID.parse().unwrap();
    let diagnostics = execute_read(
        &repository,
        owner,
        workspace,
        "list_extension_operation_runs",
        json!({"extension_id":"acme.operations","limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(diagnostics["items"][0]["id"], run_id.to_string());
    assert!(!diagnostics.to_string().contains("hidden"));
    assert!(diagnostics["items"][0].get("checkpoint").is_none());
    let run = execute_read(
        &repository,
        owner,
        workspace,
        "get_extension_operation_run",
        json!({"run_id":run_id}),
    )
    .await
    .unwrap();
    assert_eq!(run["id"], run_id.to_string());
    server.abort();

    let first = repository
        .claim_task_for_kinds(
            "first",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let first_run = repository
        .begin_extension_operation_task(&first)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first_run.batch_key, format!("{run_id}:0"));
    // Simulate a process crash before its checkpoint transaction. Reclaiming
    // must reissue the same batch key so a prior domain commit is safe.
    sqlx::query("UPDATE tasks SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(first.id)
        .execute(&pool)
        .await
        .unwrap();
    let second = repository
        .claim_task_for_kinds(
            "second",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let second_run = repository
        .begin_extension_operation_task(&second)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second_run.batch_key, first_run.batch_key);
    repository
        .checkpoint_extension_operation_task(
            &second,
            &second_run,
            // `{}` is a valid durable extension checkpoint. Lifecycle state
            // must be explicit rather than inferring that this is unstarted.
            json!({}),
            json!({"written": 1}),
            false,
        )
        .await
        .unwrap();
    assert!(
        repository
            .checkpoint_extension_operation_task(
                &first,
                &first_run,
                json!({"cursor": 99}),
                json!({}),
                false
            )
            .await
            .is_err()
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT lifecycle_started FROM extension_operation_runs WHERE id=$1"
        )
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    );

    // A cancellation which races a normal checkpoint cannot make the run
    // terminal until the worker has durably recorded the WIT cancel callback.
    // The first checkpoint returns it to pending rather than silently marking
    // it cancelled; the next lease records delivery before terminalizing it.
    repository
        .reschedule_task_at(
            second.id,
            &second.lease_owner,
            second.lease_token,
            // Keep the immediate-reclaim assertion independent of small host
            // and database-container clock skew.
            chrono::Utc::now() - chrono::Duration::seconds(1),
        )
        .await
        .unwrap();
    sqlx::query("UPDATE extension_operation_runs SET cancellation_requested=true WHERE id=$1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();
    let third = repository
        .claim_task_for_kinds(
            "third",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let third_run = repository
        .begin_extension_operation_task(&third)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !repository
            .checkpoint_extension_operation_task(&third, &third_run, json!({}), json!({}), true)
            .await
            .unwrap()
    );
    repository
        .reschedule_task_at(
            third.id,
            &third.lease_owner,
            third.lease_token,
            chrono::Utc::now() - chrono::Duration::seconds(1),
        )
        .await
        .unwrap();
    let fourth = repository
        .claim_task_for_kinds(
            "fourth",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let fourth_run = repository
        .begin_extension_operation_task(&fourth)
        .await
        .unwrap()
        .unwrap();
    repository
        .mark_extension_operation_cancellation_delivered(&fourth)
        .await
        .unwrap();
    assert!(
        repository
            .checkpoint_extension_operation_task(&fourth, &fourth_run, json!({}), json!({}), true)
            .await
            .unwrap()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM extension_operation_runs WHERE id=$1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        "cancelled"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_http_routes_start_list_and_cancel_without_exposing_input(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.operation-http"))
        .await
        .unwrap();
    repository
        .enable_extension("acme.operation-http")
        .await
        .unwrap();

    let (base, server) =
        start_server_with_object_store(pool, Arc::new(FakeObjectStore::available())).await;
    let response = authenticated_client()
        .post(format!("{base}/extensions/acme.operation-http/operations"))
        .json(&json!({
            "operation_id": "import",
            "input": {"safe": "value", "token": "not-returned"},
            "source_reference": {"token": "redacted"},
            "destination_reference": {},
            "idempotency_key": "operation-http-1"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::ACCEPTED);
    let id = response.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = authenticated_client()
        .get(format!("{base}/extension-operation-runs"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let runs = response.json::<Value>().await.unwrap();
    assert_eq!(runs["items"][0]["id"].as_str(), Some(id.as_str()));
    assert!(runs["items"][0].get("input").is_none());
    assert!(runs["items"][0].get("checkpoint").is_none());

    let response = authenticated_client()
        .post(format!("{base}/extension-operation-runs/{id}/cancel"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::NO_CONTENT);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_schedules_are_workspace_scoped_and_occurrences_deduplicated(pool: sqlx::PgPool) {
    use api::repository::CreateExtensionOperationSchedule;
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let system = AttricatRepository::system(pool.clone());
    let repository = system.for_workspace(workspace);
    // The coordinator's sweep skips workspaces without operation state.
    assert!(
        system
            .workspaces_with_extension_operations()
            .await
            .unwrap()
            .is_empty()
    );
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &operation_release_archive("acme.schedule"))
        .await
        .unwrap();
    repository.enable_extension("acme.schedule").await.unwrap();
    let release = repository
        .installed_extension("acme.schedule")
        .await
        .unwrap()
        .installed_release_id;
    let schedule = repository
        .create_extension_operation_schedule(CreateExtensionOperationSchedule {
            extension_id: "acme.schedule".into(),
            release_id: release,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            interval_seconds: 60,
        })
        .await
        .unwrap();
    assert!(schedule.enabled);
    assert_eq!(
        system
            .workspaces_with_extension_operations()
            .await
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        vec![workspace]
    );
    let (base, server) = start_server_with_object_store(pool.clone(), store).await;
    let response = authenticated_client()
        .get(format!("{base}/extension-operation-schedules"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["items"][0]["id"], schedule.id.to_string());
    assert!(body["items"][0].get("input").is_none());
    let created = authenticated_client()
        .post(format!(
            "{base}/extensions/acme.schedule/operation-schedules"
        ))
        .json(&json!({"operation_id":"import","input":{},"interval_seconds":120}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), reqwest::StatusCode::CREATED);
    let second_id: Uuid = created.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let disabled = authenticated_client()
        .patch(format!("{base}/extension-operation-schedules/{second_id}"))
        .json(&json!({"enabled":false,"interval_seconds":120}))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), reqwest::StatusCode::OK);
    assert_eq!(disabled.json::<Value>().await.unwrap()["enabled"], false);
    assert!(
        reqwest::Client::new()
            .get(format!("{base}/extension-operation-schedules"))
            .send()
            .await
            .unwrap()
            .status()
            .is_client_error()
    );
    server.abort();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    let (first, second) = tokio::join!(
        repository.produce_due_extension_operation_schedules(),
        repository.produce_due_extension_operation_schedules()
    );
    assert_eq!(first.unwrap() + second.unwrap(), 1);
    let occurrences: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(occurrences, 1);
    // Overlap is skipped, never queued as a second task.
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    assert_eq!(
        repository
            .produce_due_extension_operation_schedules()
            .await
            .unwrap(),
        1
    );
    let occurrences: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(occurrences, 1);
    let foreign_id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,slug,name,login_identifier) VALUES($1,$2,'Foreign',$3)")
        .bind(foreign_id)
        .bind(format!("foreign-{}", &foreign_id.simple().to_string()[..8]))
        .bind(format!(
            "foreign-{}.local",
            &foreign_id.simple().to_string()[..8]
        ))
        .execute(&pool)
        .await
        .unwrap();
    let foreign = AttricatRepository::system(pool.clone()).for_workspace(foreign_id);
    assert!(
        foreign
            .list_extension_operation_schedules()
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        foreign
            .update_extension_operation_schedule(schedule.id, false, 60)
            .await
            .unwrap()
            .is_none()
    );
    repository
        .update_extension_operation_schedule(schedule.id, false, 60)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    assert_eq!(
        repository
            .produce_due_extension_operation_schedules()
            .await
            .unwrap(),
        0
    );
    let run: Uuid =
        sqlx::query_scalar("SELECT id FROM extension_operation_runs WHERE schedule_id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(repository.cancel_extension_operation(run).await.unwrap());
    repository
        .update_extension_operation_schedule(schedule.id, true, 60)
        .await
        .unwrap();
    // A shorter interval applies to the run being waited for, and neither a
    // longer one nor the same one postpones it.
    let update = async |interval_seconds| {
        repository
            .update_extension_operation_schedule(schedule.id, true, interval_seconds)
            .await
            .unwrap()
            .unwrap()
            .next_at
    };
    let next_at = update(60).await;
    assert_eq!(update(30 * 24 * 60 * 60).await, next_at);
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()+interval '30 days' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    let shortened = update(60).await;
    assert!(
        shortened <= chrono::Utc::now() + chrono::Duration::minutes(2),
        "still due at {shortened}"
    );
    repository.disable_extension("acme.schedule").await.unwrap();
    sqlx::query("UPDATE extension_operation_schedules SET next_at=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(schedule.id).execute(&pool).await.unwrap();
    repository
        .produce_due_extension_operation_schedules()
        .await
        .unwrap();
    let paused: Option<String> =
        sqlx::query_scalar("SELECT paused_reason FROM extension_operation_schedules WHERE id=$1")
            .bind(schedule.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(paused.as_deref(), Some("release_or_source_unavailable"));
}

/// One row more than the packaged connector imports in a batch.
const CONNECTOR_IMPORT_ROWS: i64 = 41;

/// Packaged component integration, enabled by pointing at the sibling archive.
/// This exercises the actual WIT linker, snapshot page, staging, worker and S3
/// abstraction rather than a mock component implementation.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_csv_connector_exports_through_the_real_host(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let Ok(path) = std::env::var("ATTRICAT_CONNECTOR_CSV_ARCHIVE") else {
        return;
    };
    let archive = std::fs::read(path).unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let context = repository
        .get_context_by_code("default")
        .await
        .unwrap()
        .unwrap();
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &archive)
        .await
        .unwrap();
    for &capability in attricat_repository::default_extensions::CSV_EXTENSION.permissions {
        repository
            .grant_extension("attricat-connector-csv", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("attricat-connector-csv")
        .await
        .unwrap();
    let release = repository
        .installed_extension("attricat-connector-csv")
        .await
        .unwrap()
        .installed_release_id;
    let profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"columns":[{"header":"ID","attribute":"external_id","kind":"string"}]});
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "export".into(),
            input: json!({"profile": profile}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "csv-export".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "csv-integration",
            Duration::from_secs(60),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let runtime = ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
    ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task.clone())
        .await
        .unwrap();
    // As the worker does; retention keeps a run whose task is unfinished.
    repository
        .complete_task(task.id, &task.lease_owner, task.lease_token)
        .await
        .unwrap();
    let status: String =
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    let debug: (String, Option<String>, i32) = sqlx::query_as(
        "SELECT status,last_error_message,batch_number FROM extension_operation_runs WHERE id=$1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, "completed", "{debug:?}");
    let (artifact_id, key): (Uuid,String) = sqlx::query_as("SELECT id,object_key FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output' AND state='completed'")
        .bind(run).fetch_one(&pool).await.unwrap();
    repository
        .completed_extension_operation_artifact(run, artifact_id)
        .await
        .unwrap();
    assert_eq!(store.get(&key).await.unwrap().bytes.as_ref(), b"ID\n");
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let outputs: Value = authenticated_client()
        .get(format!("{base}/extension-operation-runs/{run}/artifacts"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(outputs["items"][0]["id"], artifact_id.to_string());
    assert!(outputs["items"][0].get("object_key").is_none());
    server.abort();

    // A real packaged import spans two worker leases, reopens the durable
    // input, and commits two independently deduplicated Attricat upsert batches.
    use api::{storage::StoredObject, task_worker::TaskOutcome};
    use sha2::{Digest, Sha256};
    let csv = format!(
        "ID,Title\n{}",
        (1..=CONNECTOR_IMPORT_ROWS)
            .map(|n| format!("SKU-{n},Name {n}\n"))
            .collect::<String>()
    );
    let file_id = Uuid::new_v4();
    let input_key = format!("files/{file_id}");
    store
        .put(
            &input_key,
            StoredObject {
                bytes: csv.as_bytes().to_vec().into(),
                content_type: Some("text/csv".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'input.csv','input.csv','text/csv',$3,$4,$5,'ready')")
        .bind(file_id).bind(Uuid::from_u128(0x00000000000040008000000000000002))
        .bind(csv.len() as i64).bind(hex::encode(Sha256::digest(csv.as_bytes()))).bind(&input_key)
        .execute(&pool).await.unwrap();
    let import_profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"business_key":"external_id","columns":[{"header":"ID","attribute":"external_id","kind":"string"},{"header":"Title","attribute":"title","kind":"string"}]});
    let import_run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "import".into(),
            input: json!({"profile":import_profile}),
            source_reference: json!({"input_file_id":file_id}),
            destination_reference: json!({}),
            idempotency_key: "csv-import".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    for batch in 0..2 {
        let task = repository
            .claim_task_for_kinds(
                "csv-restart",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, import_run);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        let result = ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task.clone())
            .await
            .unwrap();
        if batch == 0 {
            assert!(matches!(result, TaskOutcome::Reschedule { .. }));
            repository
                .reschedule_task_at(
                    task.id,
                    &task.lease_owner,
                    task.lease_token,
                    // The database clock may trail the host's; back-date so the
                    // immediate reclaim below sees the task as available.
                    chrono::Utc::now() - chrono::Duration::seconds(1),
                )
                .await
                .unwrap();
        }
    }
    let (status, batches): (String, i32) =
        sqlx::query_as("SELECT status,batch_number FROM extension_operation_runs WHERE id=$1")
            .bind(import_run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(batches, 2);
    let created: i64 = sqlx::query_scalar("SELECT count(*) FROM records WHERE workspace_id=$1 AND blueprint_id=$2 AND deleted_at IS NULL")
        .bind(Uuid::from_u128(0x00000000000040008000000000000002)).bind(blueprint.blueprint.id).fetch_one(&pool).await.unwrap();
    assert_eq!(created, CONNECTOR_IMPORT_ROWS);
    let second_profile = json!({"version":1,"blueprint_id":blueprint.blueprint.id.to_string(),"blueprint_version":blueprint.blueprint.version,"context_id":context.id.to_string(),"columns":[{"header":"ID","attribute":"external_id","kind":"string"}]});
    let paged_export = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "attricat-connector-csv".into(),
            expected_release_id: release,
            operation_id: "export".into(),
            input: json!({"profile":second_profile}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "csv-export-after-import".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let last_sku = format!("SKU-{CONNECTOR_IMPORT_ROWS}");
    for batch in 0.. {
        let task = repository
            .claim_task_for_kinds(
                "csv-export-restart",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, paged_export);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        let result = ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task.clone())
            .await
            .unwrap();
        if matches!(result, TaskOutcome::Complete) {
            break;
        }
        if batch == 0 {
            // The next page must read values as of the first page's cursor,
            // even if a Attricat write lands between worker leases.
            let key_attribute = blueprint
                .attributes
                .iter()
                .find(|a| a.code == "external_id")
                .unwrap()
                .id;
            let last = repository
                .extension_attricat_lookup(
                    blueprint.blueprint.id,
                    blueprint.blueprint.version,
                    key_attribute,
                    &last_sku,
                )
                .await
                .unwrap()
                .unwrap();
            repository
                .append_values(
                    last.id,
                    api::model::AppendAttributeValues {
                        expected_updated_at: None,
                        values: vec![NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("external_id".into()),
                            context_id: Some(context.id),
                            value: json!(format!("{last_sku}-CHANGED")),
                        }],
                    },
                )
                .await
                .unwrap();
        }
        repository
            .reschedule_task_at(
                task.id,
                &task.lease_owner,
                task.lease_token,
                // The database clock may trail the host's; back-date so the
                // immediate reclaim below sees the task as available.
                chrono::Utc::now() - chrono::Duration::seconds(1),
            )
            .await
            .unwrap();
    }
    let (status, batches): (String, i32) =
        sqlx::query_as("SELECT status,batch_number FROM extension_operation_runs WHERE id=$1")
            .bind(paged_export)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert!(batches >= 2, "{batches} batches");
    let paged_key: String = sqlx::query_scalar("SELECT object_key FROM extension_operation_artifacts WHERE operation_run_id=$1 AND state='completed' AND direction='output'")
        .bind(paged_export).fetch_one(&pool).await.unwrap();
    let csv = String::from_utf8(store.get(&paged_key).await.unwrap().bytes.to_vec()).unwrap();
    assert_eq!(csv.lines().count() as i64, 1 + CONNECTOR_IMPORT_ROWS);
    assert!(csv.starts_with("ID\n"));
    assert!(csv.lines().any(|line| line == last_sku));
    assert!(!csv.contains("-CHANGED"));
    sqlx::query("UPDATE extension_operation_runs SET completed_at=clock_timestamp()-interval '31 days' WHERE id=$1")
        .bind(run).execute(&pool).await.unwrap();
    repository
        .expire_extension_operation_storage()
        .await
        .unwrap();
    assert!(
        repository
            .completed_extension_operation_artifact(run, artifact_id)
            .await
            .is_err()
    );
    for key in repository
        .pending_extension_operation_object_deletions()
        .await
        .unwrap()
    {
        store.delete(&key).await.unwrap();
        repository
            .confirm_extension_operation_object_deletion(&key)
            .await
            .unwrap();
    }
    assert!(store.get(&key).await.is_err());

    // Retention then removes the expired run's rows; the unexpired export stays.
    sqlx::query("UPDATE extension_operation_runs SET created_at=clock_timestamp()-interval '31 days' WHERE id=$1")
        .bind(run).execute(&pool).await.unwrap();
    assert_eq!(
        AttricatRepository::system(pool.clone())
            .purge_extension_operation_runs_batch("30".parse().unwrap(), 1000)
            .await
            .unwrap(),
        1
    );
    let (runs, artifacts, tasks): (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM extension_operation_runs WHERE id=$1), (SELECT count(*) FROM extension_operation_artifacts WHERE operation_run_id=$1), (SELECT count(*) FROM tasks WHERE subject_id=$1)")
        .bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!((runs, artifacts, tasks), (0, 0, 0));
    let exported: i64 =
        sqlx::query_scalar("SELECT count(*) FROM extension_operation_runs WHERE id=$1")
            .bind(paged_export)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(exported, 1);
    assert!(store.get(&paged_key).await.is_ok());
}

/// A run whose task ran out of failures has to end with it, or its schedule and
/// connector job would treat it as active forever and it could not be replayed.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_exhausted_operation_task_dead_letters_a_run_left_leased(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let component = artifact_stream_component();
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &artifact_operation_release_archive("acme.artifact-wit", &component),
        )
        .await
        .unwrap();
    for capability in ["artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.artifact-wit", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.artifact-wit")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-wit")
        .await
        .unwrap()
        .installed_release_id;
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-wit".into(),
            expected_release_id: release_id,
            operation_id: "copy".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "exhausted".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "exhausted-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        repository
            .begin_extension_operation_task(&task)
            .await
            .unwrap()
            .is_some()
    );

    let handler = ExtensionOperationTaskHandler::new(
        repository.clone(),
        ExtensionRuntime::new(store, ExtensionRuntimeConfig::default()).unwrap(),
    );
    assert!(handler.on_exhausted(&task, "gave up").await.unwrap());

    let run_status: String =
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let task_status: String = sqlx::query_scalar("SELECT status FROM tasks WHERE id = $1")
        .bind(task.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (run_status.as_str(), task_status.as_str()),
        ("dead_letter", "dead_letter")
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn starting_during_an_upgrade_reports_the_changed_release(pool: sqlx::PgPool) {
    use api::repository::StartExtensionOperation;

    const EXTENSION: &str = "acme.operations";
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive(EXTENSION))
        .await
        .unwrap();
    repository.enable_extension(EXTENSION).await.unwrap();
    let release = repository
        .installed_extension(EXTENSION)
        .await
        .unwrap()
        .installed_release_id;

    // An upgrade that holds the installation while the operation starts.
    let mut upgrade = pool.begin().await.unwrap();
    let next: Uuid = sqlx::query_scalar(
        "INSERT INTO installed_extension_releases SELECT (jsonb_populate_record(r, jsonb_build_object('id', gen_random_uuid(), 'version', '9.9.9'))).* FROM installed_extension_releases r WHERE r.id = $1 RETURNING id",
    )
    .bind(release)
    .fetch_one(&mut *upgrade)
    .await
    .unwrap();
    sqlx::query("UPDATE extension_installations SET installed_release_id = $2 WHERE installed_release_id = $1")
        .bind(release)
        .bind(next)
        .execute(&mut *upgrade)
        .await
        .unwrap();
    let starter = repository.clone();
    let start = tokio::spawn(async move {
        starter
            .start_extension_operation(StartExtensionOperation {
                extension_id: EXTENSION.into(),
                expected_release_id: release,
                operation_id: "import".into(),
                input: json!({}),
                source_reference: json!({}),
                destination_reference: json!({}),
                idempotency_key: "during-upgrade".into(),
                schedule_id: None,
                configuration_snapshot: None,
            })
            .await
    });
    let waiting = crate::support::wait_until(|| async {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    })
    .await;
    assert!(waiting, "the start must wait for the upgrade");
    upgrade.commit().await.unwrap();
    let error = start.await.unwrap().unwrap_err().to_string();
    assert!(error.contains("extension release changed"), "{error}");
}

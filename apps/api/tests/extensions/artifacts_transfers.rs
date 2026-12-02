//! Operation artifacts, packaged transfers and delivery attempts.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operation_artifacts_are_run_scoped_quota_bound_cleaned_and_downloadable(
    pool: sqlx::PgPool,
) {
    use api::{
        repository::{MAX_OPERATION_ARTIFACT_BYTES, StartExtensionOperation},
        storage::StoredObject,
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &operation_release_archive("acme.artifact-operation"),
        )
        .await
        .unwrap();
    repository
        .enable_extension("acme.artifact-operation")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-operation")
        .await
        .unwrap()
        .installed_release_id;

    // Durable operation creation, not component JSON, attaches the only
    // approved input source. The file key remains a server-only field.
    let file_id = Uuid::new_v4();
    // It is deliberately larger than the JSON/WIT chunk bound; only metadata
    // crosses operation creation and the component reads it incrementally.
    let input = vec![b'x'; 64 * 1024 + 1];
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'input.csv','input.csv','text/csv',$3,$4,'files/approved-input','ready')")
        .bind(file_id).bind(workspace).bind(input.len() as i64).bind(hex::encode(Sha256::digest(&input))).execute(&pool).await.unwrap();
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-operation".into(),
            expected_release_id: release_id,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({"input_file_id": file_id}),
            destination_reference: json!({}),
            idempotency_key: "artifact-input".into(),
            schedule_id: None,

            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let claimed = repository
        .claim_task_for_kinds(
            "artifact-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&claimed)
        .await
        .unwrap()
        .unwrap();
    let input_artifact = repository
        .extension_operation_input_artifact(run_id, "acme.artifact-operation", release_id, "source")
        .await
        .unwrap();
    assert_eq!(input_artifact.content_length, input.len() as i64);
    assert!(input_artifact.content_length > 64 * 1024);
    assert_eq!(
        input_artifact.object_key.as_deref(),
        Some("files/approved-input")
    );
    // A worker restart reclaims the run and still resolves the durable input
    // attachment; it never relies on an in-memory handle or file key.
    sqlx::query("UPDATE tasks SET lease_until=clock_timestamp()-interval '1 second' WHERE id=$1")
        .bind(claimed.id)
        .execute(&pool)
        .await
        .unwrap();
    let restarted = repository
        .claim_task_for_kinds(
            "artifact-restarted",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&restarted)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        repository
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                "source"
            )
            .await
            .unwrap()
            .id,
        input_artifact.id
    );

    // A foreign workspace, random selector, and mismatched release cannot
    // reuse a valid opaque handle or metadata record.
    let foreign_workspace = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,slug,name,login_identifier) VALUES($1,$2,'Foreign',$3)")
        .bind(foreign_workspace)
        .bind(format!(
            "foreign-{}",
            &foreign_workspace.simple().to_string()[..8]
        ))
        .bind(format!(
            "foreign-{}.local",
            &foreign_workspace.simple().to_string()[..8]
        ))
        .execute(&pool)
        .await
        .unwrap();
    let foreign = AttricatRepository::system(pool.clone()).for_workspace(foreign_workspace);
    assert!(
        foreign
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                "source"
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .extension_operation_input_artifact(
                run_id,
                "acme.artifact-operation",
                release_id,
                &Uuid::new_v4().to_string()
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .create_extension_operation_output_artifact(
                run_id,
                "forged.extension",
                release_id,
                "text/csv"
            )
            .await
            .is_err()
    );

    let output = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    // Quotas are enforced against persisted bytes rather than caller claims.
    sqlx::query("UPDATE extension_operation_artifacts SET content_length=$2 WHERE id=$1")
        .bind(output.id)
        .bind(MAX_OPERATION_ARTIFACT_BYTES)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        repository
            .reserve_extension_operation_artifact_bytes(output.id, run_id, 1)
            .await
            .is_err()
    );
    assert!(
        repository
            .complete_extension_operation_artifact(
                output.id,
                run_id,
                "not-a-checksum",
                "private/key"
            )
            .await
            .is_err()
    );

    // Interrupted output is terminalized by cleanup, while completed output is
    // excluded even when old enough to be swept.
    assert!(
        repository
            .abort_extension_operation_artifact(output.id, run_id)
            .await
            .unwrap()
    );
    let completed = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    let body = b"completed export";
    repository
        .reserve_extension_operation_artifact_bytes(completed.id, run_id, body.len() as i64)
        .await
        .unwrap();
    let checksum = hex::encode(Sha256::digest(body));
    let key = format!("extension-operation-artifacts/v1/{}", completed.id);
    store
        .put(
            &key,
            StoredObject {
                bytes: body.to_vec().into(),
                content_type: Some("text/csv".into()),
            },
        )
        .await
        .unwrap();
    repository
        .complete_extension_operation_artifact(completed.id, run_id, &checksum, &key)
        .await
        .unwrap();
    // Completion is immutable: neither a different checksum nor an object key
    // can replace a committed output.
    assert!(
        repository
            .complete_extension_operation_artifact(
                completed.id,
                run_id,
                &checksum,
                "replacement-key"
            )
            .await
            .is_err()
    );
    assert!(
        foreign
            .completed_extension_operation_artifact(run_id, completed.id)
            .await
            .is_err()
    );
    sqlx::query("UPDATE extension_operation_artifacts SET updated_at=clock_timestamp()-interval '2 hours' WHERE id=$1")
        .bind(completed.id).execute(&pool).await.unwrap();
    assert!(
        repository
            .abort_stale_extension_operation_artifacts()
            .await
            .unwrap()
            .is_empty()
    );

    let (base, server) = start_server_with_object_store(pool.clone(), store).await;
    let response = authenticated_client()
        .get(format!(
            "{base}/extension-operation-runs/{run_id}/artifacts/{}/download",
            completed.id
        ))
        .send()
        .await
        .unwrap();
    // Finalized bytes remain invisible until the run itself completes.
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);
    assert_eq!(
        authenticated_client()
            .get(format!(
                "{base}/extension-operation-runs/{run_id}/artifacts/{}/download",
                Uuid::new_v4()
            ))
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::NOT_FOUND
    );

    // Cancellation leaves a temporary output non-downloadable until the
    // resource/trap cleanup path aborts it; completed output above remains.
    let interrupted = repository
        .create_extension_operation_output_artifact(
            run_id,
            "acme.artifact-operation",
            release_id,
            "text/csv",
        )
        .await
        .unwrap();
    assert!(repository.cancel_extension_operation(run_id).await.unwrap());
    assert!(
        repository
            .abort_extension_operation_artifact(interrupted.id, run_id)
            .await
            .unwrap()
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM extension_operation_artifacts WHERE id=$1"
        )
        .bind(interrupted.id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        "aborted"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn artifact_wit_component_copies_a_large_approved_input_in_bounded_chunks(
    pool: sqlx::PgPool,
) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        storage::StoredObject,
        task_worker::{TaskHandler, TaskOutcome},
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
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

    // The guest calls read with 64 KiB, so this 128 KiB + 17-byte input requires
    // multiple bounded host calls and is never sent through operation JSON.
    let input = (0..(128 * 1024 + 17))
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let file_id = Uuid::new_v4();
    let source_key = "files/artifact-wit-input";
    store
        .put(
            source_key,
            StoredObject {
                bytes: input.clone().into(),
                content_type: Some("application/octet-stream".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'large.bin','large.bin','application/octet-stream',$3,$4,$5,'ready')")
        .bind(file_id)
        .bind(workspace)
        .bind(input.len() as i64)
        .bind(hex::encode(Sha256::digest(&input)))
        .bind(source_key)
        .execute(&pool)
        .await
        .unwrap();
    let run_id = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.artifact-wit".into(),
            expected_release_id: release_id,
            operation_id: "copy".into(),
            input: json!({}),
            source_reference: json!({"input_file_id": file_id}),
            destination_reference: json!({}),
            idempotency_key: "copy-large-input".into(),
            schedule_id: None,

            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "artifact-wit-test",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    // Hashing 128 KiB in the guest takes about the whole default 10M fuel
    // budget per batch. This test covers bounded chunking, not the fuel limit.
    let runtime = ExtensionRuntime::new(
        store.clone(),
        ExtensionRuntimeConfig {
            fuel: 50_000_000,
            ..ExtensionRuntimeConfig::default()
        },
    )
    .unwrap();
    let handler = ExtensionOperationTaskHandler::new(repository.clone(), runtime);
    assert!(matches!(
        handler.handle(task).await.unwrap(),
        TaskOutcome::Complete
    ));

    let (artifact_id, key, checksum, length): (Uuid, String, String, i64) = sqlx::query_as(
        "SELECT id,object_key,checksum_sha256,content_length FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output' AND state='completed'",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(length, input.len() as i64);
    assert_eq!(checksum, hex::encode(Sha256::digest(&input)));
    assert_eq!(
        store.get(&key).await.unwrap().bytes.as_ref(),
        input.as_slice()
    );
    assert!(
        repository
            .completed_extension_operation_artifact(run_id, artifact_id)
            .await
            .is_ok()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_transfer_import_rejects_ssrf_without_network_io(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &transfer_test_archive(&transfer_test_component()))
        .await
        .unwrap();
    for cap in ["network.request", "artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.transfer-probe", "capability", cap)
            .await
            .unwrap();
    }
    for host in ["api", "redirect", "source", "target"] {
        repository
            .grant_extension("acme.transfer-probe", "host_permission", host)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.transfer-probe")
        .await
        .unwrap();
    let release = repository
        .installed_extension("acme.transfer-probe")
        .await
        .unwrap()
        .installed_release_id;
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.transfer-probe".into(),
            expected_release_id: release,
            operation_id: "probe".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "unsafe-url".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "transfer-test",
            Duration::from_secs(60),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    let runtime = ExtensionRuntime::new(store, ExtensionRuntimeConfig::default()).unwrap();
    ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task)
        .await
        .unwrap();
    let (status, progress): (String, Value) =
        sqlx::query_as("SELECT status,progress FROM extension_operation_runs WHERE id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "completed");
    assert_eq!(progress["unsafe_url_denied"], true);
}

// Opt in only when public HTTPS is reachable. No local/private address is
// allowed by the broker, so a loopback test server cannot exercise this path.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn packaged_public_http_transfer_and_redirect_policy(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    if std::env::var("ATTRICAT_PUBLIC_HTTP_TRANSFER_TEST").as_deref() != Ok("1") {
        return;
    }
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002));
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &transfer_test_archive(&transfer_test_component()))
        .await
        .unwrap();
    for cap in ["network.request", "artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.transfer-probe", "capability", cap)
            .await
            .unwrap();
    }
    for host in ["api", "redirect", "source", "target"] {
        repository
            .grant_extension("acme.transfer-probe", "host_permission", host)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.transfer-probe")
        .await
        .unwrap();
    let release = repository
        .installed_extension("acme.transfer-probe")
        .await
        .unwrap()
        .installed_release_id;
    for operation in ["redirect", "fetch", "deliver"] {
        let run = repository
            .start_extension_operation(StartExtensionOperation {
                extension_id: "acme.transfer-probe".into(),
                expected_release_id: release,
                operation_id: operation.into(),
                input: json!({}),
                source_reference: json!({}),
                destination_reference: json!({}),
                idempotency_key: format!("public-{operation}"),
                schedule_id: None,
                configuration_snapshot: None,
            })
            .await
            .unwrap();
        let task = repository
            .claim_task_for_kinds(
                "public-http",
                Duration::from_secs(60),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.subject_id, run);
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task)
            .await
            .unwrap();
        let (status, progress): (String, Value) =
            sqlx::query_as("SELECT status,progress FROM extension_operation_runs WHERE id=$1")
                .bind(run)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "completed", "{operation}: {progress}");
        match operation {
            "redirect" => assert_eq!(progress["redirect_denied"], true),
            "fetch" => assert_eq!(progress["source_bytes"], 32),
            "deliver" => {
                let deliveries = repository
                    .list_extension_http_deliveries(run)
                    .await
                    .unwrap();
                assert_eq!(deliveries.len(), 1);
                assert_eq!(progress["delivery_outcome"], deliveries[0].state.as_str());
            }
            _ => unreachable!(),
        }
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn delivery_attempt_is_uncertain_until_confirmed_and_never_auto_resends(pool: sqlx::PgPool) {
    use api::repository::{DeliveryState, StartExtensionOperation};
    use attricat_domain::task_queue::TaskKind;
    use std::time::Duration;
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
        .install("test", &operation_release_archive("acme.delivery"))
        .await
        .unwrap();
    repository.enable_extension("acme.delivery").await.unwrap();
    let release = repository
        .installed_extension("acme.delivery")
        .await
        .unwrap()
        .installed_release_id;
    let run = repository
        .start_extension_operation(StartExtensionOperation {
            extension_id: "acme.delivery".into(),
            expected_release_id: release,
            operation_id: "import".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            idempotency_key: "delivery-test".into(),
            schedule_id: None,
            configuration_snapshot: None,
        })
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "delivery",
            Duration::from_secs(30),
            &[TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();
    repository
        .begin_extension_operation_task(&task)
        .await
        .unwrap();
    let scoped = repository.for_task(&task);
    let artifact = scoped
        .create_extension_operation_output_artifact(run, "acme.delivery", release, "text/plain")
        .await
        .unwrap();
    scoped
        .reserve_extension_operation_artifact_bytes(artifact.id, run, 3)
        .await
        .unwrap();
    scoped
        .complete_extension_operation_artifact(
            artifact.id,
            run,
            &"a".repeat(64),
            "extension-operation-artifacts/v1/test",
        )
        .await
        .unwrap();
    let digest = "b".repeat(64);
    let attempt = scoped
        .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
        .await
        .unwrap();
    let DeliveryState::Send(id) = attempt else {
        panic!("first delivery must send");
    };
    assert!(matches!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
            .await
            .unwrap(),
        DeliveryState::Uncertain
    ));
    assert_eq!(
        scoped.list_extension_http_deliveries(run).await.unwrap()[0].state,
        HttpDeliveryState::Uncertain
    );
    assert!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &"c".repeat(64))
            .await
            .is_err()
    );
    scoped
        .complete_extension_http_delivery(id, 204)
        .await
        .unwrap();
    assert_eq!(
        scoped.list_extension_http_deliveries(run).await.unwrap()[0].state,
        HttpDeliveryState::Succeeded
    );
    assert!(matches!(
        scoped
            .begin_extension_http_delivery(run, "stable-key", artifact.id, &digest)
            .await
            .unwrap(),
        DeliveryState::Succeeded(204)
    ));
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn artifact_completion_faults_abort_metadata_and_delete_orphans(pool: sqlx::PgPool) {
    use api::{
        extension_runtime::{
            ExtensionOperationTaskHandler, ExtensionRuntime, ExtensionRuntimeConfig,
        },
        repository::StartExtensionOperation,
        storage::StoredObject,
        task_worker::TaskHandler,
    };
    use attricat_domain::task_queue::TaskKind;
    use sha2::{Digest, Sha256};
    use std::time::Duration;

    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let inner = Arc::new(FakeObjectStore::available());
    let store = Arc::new(FaultingArtifactStore::new(
        inner.clone(),
        pool.clone(),
        ArtifactUploadFault::FailUpload,
    ));
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install(
            "test",
            &artifact_operation_release_archive(
                "acme.artifact-fault",
                &artifact_stream_component(),
            ),
        )
        .await
        .unwrap();
    for capability in ["artifacts.read", "artifacts.write"] {
        repository
            .grant_extension("acme.artifact-fault", "capability", capability)
            .await
            .unwrap();
    }
    repository
        .enable_extension("acme.artifact-fault")
        .await
        .unwrap();
    let release_id = repository
        .installed_extension("acme.artifact-fault")
        .await
        .unwrap()
        .installed_release_id;
    let input = vec![9_u8; 64 * 1024 + 1];
    let file_id = Uuid::new_v4();
    inner
        .put(
            "files/fault-input",
            StoredObject {
                bytes: input.clone().into(),
                content_type: Some("application/octet-stream".into()),
            },
        )
        .await
        .unwrap();
    sqlx::query("INSERT INTO files(id,workspace_id,original_filename,display_filename,mime_type,byte_size,sha256,original_key,status) VALUES($1,$2,'fault.bin','fault.bin','application/octet-stream',$3,$4,'files/fault-input','ready')")
        .bind(file_id).bind(workspace).bind(input.len() as i64).bind(hex::encode(Sha256::digest(&input))).execute(&pool).await.unwrap();

    let retained_before_failures = inner.object_count().await;
    for (idempotency_key, fault) in [
        ("upload-failure", ArtifactUploadFault::FailUpload),
        (
            "database-failure",
            ArtifactUploadFault::DeleteMetadataBeforeCompletion,
        ),
    ] {
        store.set_fault(fault).await;
        let run_id = repository
            .start_extension_operation(StartExtensionOperation {
                extension_id: "acme.artifact-fault".into(),
                expected_release_id: release_id,
                operation_id: "copy".into(),
                input: json!({}),
                source_reference: json!({"input_file_id": file_id}),
                destination_reference: json!({}),
                idempotency_key: idempotency_key.into(),
                schedule_id: None,

                configuration_snapshot: None,
            })
            .await
            .unwrap();
        let task = repository
            .claim_task_for_kinds(
                idempotency_key,
                Duration::from_secs(30),
                &[TaskKind::ExtensionOperationRunV1],
            )
            .await
            .unwrap()
            .unwrap();
        let runtime =
            ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
        ExtensionOperationTaskHandler::new(repository.clone(), runtime)
            .handle(task)
            .await
            .unwrap();
        let states: Vec<String> = sqlx::query_scalar("SELECT state FROM extension_operation_artifacts WHERE operation_run_id=$1 AND direction='output'")
            .bind(run_id).fetch_all(&pool).await.unwrap();
        if matches!(fault, ArtifactUploadFault::FailUpload) {
            assert_eq!(states, ["aborted"]);
        } else {
            // The injected delete simulates a database completion failure after
            // object upload. Runtime compensation removes the orphan object.
            assert!(states.is_empty());
        }
    }
    assert_eq!(
        inner.object_count().await,
        retained_before_failures,
        "failed outputs are never retained"
    );
}

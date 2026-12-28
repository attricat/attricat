//! Installing, enabling, upgrading and removing extensions, and their attribute types.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sideload_installs_a_validated_local_archive(pool: sqlx::PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool, store.clone()).await;
    let response = authenticated_client()
        .post(format!("{base}/extensions/sideload"))
        .header("content-type", "application/zstd")
        .body(release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), reqwest::StatusCode::CREATED);
    let installation: Value = response.json().await.unwrap();
    assert_eq!(installation["extension_id"], "acme.extension");
    assert_eq!(installation["state"], "disabled");
    assert_eq!(store.object_count().await, 1);
    let client = authenticated_client();
    let listed: Value = client
        .get(format!("{base}/extensions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(installation, listed["items"][0]);
    assert_eq!(installation["version"], "1.0.0");
    assert_eq!(installation["source"], "sideload");
    assert_eq!(installation["manifest"]["version"], "1.0.0");
    assert_eq!(installation["manifest_sha256"].as_str().unwrap().len(), 64);

    let upgraded: Value = client
        .post(format!("{base}/extensions/acme.extension/upgrade-archive"))
        .header("content-type", "application/zstd")
        .body(release_archive("1.1.0", json!([]), ARTIFACT_BYTES))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(upgraded["version"], "1.1.0");
    assert_eq!(upgraded["manifest"]["version"], "1.1.0");

    let quarantined: Value = client
        .post(format!("{base}/extensions/acme.extension/quarantine"))
        .json(&json!({"diagnostic_code": "manual_review"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(quarantined["state"], "quarantined");
    assert_eq!(quarantined["version"], "1.1.0");
    assert_eq!(quarantined["source"], "sideload");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_archive_over_the_size_limit_is_refused_with_its_code(pool: sqlx::PgPool) {
    let (base, server) =
        start_server_with_object_store(pool, Arc::new(FakeObjectStore::available())).await;
    let response = authenticated_client()
        .post(format!("{base}/extensions/sideload"))
        .header("content-type", "application/zstd")
        .body(vec![0_u8; api::extensions::MAX_EXTENSION_ARCHIVE_BYTES + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);
    let refusal: Value = response.json().await.unwrap();
    assert_eq!(refusal["error"]["code"], "payload_too_large");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabled_event_types_follow_authorized_consumption_contracts(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &event_contract_release_archive("acme.producer", true),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.producer", "capability", "events.emit")
        .await
        .unwrap();
    repository
        .grant_extension("acme.producer", "event_publish", "inventory")
        .await
        .unwrap();
    let producer = repository.enable_extension("acme.producer").await.unwrap();

    installer
        .install(
            "test",
            &event_contract_release_archive("acme.consumer", false),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.consumer", "capability", "events.subscribe")
        .await
        .unwrap();
    repository
        .grant_extension(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    repository.enable_extension("acme.consumer").await.unwrap();

    let event_types = repository.enabled_extension_event_types().await.unwrap();
    assert_eq!(
        event_types,
        vec!["plugin.acme.producer.inventory_changed.v1"]
    );
    repository
        .ensure_event_consumer("attricat.extensions.wasm")
        .await
        .unwrap();
    let producer_installation = repository
        .runtime_extension_installation("acme.producer", producer.installed_release_id)
        .await
        .unwrap()
        .expect("the producer is enabled");
    repository
        .emit_extension_event_with(
            &producer_installation,
            "inventory",
            "inventory_item",
            Uuid::new_v4(),
            json!({}),
        )
        .await
        .unwrap();
    repository
        .materialize_event_delivery_tasks("attricat.extensions.wasm", &event_types)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM event_deliveries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );

    repository.disable_extension("acme.consumer").await.unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .revoke_extension_grant(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .grant_extension(
            "acme.consumer",
            "event_subscribe",
            "acme.producer:inventory",
        )
        .await
        .unwrap();
    repository.enable_extension("acme.consumer").await.unwrap();
    repository
        .quarantine_extension("acme.consumer", "test")
        .await
        .unwrap();
    assert!(
        repository
            .enabled_extension_event_types()
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_extension_without_configuration_runs_once_enabled(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let mut archive = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Unconfigured extension",
        "version": "1.0.0",
        "description": "extension integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.unconfigured", "host_api": "^1.0"},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {}
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &archive);
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    archive = zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap();
    installer.install("test", &archive).await.unwrap();

    let enabled = repository
        .enable_extension("acme.unconfigured")
        .await
        .unwrap();

    let runtime = repository
        .runtime_extension_installation("acme.unconfigured", enabled.installed_release_id)
        .await
        .unwrap();
    assert!(runtime.is_some());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabling_refuses_a_configuration_that_does_not_fit_its_schema(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();

    // The schema requires `endpoint`, which nobody has set yet.
    assert!(matches!(
        repository.enable_extension("acme.extension").await,
        Err(api::repository::RepositoryError::InvalidExtension(_))
    ));

    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://api.acme.example"}),
        )
        .await
        .unwrap();
    repository.enable_extension("acme.extension").await.unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attribute_types_are_pinned_and_survive_provider_disable(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &client_release_archive("acme.client"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    let definition = r#"
format_version: 1
code: extension_type_product
name: Extension type product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [price]
attributes:
  - code: price
    extension_type: 'acme.client:money@^1'
    extension_configuration: '{"currency":"USD"}'
"#;
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: definition.to_owned(),
        })
        .await
        .unwrap();
    let attribute = &blueprint.attributes[0];
    assert_eq!(attribute.value_type, ValueType::Number);
    assert_eq!(attribute.value_schema.as_ref().unwrap()["minimum"], 0);
    assert_eq!(
        attribute.extension_type.as_ref().unwrap()["provider"],
        "acme.client"
    );
    assert_eq!(
        attribute.extension_type.as_ref().unwrap()["primitive"],
        "number"
    );
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, 1)
        .await
        .unwrap();
    repository.disable_extension("acme.client").await.unwrap();
    let stored = repository
        .get_blueprint_revision(blueprint.blueprint.id, 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.attributes[0].value_type, ValueType::Number);
    assert_eq!(
        stored.attributes[0].extension_type.as_ref().unwrap()["type"],
        "money"
    );
    assert_eq!(
        stored.attributes[0].extension_type.as_ref().unwrap()["available"],
        false
    );
    let unavailable = repository
        .create_blueprint(CreateBlueprint {
            definition: definition.replace("extension_type_product", "unavailable_extension_type"),
        })
        .await;
    assert!(unavailable.is_err());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn lifecycle_installs_validated_archive_artifacts_and_retains_history(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());

    assert!(
        installer
            .install("github:acme/extension@v1.0.0", b"not a zstd archive")
            .await
            .is_err()
    );
    assert_eq!(store.object_count().await, 0);

    let installed = installer
        .install(
            "github:acme/extension@v1.0.0",
            &release_archive("1.0.0", json!([]), ARTIFACT_BYTES),
        )
        .await
        .unwrap();
    assert_eq!(installed.state, ExtensionState::Disabled);
    assert_eq!(
        store
            .get(&installed_artifact_key(
                installed.installed_release_id,
                "server"
            ))
            .await
            .unwrap()
            .bytes
            .as_ref(),
        ARTIFACT_BYTES
    );

    // A repository failure after S3 staging cleans up the newly staged object.
    assert!(
        installer
            .install(
                "github:acme/extension@v1.0.0",
                &release_archive("1.0.0", json!([]), ARTIFACT_BYTES),
            )
            .await
            .is_err()
    );
    assert_eq!(store.object_count().await, 1);

    assert!(repository.enable_extension("acme.extension").await.is_err());
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://api.acme.example"}),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();
    assert_eq!(
        repository
            .enable_extension("acme.extension")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );

    // A runtime candidate is not authorization: the invocation-time lookup
    // must observe configuration and release changes made after selection.
    let authorized = repository
        .runtime_extension_installation("acme.extension", installed.installed_release_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        authorized.configuration["endpoint"],
        "https://api.acme.example"
    );
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://changed.acme.example"}),
        )
        .await
        .unwrap();
    let refreshed = repository
        .runtime_extension_installation("acme.extension", installed.installed_release_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        refreshed.configuration["endpoint"],
        "https://changed.acme.example"
    );
    let upgraded = installer
        .upgrade(
            "github:acme/extension@v2.0.0",
            &release_archive("2.0.0", json!([]), ARTIFACT_BYTES),
        )
        .await
        .unwrap();
    assert_ne!(
        upgraded.installed_release_id,
        installed.installed_release_id
    );
    assert!(
        repository
            .runtime_extension_installation("acme.extension", installed.installed_release_id)
            .await
            .unwrap()
            .is_none()
    );
    repository
        .configure_extension(
            "acme.extension",
            json!({"endpoint": "https://upgraded.acme.example"}),
        )
        .await
        .unwrap();

    assert_eq!(
        repository
            .quarantine_extension("acme.extension", "timeout")
            .await
            .unwrap()
            .state,
        ExtensionState::Quarantined
    );
    repository
        .grant_extension("acme.extension", "capability", "network.request")
        .await
        .unwrap();
    repository
        .grant_extension("acme.extension", "host_permission", "api-read")
        .await
        .unwrap();
    assert_eq!(
        repository
            .enable_extension("acme.extension")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );
    repository
        .disable_extension("acme.extension")
        .await
        .unwrap();
    repository.remove_extension("acme.extension").await.unwrap();

    let history = repository
        .extension_lifecycle_history("acme.extension")
        .await
        .unwrap();
    assert_eq!(history.last().unwrap().operation, "remove");
    // Pages run newest first and continue where the last one stopped.
    let mut paged = Vec::new();
    let mut before = None;
    loop {
        let page = repository
            .extension_lifecycle_page("acme.extension", before, 2)
            .await
            .unwrap();
        let Some(last) = page.last() else { break };
        before = Some((last.created_at, last.id));
        paged.extend(page.into_iter().map(|record| record.id));
    }
    assert_eq!(
        paged,
        history
            .iter()
            .rev()
            .map(|record| record.id)
            .collect::<Vec<_>>()
    );
    assert!(
        history
            .iter()
            .any(|record| record.operation == "quarantine")
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND target->>'type' = 'extension'",
        )
        .bind(workspace)
        .fetch_one(&pool)
        .await
        .unwrap(),
        history.len() as i64
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM extension_installations")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_installation_from_an_older_manifest_contract_can_be_disabled_and_removed(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive("acme.client"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    // The stored release declares an outlet this host no longer has.
    sqlx::query("UPDATE installed_extension_releases SET manifest = jsonb_set(manifest, '{ui,0,outlet}', '\"retired_outlet\"') WHERE extension_id = 'acme.client'")
        .execute(&pool)
        .await
        .unwrap();

    repository.disable_extension("acme.client").await.unwrap();
    repository.remove_extension("acme.client").await.unwrap();
}

/// A release whose upgrades differ only in what each test changes.
pub(super) fn upgrade_release_archive(version: &str, manifest_changes: Value) -> Vec<u8> {
    let mut manifest = json!({
        "manifest_version": 1,
        "name": "Upgrade extension",
        "version": version,
        "description": "upgrade integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": "acme.upgrade", "host_api": "^1.0"},
        "permissions": ["network.request", "configuration.write"],
        "host_permissions": [{
            "id": "api",
            "matches": ["https://api.acme.example/v1/*"],
            "methods": ["GET"]
        }],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "configuration": {
            "version": 1,
            "schema": {"type": "object", "required": ["endpoint"], "properties": {"endpoint": {"type": "string"}}}
        },
        "scoped_configuration": {
            "version": 1,
            "scopes": ["attribute", "blueprint"],
            "schema": {"type": "object"}
        },
        "server": {"operations": [{
            "id": "sync", "handler": "sync", "request_schema": {"type": "object"},
            "max_request_bytes": 1024, "max_checkpoint_bytes": 1024
        }]}
    });
    for (key, value) in manifest_changes.as_object().unwrap() {
        manifest[key] = value.clone();
    }
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(
            &mut tar,
            "manifest.json",
            &serde_json::to_vec(&manifest).unwrap(),
        );
        append_file(&mut tar, "server.wasm", ARTIFACT_BYTES);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_upgrade_keeps_what_the_new_release_leaves_unchanged(pool: sqlx::PgPool) {
    const ID: &str = "acme.upgrade";
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());
    let v1 = installer
        .install("test", &upgrade_release_archive("1.0.0", json!({})))
        .await
        .unwrap()
        .installed_release_id;
    let endpoint = json!({"endpoint": "https://api.acme.example"});
    repository
        .configure_extension(ID, endpoint.clone())
        .await
        .unwrap();
    let grant_all = async |repository: &AttricatRepository| {
        for capability in ["network.request", "configuration.write"] {
            repository
                .grant_extension(ID, "capability", capability)
                .await
                .unwrap();
        }
        repository
            .grant_extension(ID, "host_permission", "api")
            .await
            .unwrap();
    };
    grant_all(&repository).await;
    repository.enable_extension(ID).await.unwrap();
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    let scope = api::repository::ExtensionConfigurationScope {
        kind: api::extensions::ConfigurationScope::Attribute,
        blueprint_id: blueprint.blueprint.id,
        blueprint_version: blueprint.blueprint.version,
        attribute_id: Some(blueprint.attributes[0].id),
    };
    repository
        .extension_scoped_configuration_set(ID, v1, &scope, json!({"rounding": 2}))
        .await
        .unwrap();
    let blueprint_scope = api::repository::ExtensionConfigurationScope {
        kind: api::extensions::ConfigurationScope::Blueprint,
        blueprint_id: blueprint.blueprint.id,
        blueprint_version: blueprint.blueprint.version,
        attribute_id: None,
    };
    repository
        .extension_scoped_configuration_set(ID, v1, &blueprint_scope, json!({"currency": "EUR"}))
        .await
        .unwrap();
    let schedule = repository
        .create_extension_operation_schedule(api::repository::CreateExtensionOperationSchedule {
            extension_id: ID.into(),
            release_id: v1,
            operation_id: "sync".into(),
            input: json!({}),
            source_reference: json!({}),
            destination_reference: json!({}),
            interval_seconds: 60,
        })
        .await
        .unwrap();
    let start = |key: &'static str, release: Uuid| api::repository::StartExtensionOperation {
        extension_id: ID.into(),
        expected_release_id: release,
        operation_id: "sync".into(),
        input: json!({}),
        source_reference: json!({}),
        destination_reference: json!({}),
        idempotency_key: key.into(),
        schedule_id: None,
        configuration_snapshot: None,
    };
    let queued = repository
        .start_extension_operation(start("queued", v1))
        .await
        .unwrap();
    let schedule_release = async |pool: &sqlx::PgPool| -> Uuid {
        sqlx::query_scalar(
            "SELECT installed_release_id FROM extension_operation_schedules WHERE id = $1",
        )
        .bind(schedule.id)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let run_status = async |pool: &sqlx::PgPool, run: Uuid| -> String {
        sqlx::query_scalar("SELECT status FROM extension_operation_runs WHERE id = $1")
            .bind(run)
            .fetch_one(pool)
            .await
            .unwrap()
    };

    // Nothing to review: it stays enabled with its settings, and the run
    // that can never resume on the old release ends.
    let upgraded = installer
        .upgrade("test", &upgrade_release_archive("1.1.0", json!({})))
        .await
        .unwrap();
    assert_eq!(upgraded.state, ExtensionState::Enabled);
    assert_eq!(upgraded.configuration, endpoint);
    let v2 = upgraded.installed_release_id;
    assert_eq!(
        repository
            .extension_scoped_configuration_get(ID, v2, &scope)
            .await
            .unwrap(),
        Some(json!({"rounding": 2}))
    );
    assert_eq!(
        repository
            .extension_scoped_configuration_get(ID, v2, &blueprint_scope)
            .await
            .unwrap(),
        Some(json!({"currency": "EUR"}))
    );
    assert_eq!(schedule_release(&pool).await, v2);
    assert_eq!(run_status(&pool, queued).await, "cancelled");

    // A run a worker already holds learns it was cancelled from that worker.
    let held = repository
        .start_extension_operation(start("held", v2))
        .await
        .unwrap();
    let task = repository
        .claim_task_for_kinds(
            "upgrade-test",
            std::time::Duration::from_secs(30),
            &[api::task_queue::TaskKind::ExtensionOperationRunV1],
        )
        .await
        .unwrap()
        .unwrap();

    // A rule with the same ID that reaches further is reviewed again.
    let widened = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.2.0",
                json!({"host_permissions": [{
                    "id": "api",
                    "matches": ["https://*.acme.example/*"],
                    "methods": ["GET", "POST"]
                }]}),
            ),
        )
        .await
        .unwrap();
    assert_eq!(widened.state, ExtensionState::Disabled);
    assert_eq!(widened.configuration, endpoint);
    let grants = repository.extension_grants(ID).await.unwrap();
    assert!(!grants.iter().any(|grant| grant.grant_id == "api"));
    assert!(
        grants
            .iter()
            .any(|grant| grant.grant_id == "network.request")
    );

    let runtime = api::extension_runtime::ExtensionRuntime::new(
        store.clone(),
        api::extension_runtime::ExtensionRuntimeConfig::default(),
    )
    .unwrap();
    api::extension_runtime::ExtensionOperationTaskHandler::new(repository.clone(), runtime)
        .handle(task)
        .await
        .unwrap();
    assert_eq!(run_status(&pool, held).await, "cancelled");

    // A new required permission is reviewed too, and the rest stay granted.
    grant_all(&repository).await;
    repository.enable_extension(ID).await.unwrap();
    let asking = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.3.0",
                json!({
                    "permissions": ["network.request", "configuration.write", "secrets.read"],
                    "host_permissions": [{
                        "id": "api",
                        "matches": ["https://*.acme.example/*"],
                        "methods": ["GET", "POST"]
                    }]
                }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(asking.state, ExtensionState::Disabled);
    assert!(
        repository
            .extension_grants(ID)
            .await
            .unwrap()
            .iter()
            .any(|grant| grant.grant_id == "api")
    );
    let schedule_before = schedule_release(&pool).await;

    // Configuration that no longer fits is cleared, and a schedule holding it
    // stays behind and pauses; a new scoped version leaves old values out.
    let changed = installer
        .upgrade(
            "test",
            &upgrade_release_archive(
                "1.4.0",
                json!({
                    "configuration": {
                        "version": 2,
                        "schema": {"type": "object", "required": ["url"], "properties": {"url": {"type": "string"}}}
                    },
                    "scoped_configuration": {
                        "version": 2,
                        "scopes": ["attribute"],
                        "schema": {"type": "object"}
                    }
                }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(changed.configuration, json!({}));
    assert_eq!(changed.state, ExtensionState::Disabled);
    assert_eq!(schedule_release(&pool).await, schedule_before);
}

/// A later version can remove a manifest field, leaving an installed release
/// with a stored manifest it refuses to decode.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_unreadable_manifest_only_stops_its_own_extension(pool: sqlx::PgPool) {
    const BROKEN: &str = "acme.upgrade";
    const HEALTHY: &str = "acme.client";
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let store = Arc::new(FakeObjectStore::available());
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());

    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive(HEALTHY),
        )
        .await
        .unwrap();
    repository
        .grant_extension(HEALTHY, "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension(HEALTHY).await.unwrap();

    installer
        .install(
            "github:acme/upgrade@v1.0.0",
            &upgrade_release_archive("1.0.0", json!({})),
        )
        .await
        .unwrap();
    repository
        .configure_extension(BROKEN, json!({"endpoint": "https://api.acme.example/v1"}))
        .await
        .unwrap();
    for (kind, id) in [
        ("capability", "network.request"),
        ("capability", "configuration.write"),
        ("host_permission", "api"),
    ] {
        repository.grant_extension(BROKEN, kind, id).await.unwrap();
    }
    repository.enable_extension(BROKEN).await.unwrap();
    sqlx::query(
        "UPDATE installed_extension_releases SET manifest = jsonb_set(manifest, '{removed_field}', '[]') WHERE extension_id = $1",
    )
    .bind(BROKEN)
    .execute(&pool)
    .await
    .unwrap();

    // A new repository has not cached the manifest, like a restarted server.
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(contributions.len(), 1);
    assert_eq!(contributions[0].extension_id, HEALTHY);
    repository.enabled_extension_event_types().await.unwrap();
    repository.enabled_field_note_providers().await.unwrap();
    repository.enabled_export_destinations().await.unwrap();

    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let status = async |path: String| client.get(path).send().await.unwrap().status();
    assert_eq!(
        status(format!("{base}/extensions/runtime")).await,
        reqwest::StatusCode::OK
    );
    assert_eq!(
        status(format!(
            "{base}/extensions/{BROKEN}/host-permission-budgets"
        ))
        .await,
        reqwest::StatusCode::OK
    );
    let installations: Value = client
        .get(format!("{base}/extensions"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let unreadable = |id: &str| {
        installations["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|installation| installation["extension_id"] == id)
            .unwrap()["manifest_unreadable"]
            .clone()
    };
    assert_eq!(unreadable(BROKEN), json!(true));
    assert_eq!(unreadable(HEALTHY), json!(false));
    server.abort();

    // Upgrading replaces it, for review: nothing says what the grants allowed.
    let installer = ExtensionInstaller::new(repository.clone(), store);
    let upgraded = installer
        .upgrade("test", &upgrade_release_archive("1.1.0", json!({})))
        .await
        .unwrap();
    assert_eq!(upgraded.state, ExtensionState::Disabled);
    assert!(
        repository
            .extension_grants(BROKEN)
            .await
            .unwrap()
            .is_empty()
    );
    for (kind, id) in [
        ("capability", "network.request"),
        ("capability", "configuration.write"),
        ("host_permission", "api"),
    ] {
        repository.grant_extension(BROKEN, kind, id).await.unwrap();
    }
    repository.enable_extension(BROKEN).await.unwrap();
    assert!(repository.enabled_extension_event_types().await.is_ok());
}

/// An enabled `acme.producer` and an installed `acme.consumer` that depends
/// on its event contract and has every grant, but is not enabled yet.
async fn producer_with_granted_consumer(pool: &sqlx::PgPool) -> AttricatRepository {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &event_contract_release_archive("acme.producer", true),
        )
        .await
        .unwrap();
    for (kind, id) in [
        ("capability", "events.emit"),
        ("event_publish", "inventory"),
    ] {
        repository
            .grant_extension("acme.producer", kind, id)
            .await
            .unwrap();
    }
    repository.enable_extension("acme.producer").await.unwrap();
    installer
        .install(
            "test",
            &event_contract_release_archive("acme.consumer", false),
        )
        .await
        .unwrap();
    for (kind, id) in [
        ("capability", "events.subscribe"),
        ("event_subscribe", "acme.producer:inventory"),
    ] {
        repository
            .grant_extension("acme.consumer", kind, id)
            .await
            .unwrap();
    }
    repository
}

/// Returns once a query waits on a lock, or after a while if none does.
async fn wait_for_a_blocked_query(pool: &sqlx::PgPool) {
    for _ in 0..200 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Enabling an extension holds its dependencies until it commits, so one
/// disabled meanwhile refuses the enable instead of leaving it enabled
/// without its dependency.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabling_waits_for_a_concurrent_change_of_a_dependency(pool: sqlx::PgPool) {
    let repository = producer_with_granted_consumer(&pool).await;
    // Hold the provider as a concurrent disable would, and disable it once
    // the enable waits on it (or after a while, if it does not wait).
    let mut concurrent = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM extension_installations WHERE extension_id = 'acme.producer' FOR UPDATE",
    )
    .execute(&mut *concurrent)
    .await
    .unwrap();
    let enable = tokio::spawn({
        let repository = repository.clone();
        async move { repository.enable_extension("acme.consumer").await }
    });
    wait_for_a_blocked_query(&pool).await;
    sqlx::query("UPDATE extension_installations SET state = 'disabled' WHERE extension_id = 'acme.producer'")
        .execute(&mut *concurrent)
        .await
        .unwrap();
    concurrent.commit().await.unwrap();
    let refused = enable.await.unwrap().unwrap_err().to_string();
    assert!(refused.contains("is not enabled"), "{refused}");
}

/// An upgrade of a dependent keeps it enabled, so a dependency disabled
/// meanwhile is still refused.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn disabling_a_dependency_sees_a_dependent_that_is_being_upgraded(pool: sqlx::PgPool) {
    let repository = producer_with_granted_consumer(&pool).await;
    repository.enable_extension("acme.consumer").await.unwrap();
    // Swap the consumer's release as a concurrent upgrade would.
    let mut concurrent = pool.begin().await.unwrap();
    let release = Uuid::new_v4();
    sqlx::query("INSERT INTO installed_extension_releases (id, workspace_id, extension_id, version, manifest, manifest_sha256, source) SELECT $1, workspace_id, extension_id, '9.0.0', manifest, manifest_sha256, source FROM installed_extension_releases WHERE extension_id = 'acme.consumer'")
        .bind(release)
        .execute(&mut *concurrent)
        .await
        .unwrap();
    sqlx::query("UPDATE extension_installations SET installed_release_id = $1 WHERE extension_id = 'acme.consumer'")
        .bind(release)
        .execute(&mut *concurrent)
        .await
        .unwrap();
    let disable = tokio::spawn({
        let repository = repository.clone();
        async move { repository.disable_extension("acme.producer").await }
    });
    wait_for_a_blocked_query(&pool).await;
    concurrent.commit().await.unwrap();
    let refused = disable.await.unwrap().unwrap_err().to_string();
    assert!(
        refused.contains("disable dependent extensions"),
        "{refused}"
    );
}

/// Changing one extension does not wait for a change of another, so two
/// changes at once cannot deadlock.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn disabling_an_extension_does_not_wait_for_an_unrelated_one(pool: sqlx::PgPool) {
    let repository = producer_with_granted_consumer(&pool).await;
    repository.enable_extension("acme.consumer").await.unwrap();
    let mut concurrent = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM extension_installations WHERE extension_id = 'acme.producer' FOR UPDATE",
    )
    .execute(&mut *concurrent)
    .await
    .unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        repository.disable_extension("acme.consumer"),
    )
    .await
    .expect("the disable waited for another extension")
    .unwrap();
}

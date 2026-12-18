//! The operator's per-workspace extension allowlist: refusals, and stopping an
//! installed extension that leaves the list without touching its data.

use super::*;
use api::{
    extension_installer::ExtensionInstallError,
    repository::{RepositoryError, WorkspaceControls},
};

const STORAGE_EXTENSION: &str = "acme.storage";

fn allowing(ids: &[&str]) -> WorkspaceControls {
    WorkspaceControls {
        extension_allowlist: Some(ids.iter().map(|id| (*id).to_owned()).collect()),
        agents_enabled: true,
        demo: false,
    }
}

async fn set_controls(repository: &AttricatRepository, controls: WorkspaceControls) {
    repository
        .set_operator_workspace_controls(repository.workspace_id(), controls)
        .await
        .unwrap();
}

fn assert_not_allowed<T: std::fmt::Debug>(
    result: Result<T, ExtensionInstallError>,
    extension_id: &str,
) {
    match result {
        Err(ExtensionInstallError::Repository(RepositoryError::ExtensionNotAllowed(id))) => {
            assert_eq!(id, extension_id);
        }
        other => panic!("expected extension_not_allowed, got {other:?}"),
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn without_an_allowlist_every_extension_installs_and_enables(pool: sqlx::PgPool) {
    let repository = AttricatRepository::new(pool, bootstrap_workspace_id());
    assert_eq!(
        repository.workspace_controls().await.unwrap(),
        WorkspaceControls {
            extension_allowlist: None,
            agents_enabled: true,
            demo: false,
        }
    );
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store)
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension(STORAGE_EXTENSION, "capability", "storage.extension")
        .await
        .unwrap();
    repository
        .enable_extension(STORAGE_EXTENSION)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_allowlist_refuses_installing_upgrading_and_enabling_other_extensions(
    pool: sqlx::PgPool,
) {
    let repository = AttricatRepository::new(pool, bootstrap_workspace_id());
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());
    installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension(STORAGE_EXTENSION, "capability", "storage.extension")
        .await
        .unwrap();
    let staged = store.object_count().await;

    set_controls(&repository, allowing(&["acme.other"])).await;

    assert_not_allowed(
        installer
            .install("test", &release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
            .await,
        "acme.extension",
    );
    assert_not_allowed(
        installer
            .upgrade("test", &storage_client_release_archive("1.1.0"))
            .await,
        STORAGE_EXTENSION,
    );
    // Refused before staging, so nothing is left in the object store.
    assert_eq!(store.object_count().await, staged);
    assert!(matches!(
        repository.enable_extension(STORAGE_EXTENSION).await,
        Err(RepositoryError::ExtensionNotAllowed(id)) if id == STORAGE_EXTENSION
    ));
    // The repository refuses on its own too, whoever calls it.
    let manifest = api::extensions::ExtensionPackage::from_tar_zst(&release_archive(
        "1.0.0",
        json!([]),
        ARTIFACT_BYTES,
    ))
    .unwrap()
    .manifest()
    .clone();
    assert!(matches!(
        repository
            .install_extension(&manifest, "test", Uuid::new_v4())
            .await,
        Err(RepositoryError::ExtensionNotAllowed(_))
    ));

    set_controls(&repository, allowing(&[STORAGE_EXTENSION])).await;
    repository
        .enable_extension(STORAGE_EXTENSION)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn side_loading_an_extension_off_the_allowlist_is_refused_with_its_code(pool: sqlx::PgPool) {
    let repository = AttricatRepository::new(pool.clone(), bootstrap_workspace_id());
    set_controls(&repository, allowing(&[STORAGE_EXTENSION])).await;
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool, store.clone()).await;
    let client = authenticated_client();

    let response = client
        .post(format!("{base}/extensions/sideload"))
        .header("content-type", "application/zstd")
        .body(release_archive("1.0.0", json!([]), ARTIFACT_BYTES))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::FORBIDDEN);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], "extension_not_allowed");
    assert_eq!(body["error"]["details"]["extension_id"], "acme.extension");
    assert_eq!(store.object_count().await, 0);

    let response = client
        .post(format!("{base}/extensions/sideload"))
        .header("content-type", "application/zstd")
        .body(storage_client_release_archive("1.0.0"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::CREATED);

    let allowlist: Value = client
        .get(format!("{base}/workspace/extension-allowlist"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(allowlist, json!({"extension_ids": [STORAGE_EXTENSION]}));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_allowlist_reads_as_null_without_one(pool: sqlx::PgPool) {
    let (base, server) =
        start_server_with_object_store(pool, Arc::new(FakeObjectStore::available())).await;
    let allowlist: Value = authenticated_client()
        .get(format!("{base}/workspace/extension-allowlist"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(allowlist, json!({"extension_ids": null}));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_extension_taken_off_the_allowlist_stops_running_and_keeps_its_data(pool: sqlx::PgPool) {
    let repository = AttricatRepository::new(pool, bootstrap_workspace_id());
    let installed =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()))
            .install("test", &storage_client_release_archive("1.0.0"))
            .await
            .unwrap();
    let release = installed.installed_release_id;
    repository
        .grant_extension(STORAGE_EXTENSION, "capability", "storage.extension")
        .await
        .unwrap();
    repository
        .enable_extension(STORAGE_EXTENSION)
        .await
        .unwrap();
    repository
        .extension_storage_set(
            STORAGE_EXTENSION,
            release,
            "state",
            json!({"kept": true}),
            None,
        )
        .await
        .unwrap();
    // Read once so the contributions are cached; the change must invalidate it.
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .len(),
        1
    );

    set_controls(&repository, allowing(&["acme.other"])).await;

    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        repository
            .runtime_extension_installation(STORAGE_EXTENSION, release)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .client_extension_contribution(STORAGE_EXTENSION, "panel")
            .await
            .is_err()
    );
    assert!(
        repository
            .extension_storage_get(STORAGE_EXTENSION, release, "state")
            .await
            .is_err()
    );
    // Its installation, grants and state are left as they were.
    let installation = repository
        .installed_extension(STORAGE_EXTENSION)
        .await
        .unwrap();
    assert_eq!(installation.state, ExtensionState::Enabled);
    assert_eq!(
        repository
            .extension_grants(STORAGE_EXTENSION)
            .await
            .unwrap()
            .len(),
        1
    );

    set_controls(&repository, allowing(&[STORAGE_EXTENSION])).await;
    assert!(
        repository
            .runtime_extension_installation(STORAGE_EXTENSION, release)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        repository
            .extension_storage_get(STORAGE_EXTENSION, release, "state")
            .await
            .unwrap()
            .map(|entry| entry.value),
        Some(json!({"kept": true}))
    );
}

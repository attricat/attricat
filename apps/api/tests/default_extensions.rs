//! Extensions every workspace is given without an administrator installing
//! them, and what stays the administrators' own afterwards.

use std::sync::Arc;

use attricat_repository::default_extensions::{
    CSV_EXTENSION, DefaultExtensionError, provide_default_extension,
};

use api::{
    repository::{AttricatRepository, ExtensionState, SystemRepository},
    storage::{FakeObjectStore, ObjectStore},
};

use crate::support;
use support::*;

fn archive(version: &str, permissions: &[&str]) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1, "name": "CSV", "version": version,
        "description": "default extension test", "icons": {"48": "icon.png"},
        "attricat": {"id": CSV_EXTENSION.id, "host_api": "^1.9"},
        "permissions": permissions,
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}]
    }))
    .unwrap();
    tar_zst(&[
        ("manifest.json", &manifest),
        ("server.wasm", b"server bytes"),
    ])
}

struct Setup {
    system: SystemRepository,
    workspace: AttricatRepository,
    store: Arc<dyn ObjectStore>,
    official: FakeOfficialExtensions,
}

impl Setup {
    fn new(pool: &PgPool) -> Self {
        let system = AttricatRepository::system(pool.clone());
        Self {
            workspace: system.for_workspace(bootstrap_workspace_id()),
            system,
            store: Arc::new(FakeObjectStore::available()),
            official: FakeOfficialExtensions::default(),
        }
    }

    async fn provide(&self) -> Result<(), DefaultExtensionError> {
        provide_default_extension(&self.system, &self.store, &self.official, &CSV_EXTENSION).await
    }

    async fn installed(&self) -> Option<(String, ExtensionState)> {
        self.workspace
            .installed_extension(CSV_EXTENSION.id)
            .await
            .ok()
            .map(|installed| (installed.version, installed.state))
    }
}

const READ_WRITE: &[&str] = &["attricat.read", "attricat.write"];

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_workspace_gets_a_default_extension_once(pool: PgPool) {
    let setup = Setup::new(&pool);
    assert!(matches!(
        setup.provide().await,
        Err(DefaultExtensionError::NoRelease(_))
    ));
    // A version outside the reviewed range is not one it may install.
    setup
        .official
        .publish(CSV_EXTENSION.id, "v3.0.0", archive("3.0.0", READ_WRITE));
    assert!(setup.provide().await.is_err());
    setup
        .official
        .publish(CSV_EXTENSION.id, "v2.0.0", archive("2.0.0", READ_WRITE));
    setup.provide().await.unwrap();
    assert_eq!(
        setup.installed().await,
        Some(("2.0.0".into(), ExtensionState::Enabled))
    );

    // Later releases, and what administrators do, are left to them.
    setup
        .official
        .publish(CSV_EXTENSION.id, "v2.1.0", archive("2.1.0", READ_WRITE));
    setup
        .workspace
        .disable_extension(CSV_EXTENSION.id)
        .await
        .unwrap();
    setup.provide().await.unwrap();
    assert_eq!(
        setup.installed().await,
        Some(("2.0.0".into(), ExtensionState::Disabled))
    );
    setup
        .workspace
        .remove_extension(CSV_EXTENSION.id)
        .await
        .unwrap();
    setup.provide().await.unwrap();
    assert_eq!(setup.installed().await, None);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_default_extension_never_gives_itself_more_permissions(pool: PgPool) {
    let setup = Setup::new(&pool);
    setup.official.publish(
        CSV_EXTENSION.id,
        "v2.0.0",
        archive("2.0.0", &["attricat.read", "secrets.read"]),
    );
    let error = setup.provide().await.unwrap_err().to_string();
    assert!(error.contains("secrets.read"), "{error}");
    assert_eq!(setup.installed().await, None);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_enabled_older_release_is_upgraded_and_a_disabled_one_left(pool: PgPool) {
    for (enabled, expected) in [
        (true, ("2.0.0", ExtensionState::Enabled)),
        (false, ("1.3.0", ExtensionState::Disabled)),
    ] {
        let setup = Setup::new(&pool);
        install_extension(
            &setup.workspace,
            Arc::new(FakeObjectStore::available()),
            CSV_EXTENSION.id,
            &archive("1.3.0", &["attricat.read"]),
            &["attricat.read"],
        )
        .await;
        if !enabled {
            setup
                .workspace
                .disable_extension(CSV_EXTENSION.id)
                .await
                .unwrap();
        }
        setup
            .official
            .publish(CSV_EXTENSION.id, "v2.0.0", archive("2.0.0", READ_WRITE));
        setup.provide().await.unwrap();
        assert_eq!(
            setup.installed().await,
            Some((expected.0.into(), expected.1))
        );
        setup
            .workspace
            .remove_extension(CSV_EXTENSION.id)
            .await
            .unwrap();
        sqlx::query("DELETE FROM workspace_default_extensions")
            .execute(&pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_workspace_whose_operator_excludes_the_extension_is_left_out(pool: PgPool) {
    let setup = Setup::new(&pool);
    setup
        .official
        .publish(CSV_EXTENSION.id, "v2.0.0", archive("2.0.0", READ_WRITE));
    sqlx::query("UPDATE workspaces SET extension_allowlist = '{acme.other}'")
        .execute(&pool)
        .await
        .unwrap();
    setup.provide().await.unwrap();
    assert_eq!(setup.installed().await, None);
    // Allowing it later gives it to the workspace then.
    sqlx::query("UPDATE workspaces SET extension_allowlist = NULL")
        .execute(&pool)
        .await
        .unwrap();
    setup.provide().await.unwrap();
    assert!(setup.installed().await.is_some());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_interrupted_installation_is_finished(pool: PgPool) {
    let setup = Setup::new(&pool);
    setup
        .official
        .publish(CSV_EXTENSION.id, "v2.0.0", archive("2.0.0", READ_WRITE));
    setup.provide().await.unwrap();
    // As if the process had stopped before the last steps.
    setup
        .workspace
        .disable_extension(CSV_EXTENSION.id)
        .await
        .unwrap();
    sqlx::query("UPDATE workspace_default_extensions SET completed_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    setup.provide().await.unwrap();
    assert_eq!(
        setup.installed().await,
        Some(("2.0.0".into(), ExtensionState::Enabled))
    );
}

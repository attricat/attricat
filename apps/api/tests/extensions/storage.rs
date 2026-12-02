//! Extension storage and workspace safe mode.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspace_safe_mode_blocks_runtime_descriptors_and_storage_without_mutating_installations(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();

    repository
        .set_workspace_extensions_enabled(false)
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        repository
            .runtime_extension_installation("acme.storage", installed.installed_release_id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await
            .is_err()
    );
    assert_eq!(
        repository
            .installed_extension("acme.storage")
            .await
            .unwrap()
            .state,
        ExtensionState::Enabled
    );

    repository
        .set_workspace_extensions_enabled(true)
        .await
        .unwrap();
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_storage_enforces_cas_bounds_quota_and_workspace_namespace(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();

    let first = repository
        .extension_storage_set(
            "acme.storage",
            installed.installed_release_id,
            "state",
            json!({"enabled": true}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(first, 1);
    assert_eq!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await
            .unwrap()
            .unwrap()
            .value,
        json!({"enabled": true})
    );
    assert_eq!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "state",
                json!(2),
                Some(first)
            )
            .await
            .unwrap(),
        2
    );
    assert!(matches!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "state",
                json!(3),
                Some(first)
            )
            .await,
        Err(api::repository::ExtensionStorageError::Conflict)
    ));
    assert!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                &"x".repeat(257),
                json!(null),
                None
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "large",
                json!("x".repeat(65_535)),
                None
            )
            .await
            .is_err()
    );

    // The quota fits destination reference data (taxonomies, product types):
    // 65,536 keys and 256 MiB. Fill all but three maximal entries directly;
    // the earlier small entries take part of the third.
    sqlx::query("INSERT INTO extension_storage_entries (workspace_id, extension_id, key, value, revision, byte_size) SELECT $1, 'acme.storage', 'filler-' || n, 'null'::jsonb, 1, 65536 FROM generate_series(1, 4093) AS n")
        .bind(workspace)
        .execute(&pool)
        .await
        .unwrap();
    let quota_value = json!("x".repeat(65_534));
    for index in 0..2 {
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                &format!("quota-{index}"),
                quota_value.clone(),
                None,
            )
            .await
            .unwrap();
    }
    assert!(matches!(
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                "quota-overflow",
                quota_value,
                None
            )
            .await,
        Err(api::repository::ExtensionStorageError::QuotaExceeded)
    ));
    let page = repository
        .extension_storage_list(
            "acme.storage",
            installed.installed_release_id,
            Some("quota-"),
            None,
            1,
        )
        .await
        .unwrap();
    assert_eq!(page.entries.len(), 1);
    assert!(page.cursor.is_some());
    repository.disable_extension("acme.storage").await.unwrap();
    assert!(matches!(
        repository
            .extension_storage_get("acme.storage", installed.installed_release_id, "state")
            .await,
        Err(api::repository::ExtensionStorageError::Denied)
    ));
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_storage_list_treats_like_characters_as_literal_prefixes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000009);
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'extension-prefix', 'Extension prefix', 'extension-prefix.local')")
        .bind(workspace)
        .execute(&pool)
        .await
        .unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.storage", "capability", "storage.extension")
        .await
        .unwrap();
    repository.enable_extension("acme.storage").await.unwrap();
    for key in ["literal%key", "literal_key", "literalXkey"] {
        repository
            .extension_storage_set(
                "acme.storage",
                installed.installed_release_id,
                key,
                json!(true),
                None,
            )
            .await
            .unwrap();
    }

    let page = repository
        .extension_storage_list(
            "acme.storage",
            installed.installed_release_id,
            Some("literal%"),
            None,
            10,
        )
        .await
        .unwrap();
    assert_eq!(
        page.entries
            .into_iter()
            .map(|entry| entry.key)
            .collect::<Vec<_>>(),
        vec!["literal%key"]
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn changing_extension_storage_takes_record_write_authority(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    let installed = installer
        .install("test", &storage_client_release_archive("1.0.0"))
        .await
        .unwrap();
    for capability in ["storage.extension", "client.record_tab"] {
        repository
            .grant_extension("acme.storage", "capability", capability)
            .await
            .unwrap();
    }
    repository.enable_extension("acme.storage").await.unwrap();
    let (viewer, viewer_membership) = support::add_workspace_user(&pool).await;
    support::grant_role(
        &pool,
        viewer_membership,
        support::VIEWER_ROLE_ID,
        support::GrantScope::Workspace,
    )
    .await;
    let (base_url, server) = start_server_with_config(pool.clone(), |_| {}).await;
    let path = format!(
        "{base_url}/extensions/acme.storage/panel/storage/{}",
        installed.installed_release_id
    );
    let set = json!({"operation": "set", "key": "state", "value": {"enabled": true}});
    let viewer = support::client_for(viewer);

    let owner_set = authenticated_client()
        .post(&path)
        .json(&set)
        .send()
        .await
        .unwrap();
    assert_eq!(owner_set.status(), reqwest::StatusCode::OK);
    for write in [set.clone(), json!({"operation": "delete", "key": "state"})] {
        let refused = viewer.post(&path).json(&write).send().await.unwrap();
        assert_eq!(refused.status(), reqwest::StatusCode::FORBIDDEN);
    }
    let read = viewer
        .post(&path)
        .json(&json!({"operation": "get", "key": "state"}))
        .send()
        .await
        .unwrap();
    assert_eq!(read.status(), reqwest::StatusCode::OK);
    let entry: Value = read.json().await.unwrap();
    assert_eq!(entry["value"], json!({"enabled": true}));
    server.abort();
}

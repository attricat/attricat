//! Client contributions: navigation, layout, blueprint view placement, cells and native editors.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn navigation_contributions_target_same_release_routes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &client_release_archive_with_navigation("acme.navigation"),
        )
        .await
        .unwrap();
    repository
        .enable_extension("acme.navigation")
        .await
        .unwrap();

    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let navigation = contributions
        .iter()
        .find(|item| item.id == "workbench-nav")
        .unwrap();
    assert_eq!(navigation.route.as_deref(), Some("workbench"));
    assert_eq!(
        navigation.outlet,
        Some(api::extensions::UiOutlet::Navigation)
    );
    assert_eq!(navigation.navigation_group.as_deref(), Some("grouped"));
    assert_eq!(navigation.artifact_key, None);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn enabled_client_contributions_are_hidden_after_state_changes(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));

    installer
        .install(
            "github:acme/client@v1.0.0",
            &client_release_archive_for_outlet(
                "acme.client",
                "panel",
                "blueprint_attribute_configuration",
            ),
        )
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );

    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(contributions.len(), 1);
    assert_eq!(contributions[0].id, "panel");
    assert_eq!(
        contributions[0].artifact_key,
        Some(format!(
            "extensions/v1/{}/client",
            contributions[0].installed_release_id
        ))
    );
    assert_eq!(contributions[0].contribution_key, "acme.client:panel");

    // Layout hides are evaluated after the enabled/grant runtime gate. The
    // stored key survives removal so toggling visibility restores the same
    // contribution without an installation-time ordering contract.
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": [],
                    "hidden": ["acme.client:panel"]
                }
            }
        }))
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": { "order": [], "hidden": [] }
            }
        }))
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

    repository.disable_extension("acme.client").await.unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    repository.enable_extension("acme.client").await.unwrap();
    assert_eq!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()[0]
            .contribution_key,
        "acme.client:panel"
    );
    repository
        .quarantine_extension("acme.client", "test")
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn workspace_extension_settings_audit_once_with_the_request_actor(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let actor = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'extension-admin@example.test')")
        .bind(actor)
        .execute(&pool)
        .await
        .unwrap();
    let request_id = Uuid::new_v4();
    let repository = AttricatRepository::new(pool.clone(), workspace).with_audit_context(
        api::repository::AuditContext {
            actor_user_id: Some(actor),
            actor_token_id: None,
            request_id,
            correlation_id: Uuid::new_v4(),
            action: "attricat.workspace.update".into(),
            authorization_scope: json!({"permission": "extensions.manage"}),
            target: json!({"type": "workspace"}),
            metadata: json!({"method": "PUT"}),
            agent: None,
        },
    );
    repository
        .update_workspace_extension_layout(json!({"version":1,"outlets":{}}))
        .await
        .unwrap();
    repository
        .set_workspace_extensions_enabled(true)
        .await
        .unwrap();

    let audits: Vec<(String, Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT action, actor_user_id, metadata FROM audit_events WHERE request_id = $1 ORDER BY occurred_at, action",
    )
    .bind(request_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let actions: Vec<_> = audits.iter().map(|(action, ..)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "workspace.extension_layout.set",
            "workspace.extensions_mode.set",
        ]
    );
    assert!(
        audits
            .iter()
            .all(|(_, actor_user_id, _)| *actor_user_id == Some(actor))
    );
    assert!(
        audits
            .iter()
            .all(|(.., metadata)| metadata["method"] == "PUT")
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_layout_replacement_rejects_non_object_roots_and_repairs_malformed_layout(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::new(pool.clone(), workspace);
    for malformed in [json!("scalar"), json!([])] {
        sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
            .bind(workspace)
            .bind(malformed.clone())
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            repository
                .update_workspace_extension_layout(json!({"version":1,"outlets":{}}))
                .await
                .is_err()
        );
        let stored: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
            .bind(workspace)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, malformed);
    }
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id=$1 AND action='workspace.extension_layout.set'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 0);

    sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
        .bind(workspace)
        .bind(json!({"theme":"dark","extension_layout":{"malformed":true}}))
        .execute(&pool)
        .await
        .unwrap();
    let replacement = json!({
        "version":1,
        "outlets": {
            "navigation": {"order":[],"hidden":[],"promoted":[]}
        }
    });
    repository
        .update_workspace_extension_layout(replacement.clone())
        .await
        .unwrap();
    let repaired: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(repaired["theme"], "dark");
    assert_eq!(repaired["extension_layout"], replacement);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id=$1 AND action='workspace.extension_layout.set'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_layout_order_is_stable_and_host_owned(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    for extension_id in ["acme.zebra", "acme.alpha"] {
        installer
            .install(
                "test",
                &client_release_archive_for_outlet(
                    extension_id,
                    "panel",
                    "blueprint_attribute_configuration",
                ),
            )
            .await
            .unwrap();
        repository
            .grant_extension(extension_id, "capability", "configuration.read")
            .await
            .unwrap();
        repository.enable_extension(extension_id).await.unwrap();
    }
    let keys = || async {
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .into_iter()
            .map(|item| item.contribution_key)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys().await, ["acme.alpha:panel", "acme.zebra:panel"]);
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": ["acme.zebra:panel"],
                    "hidden": []
                }
            }
        }))
        .await
        .unwrap();
    assert_eq!(keys().await, ["acme.zebra:panel", "acme.alpha:panel"]);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND action = 'workspace.extension_layout.set' AND metadata ? 'extension_layout'",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    for invalid in [
        // Blueprint views place record and Explorer contributions.
        json!({
            "version": 1,
            "outlets": {
                "record_tab": {"order": ["acme.zebra:panel"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_tab": {
                    "order": ["acme.alpha:panel"],
                    "hidden": ["acme.alpha:panel"]
                }
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {"order": [], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_action": {"order": ["malformed"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "record_action": {"order": ["acme.shared:item"], "hidden": []},
                "record_tab": {"order": ["acme.shared:item"], "hidden": []}
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": [],
                    "hidden": [],
                    "promoted": ["acme.shared:item"]
                }
            }
        }),
        json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": [],
                    "hidden": [],
                    "promoted": ["acme.shared:item"]
                },
                "record_action": {
                    "order": ["acme.shared:item"],
                    "hidden": []
                }
            }
        }),
    ] {
        assert!(
            repository
                .update_workspace_extension_layout(invalid)
                .await
                .is_err()
        );
    }
}

/// A release with a record tab, a record action and an Explorer bulk action,
/// each placed by the blueprint view it declares; both actions open a dialog.
pub(super) fn placed_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Placed extension",
        "version": "1.0.0",
        "description": "view placement integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["configuration.read", "client.record_tab", "client.record_action",
            "client.explorer_bulk_action", "client.action_dialog"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [
            {"id": "panel", "version": 1, "kind": "tab", "artifact": "client", "outlet": "record_tab", "view": "detail", "title": "Panel"},
            {"id": "dialog", "version": 1, "kind": "dialog", "artifact": "client", "outlet": "action_dialog", "title": "Dialog"},
            {"id": "recalc", "version": 1, "kind": "action", "outlet": "record_action", "view": "detail", "title": "Recalculate", "invoke": {"dialog": "dialog"}},
            {"id": "bulk", "version": 1, "kind": "action", "outlet": "explorer_bulk_action", "view": "table", "title": "Issue", "invoke": {"dialog": "dialog"}}
        ]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "client.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

/// A record blueprint whose detail and table views list `detail` and `table`.
pub(super) fn placing_blueprint(detail: &str, table: &str) -> String {
    let table = if table.is_empty() {
        String::new()
    } else {
        format!("\n  table:\n    type: table\n    extensions: [{table}]")
    };
    format!(
        r#"
format_version: 1
code: placing_product
name: Placing product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    extensions: [{detail}]{table}
attributes:
  - code: title
    value_type: string
"#
    )
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn blueprint_views_place_record_and_explorer_contributions(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    for extension_id in ["acme.alpha", "acme.zebra"] {
        installer
            .install("test", &placed_release_archive(extension_id))
            .await
            .unwrap();
        for capability in [
            "configuration.read",
            "client.record_tab",
            "client.record_action",
            "client.explorer_bulk_action",
            "client.action_dialog",
        ] {
            repository
                .grant_extension(extension_id, "capability", capability)
                .await
                .unwrap();
        }
        repository.enable_extension(extension_id).await.unwrap();
    }
    installer
        .install(
            "test",
            &client_release_archive_for_outlet("acme.navigation", "entry", "navigation"),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.navigation", "capability", "configuration.read")
        .await
        .unwrap();
    repository
        .enable_extension("acme.navigation")
        .await
        .unwrap();
    // The workspace layout keeps arranging shared outlets such as navigation,
    // and no longer accepts the outlets blueprint views place.
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": ["acme.navigation:entry"],
                    "hidden": [],
                    "promoted": ["acme.navigation:entry"]
                }
            }
        }))
        .await
        .unwrap();
    for outlet in ["record_tab", "record_action", "explorer_bulk_action"] {
        assert!(
            repository
                .update_workspace_extension_layout(json!({
                    "version": 1,
                    "outlets": {outlet: {"order": ["acme.alpha:panel"], "hidden": []}}
                }))
                .await
                .is_err(),
            "{outlet}"
        );
    }

    // Revision 1 lists zebra's tab and alpha's actions. alpha's bulk action
    // targets the table view, so listing it in detail places nothing; an
    // extension that is not installed is ignored.
    let created = repository
        .create_blueprint(CreateBlueprint {
            definition: placing_blueprint(
                "acme.zebra/panel, acme.alpha/recalc, acme.alpha/bulk, acme.later/tab",
                "acme.alpha/bulk",
            ),
        })
        .await
        .unwrap();
    let blueprint_id = created.blueprint.id;
    repository
        .publish_blueprint_revision(blueprint_id, 1)
        .await
        .unwrap();
    let placed = |version: i64| {
        let repository = repository.clone();
        async move {
            repository
                .client_extension_contributions_for_blueprint(Some((blueprint_id, version)))
                .await
                .unwrap()
        }
    };
    let keys = |contributions: &[api::repository::ClientExtensionContribution],
                outlet: UiOutlet| {
        contributions
            .iter()
            .filter(|item| item.outlet.as_ref() == Some(&outlet))
            .map(|item| item.contribution_key.clone())
            .collect::<Vec<_>>()
    };
    let first = placed(1).await;
    assert_eq!(keys(&first, UiOutlet::RecordTab), ["acme.zebra:panel"]);
    assert_eq!(keys(&first, UiOutlet::RecordAction), ["acme.alpha:recalc"]);
    assert_eq!(
        keys(&first, UiOutlet::ExplorerBulkAction),
        ["acme.alpha:bulk"]
    );
    // Shared outlets are not placed by views.
    assert_eq!(
        keys(&first, UiOutlet::ActionDialog),
        ["acme.alpha:dialog", "acme.zebra:dialog"]
    );
    assert!(
        first
            .iter()
            .any(|item| item.contribution_key == "acme.navigation:entry")
    );

    // Revision 2 orders both tabs and drops the record action.
    let next = repository
        .create_blueprint_revision(
            blueprint_id,
            CreateBlueprint {
                definition: placing_blueprint("acme.zebra/panel, acme.alpha/panel", ""),
            },
        )
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint_id, next.blueprint.version)
        .await
        .unwrap();
    let second = placed(next.blueprint.version).await;
    assert_eq!(
        keys(&second, UiOutlet::RecordTab),
        ["acme.zebra:panel", "acme.alpha:panel"]
    );
    assert!(keys(&second, UiOutlet::RecordAction).is_empty());
    assert!(keys(&second, UiOutlet::ExplorerBulkAction).is_empty());
    // Records still on revision 1 keep what it lists.
    assert_eq!(
        keys(&placed(1).await, UiOutlet::RecordAction),
        ["acme.alpha:recalc"]
    );

    // Without a revision the runtime lists everything, for the native runtime.
    let all = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert_eq!(
        keys(&all, UiOutlet::RecordTab),
        ["acme.alpha:panel", "acme.zebra:panel"]
    );
    assert_eq!(
        all.iter()
            .find(|item| item.contribution_key == "acme.navigation:entry")
            .unwrap()
            .navigation_group
            .as_deref(),
        Some("promoted")
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn hidden_contributions_remain_authorized(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install(
            "test",
            &client_release_archive_for_outlet(
                "acme.client",
                "panel",
                "blueprint_attribute_configuration",
            ),
        )
        .await
        .unwrap();
    repository
        .grant_extension("acme.client", "capability", "configuration.read")
        .await
        .unwrap();
    repository.enable_extension("acme.client").await.unwrap();
    repository
        .update_workspace_extension_layout(json!({
            "version": 1,
            "outlets": {
                "blueprint_attribute_configuration": {
                    "order": [],
                    "hidden": ["acme.client:panel"]
                }
            }
        }))
        .await
        .unwrap();
    assert!(
        repository
            .client_extension_contributions_for_blueprint(None)
            .await
            .unwrap()
            .is_empty()
    );
    let contribution = repository
        .client_extension_contribution("acme.client", "panel")
        .await
        .unwrap();
    assert!(
        contribution
            .artifact_key
            .as_deref()
            .is_some_and(|key| key.ends_with("/client"))
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn client_artifacts_revalidate_against_the_installed_release(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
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
    let release = repository
        .installed_extension("acme.client")
        .await
        .unwrap()
        .installed_release_id;
    let (base, server) = start_server_with_object_store(pool, store).await;
    let client = authenticated_client();
    let url = format!("{base}/extensions/acme.client/panel/artifact");
    let response = client.get(&url).send().await.unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-cache");
    let etag = response.headers()["etag"].clone();
    assert_eq!(etag, format!("\"{release}/panel\"").as_str());
    assert_eq!(response.bytes().await.unwrap().as_ref(), b"export {}");

    let revalidated = client
        .get(&url)
        .header("if-none-match", etag)
        .send()
        .await
        .unwrap();
    assert_eq!(revalidated.status(), reqwest::StatusCode::NOT_MODIFIED);
    let stale = client
        .get(&url)
        .header("if-none-match", "\"previous-release/panel\"")
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), reqwest::StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn frame_failures_are_counted_only_for_enabled_contributions(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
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
    let (base, server) = start_server_with_object_store(pool, store).await;
    let client = authenticated_client();
    let report = |contribution: &str, kind: &str| {
        client
            .post(format!(
                "{base}/extensions/acme.client/{contribution}/frame-failures"
            ))
            .json(&json!({ "kind": kind }))
            .send()
    };
    // A disabled extension's frame never runs, so it is not counted.
    let disabled = report("panel", "start_failed").await.unwrap();
    assert_eq!(disabled.status(), reqwest::StatusCode::NOT_FOUND);

    repository.enable_extension("acme.client").await.unwrap();
    for kind in ["start_failed", "stopped_working"] {
        assert_eq!(
            report("panel", kind).await.unwrap().status(),
            reqwest::StatusCode::NO_CONTENT
        );
    }
    let unknown = report("unknown", "start_failed").await.unwrap();
    assert_eq!(unknown.status(), reqwest::StatusCode::NOT_FOUND);
    let invalid = report("panel", "exploded").await.unwrap();
    assert!(invalid.status().is_client_error());

    let metrics = reqwest::Client::new()
        .get(format!("{base}/metrics"))
        .bearer_auth(METRICS_TOKEN)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for kind in ["start_failed", "stopped_working"] {
        assert!(metrics.contains(&format!(
            "attricat_extension_frame_failures_total{{extension=\"acme.client\",contribution=\"panel\",kind=\"{kind}\"}}"
        )));
    }
    assert!(!metrics.contains("contribution=\"unknown\""));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn declarative_cells_reach_the_runtime_and_check_column_props(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let installer =
        ExtensionInstaller::new(repository.clone(), Arc::new(FakeObjectStore::available()));
    installer
        .install("test", &cell_release_archive("acme.cells"))
        .await
        .unwrap();
    repository
        .grant_extension("acme.cells", "capability", "client.explorer_table_cell")
        .await
        .unwrap();
    repository.enable_extension("acme.cells").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let cell = contributions
        .iter()
        .find(|item| item.contribution_key == "acme.cells:acme.cells.amount")
        .unwrap();
    assert!(cell.artifact_key.is_none());
    assert_eq!(
        serde_json::to_value(cell.cell.as_ref().unwrap()).unwrap()["display"],
        json!({"type": "number", "precision": {"prop": "precision"}, "unit": {"prop": "unit"}})
    );

    let definition = |code: &str, field: &str, props: &str| {
        format!(
            r#"
format_version: 1
code: {code}
name: Cells
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - field: {field}
        renderer:
          id: acme.cells.amount
          version: 1
          props: {props}
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#
        )
    };
    repository
        .create_blueprint(CreateBlueprint {
            definition: definition("cells_valid", "price", "{precision: 2, unit: EUR}"),
        })
        .await
        .unwrap();
    for (code, field, props, problem) in [
        (
            "cells_precision",
            "price",
            "{precision: 9}",
            "prop 'precision'",
        ),
        (
            "cells_unknown",
            "price",
            "{currency: EUR}",
            "prop 'currency'",
        ),
        ("cells_string", "title", "{}", "not declared for string"),
    ] {
        let error = repository
            .create_blueprint(CreateBlueprint {
                definition: definition(code, field, props),
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(problem), "{code}: {error}");
    }
}

/// A release with native UI: a blueprint panel and a string attribute editor,
/// both drawn from one Worker bundle built against UI kit 1.0.0.
pub(super) fn native_release_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "name": "Native extension",
        "version": "1.0.0",
        "description": "native UI integration test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["client.blueprint_panel", "client.attribute_editor"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [
            {"id": "ui", "kind": "client_native", "path": "ui.js", "ui_kit": "^1.0"},
            {"id": "page", "kind": "client_frame", "path": "page.js"}
        ],
        "ui": [
            {"id": "summary", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"},
            {"id": "page", "version": 1, "kind": "route", "artifact": "page", "title": "Page"},
            {
                "id": "formula",
                "version": 1,
                "kind": "editor",
                "artifact": "ui",
                "outlet": "attribute_editor",
                "title": "Formula",
                "editor": {
                    "value_types": ["string"],
                    "props": {"rows": {"type": "integer", "minimum": 1, "maximum": 8}}
                }
            }
        ]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "ui.js", b"export {}");
        append_file(&mut tar, "ui.js.build.json", br#"{"ui_kit":"1.0.0"}"#);
        append_file(&mut tar, "page.js", b"export {}");
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn native_contributions_reach_the_runtime_and_editors_are_checked_on_publish(
    pool: sqlx::PgPool,
) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    ExtensionInstaller::new(repository.clone(), store.clone())
        .install("test", &native_release_archive("acme.native"))
        .await
        .unwrap();
    for capability in ["client.blueprint_panel", "client.attribute_editor"] {
        repository
            .grant_extension("acme.native", "capability", capability)
            .await
            .unwrap();
    }
    repository.enable_extension("acme.native").await.unwrap();
    let contributions = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    let find = |id: &str| {
        contributions
            .iter()
            .find(|item| item.contribution_key == format!("acme.native:{id}"))
            .unwrap()
            .clone()
    };
    let summary = find("summary");
    assert_eq!(summary.rendering, Some(RenderingMode::Native));
    assert_eq!(summary.ui_kit.as_deref(), Some("1.0.0"));
    let page = find("page");
    assert_eq!(page.rendering, Some(RenderingMode::Frame));
    assert_eq!(page.ui_kit, None);
    let editor = find("formula");
    assert_eq!(editor.editor.as_ref().unwrap().value_types, vec!["string"]);

    let definition = |code: &str, field: &str, props: &str| {
        format!(
            r#"
format_version: 1
code: {code}
name: Editors
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    children:
      - type: field
        field: {field}
        editor:
          extension_id: acme.native
          id: formula
          version: 1
          props: {props}
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#
        )
    };
    repository
        .create_blueprint(CreateBlueprint {
            definition: definition("editors_valid", "title", "{rows: 3}"),
        })
        .await
        .unwrap();
    for (code, field, props, problem) in [
        ("editors_rows", "title", "{rows: 9}", "prop 'rows'"),
        ("editors_unknown", "title", "{size: 1}", "prop 'size'"),
        ("editors_number", "price", "{}", "not declared for number"),
    ] {
        let error = repository
            .create_blueprint(CreateBlueprint {
                definition: definition(code, field, props),
            })
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(problem), "{code}: {error}");
    }

    // Another extension's editor of the same ID does not satisfy the reference.
    let other_extension = definition("editors_other", "title", "{}")
        .replace("extension_id: acme.native", "extension_id: acme.other");
    let error = repository
        .create_blueprint(CreateBlueprint {
            definition: other_extension,
        })
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("acme.other:formula@1"), "{error}");

    // A development build replaces only the native Worker, and only on a
    // server with developer tools.
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let upload = client
        .put(format!("{base}/extensions/acme.native/dev-artifact"))
        .body("export const dev = 1;")
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::NOT_FOUND);
    server.abort();
    let (base, server) = start_server_with_config(pool, |state| {
        state.devtools_enabled = true;
        state.object_store = store.clone();
    })
    .await;
    let upload = client
        .put(format!("{base}/extensions/acme.native/dev-artifact"))
        .body("export const dev = 1;")
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::NO_CONTENT);
    let runtime: Value = client
        .get(format!("{base}/extensions/runtime"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let revision_of = |id: &str| {
        runtime["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
            .unwrap()["artifact_revision"]
            .clone()
    };
    assert!(revision_of("summary").is_string());
    assert!(revision_of("page").is_null());
    let served = client
        .get(format!("{base}/extensions/acme.native/summary/artifact"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        served.bytes().await.unwrap().as_ref(),
        b"export const dev = 1;"
    );
    let frame = client
        .get(format!("{base}/extensions/acme.native/page/artifact"))
        .send()
        .await
        .unwrap();
    assert_eq!(frame.bytes().await.unwrap().as_ref(), b"export {}");
    server.abort();
}

fn configuration_editor_archive(extension_id: &str) -> Vec<u8> {
    let manifest = serde_json::to_vec(&serde_json::json!({
        "manifest_version": 1,
        "name": "Configured",
        "version": "1.0.0",
        "description": "Configuration editor",
        "icons": {"48": "icon.png"},
        "attricat": {"id": extension_id, "host_api": "^1.0"},
        "permissions": ["client.blueprint_panel"],
        "configuration": {
            "version": 1,
            "schema": {"type": "object", "required": ["region"], "properties": {"region": {"type": "string"}}}
        },
        "artifacts": [
            {"id": "ui", "kind": "client_native", "path": "ui.js", "ui_kit": "^1.0"}
        ],
        "ui": [
            {"id": "summary", "version": 1, "kind": "panel", "artifact": "ui", "outlet": "blueprint_panel"},
            {
                "id": "settings",
                "version": 1,
                "kind": "panel",
                "artifact": "ui",
                "outlet": "extension_configuration",
                "title": "Settings"
            }
        ]
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "manifest.json", &manifest);
        append_file(&mut tar, "ui.js", b"export {}");
        append_file(&mut tar, "ui.js.build.json", br#"{"ui_kit":"1.0.0"}"#);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_configuration_editor_is_offered_in_any_state_and_never_at_runtime(pool: sqlx::PgPool) {
    let workspace = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let store = Arc::new(FakeObjectStore::available());
    let installer = ExtensionInstaller::new(repository.clone(), store.clone());
    installer
        .install("test", &configuration_editor_archive("acme.configured"))
        .await
        .unwrap();
    installer
        .install("test", &native_release_archive("acme.native"))
        .await
        .unwrap();

    // Installed, not granted, not configured (its schema requires `region`)
    // and disabled: the editor is still offered, with nothing granted.
    let editor = repository
        .extension_configuration_editor("acme.configured")
        .await
        .unwrap()
        .expect("a configuration editor");
    assert_eq!(editor.id, "settings");
    assert_eq!(editor.outlet, Some(UiOutlet::ExtensionConfiguration));
    assert_eq!(editor.rendering, Some(RenderingMode::Native));
    assert_eq!(editor.ui_kit.as_deref(), Some("1.0.0"));
    assert!(editor.capabilities.is_empty());
    assert_eq!(editor.configuration, serde_json::json!({}));
    assert!(editor.artifact_key.is_some());
    // An extension without one keeps the JSON editor.
    assert!(
        repository
            .extension_configuration_editor("acme.native")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        repository
            .extension_configuration_editor("acme.missing")
            .await
            .unwrap()
            .is_none()
    );

    // Enabled, it is still not part of the runtime list or its artifact route.
    repository
        .configure_extension("acme.configured", serde_json::json!({"region": "eu"}))
        .await
        .unwrap();
    repository
        .grant_extension("acme.configured", "capability", "client.blueprint_panel")
        .await
        .unwrap();
    repository
        .enable_extension("acme.configured")
        .await
        .unwrap();
    let runtime = repository
        .client_extension_contributions_for_blueprint(None)
        .await
        .unwrap();
    assert!(
        runtime
            .iter()
            .any(|item| item.contribution_key == "acme.configured:summary")
    );
    assert!(!runtime.iter().any(|item| item.id == "settings"));
    assert!(
        repository
            .client_extension_contribution("acme.configured", "settings")
            .await
            .is_err()
    );

    // A workspace that contains its extensions runs none of their code.
    repository
        .set_workspace_extensions_enabled(false)
        .await
        .unwrap();
    assert!(
        repository
            .extension_configuration_editor("acme.configured")
            .await
            .unwrap()
            .is_none()
    );
}

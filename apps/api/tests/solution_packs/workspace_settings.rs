//! Extension layout, Explore navigation and lexicon merged into workspace settings.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_merges_extension_layout_without_enabling_or_replacing_settings(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    install_layout_extension(&pool).await;
    sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
        .bind(workspace_id)
        .bind(json!({
            "theme":"dark",
            "extension_layout": {
                "version":1,
                "outlets": {
                    "blueprint_panel": {
                        "order":["other.extension:action"],
                        "hidden":[]
                    }
                }
            }
        }))
        .execute(&pool)
        .await
        .unwrap();

    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let inspected = inspect(&client, &base_url, archive_with_extension_layout()).await;
    assert_eq!(inspected.status(), StatusCode::OK);
    assert_eq!(
        inspected.json::<Value>().await.unwrap()["resources"]["workspace_settings"][0]["kind"],
        "extension_layout"
    );
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_extension_layout(),
        "layout",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ready"], true);
    let action = plan["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action["logical_key"] == "workspace/extension-layout")
        .unwrap();
    assert_eq!(action["action"], "append");

    let plan_id = Uuid::parse_str(plan["id"].as_str().unwrap()).unwrap();
    let application_id = Uuid::new_v4();
    let request_id = Uuid::new_v4();
    sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,diagnostic_code,diagnostic_message,mapping_snapshot) VALUES ($1,$2,$3,$4,$4,'local_archive','{\"side_loaded\":true}'::jsonb,$5,'attricat.extension-layout','1.0.0','draft','failed','step_failed','synthetic layout failure','[]'::jsonb)")
        .bind(application_id)
        .bind(workspace_id)
        .bind(plan_id)
        .bind(request_id)
        .bind("5".repeat(64))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO solution_pack_application_steps (application_id,workspace_id,position,plan_id,resource_kind,logical_key,target_id,target_code,target_version,state,diagnostic_code,diagnostic_message) SELECT $1,a.workspace_id,a.position,a.plan_id,a.resource_kind,a.logical_key,m.target_id,m.target_code,m.target_version,'failed','step_failed','synthetic layout failure' FROM solution_pack_plan_actions a JOIN solution_pack_plan_mappings m ON m.plan_id=a.plan_id AND m.logical_key=a.logical_key WHERE a.plan_id=$2 AND a.logical_key='workspace/extension-layout'")
        .bind(application_id)
        .bind(plan_id)
        .execute(&pool)
        .await
        .unwrap();

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    assert_eq!(
        application["steps"][0]["result_snapshot"]["outcome"],
        "appended"
    );
    let settings: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(settings["theme"], "dark");
    assert_eq!(
        settings["extension_layout"]["outlets"]["blueprint_panel"]["order"][0],
        "other.extension:action"
    );
    assert_eq!(
        settings["extension_layout"]["outlets"]["navigation"]["order"][0],
        "acme.layout:nav"
    );
    assert_eq!(
        settings["extension_layout"]["outlets"]["navigation"]["promoted"][0],
        "acme.layout:nav"
    );
    let state: String = sqlx::query_scalar(
        "SELECT state FROM extension_installations WHERE workspace_id=$1 AND extension_id='acme.layout'",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state, "disabled");

    let repeated = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn blueprint_view_extensions_apply_for_draft_and_publish_with_unavailable_extensions(
    pool: PgPool,
) {
    install_layout_extension(&pool).await;
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    for (prefix, publication, expected_status) in [
        ("layoutdraft", "draft", "draft"),
        ("layoutpublish", "publish", "published"),
    ] {
        let plan = create_plan_with_publication(
            &client,
            &base_url,
            archive_with_blueprint_view_extensions(),
            prefix,
            publication,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        assert_eq!(plan["ready"], true);
        let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
        assert_eq!(applied.status(), StatusCode::OK);
        let (status, definition): (String, String) = sqlx::query_as(
            "SELECT status,definition FROM blueprints WHERE workspace_id=$1 AND code=$2",
        )
        .bind(workspace_id)
        .bind(format!("{prefix}_product"))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, expected_status);
        // Entries for a disabled extension, or one the pack does not
        // install, stay in the definition until such an extension is enabled.
        assert!(definition.contains("acme.layout/action"));
        assert!(definition.contains("acme.later/assist"));
    }
    let installation_state: String = sqlx::query_scalar(
        "SELECT state FROM extension_installations WHERE workspace_id=$1 AND extension_id='acme.layout'",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(installation_state, "disabled");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn layout_apply_rejects_compatible_release_change_after_planning(pool: PgPool) {
    let prior_release_id = install_layout_extension(&pool).await;
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_extension_layout(),
        "layoutstale",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ready"], true);

    let replacement_release_id = Uuid::new_v4();
    sqlx::query("INSERT INTO installed_extension_releases (id,workspace_id,extension_id,version,manifest,manifest_sha256,source) SELECT $1,workspace_id,extension_id,'1.1.0',jsonb_set(manifest,'{version}','\"1.1.0\"'::jsonb),$2,source FROM installed_extension_releases WHERE id=$3")
        .bind(replacement_release_id)
        .bind("4".repeat(64))
        .bind(prior_release_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE extension_installations SET installed_release_id=$2 WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id)
        .bind(replacement_release_id)
        .execute(&pool)
        .await
        .unwrap();

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::CONFLICT);
    assert_eq!(
        applied.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );
    let layout: Option<Value> =
        sqlx::query_scalar("SELECT settings->'extension_layout' FROM workspaces WHERE id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(layout.is_none());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn layout_apply_rejects_malformed_current_layout_and_preserves_it(pool: PgPool) {
    install_layout_extension(&pool).await;
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_extension_layout(),
        "layoutmalformedapply",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ready"], true);
    let plan_id = Uuid::parse_str(plan["id"].as_str().unwrap()).unwrap();

    let malformed = json!({
        "theme": "dark",
        "extension_layout": {
            "version": 1,
            "outlets": {
                "navigation": {
                    "order": [],
                    "hidden": [],
                    "promoted": ["acme.layout:nav"]
                }
            }
        }
    });
    sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
        .bind(workspace_id)
        .bind(&malformed)
        .execute(&pool)
        .await
        .unwrap();

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::CONFLICT);
    assert_eq!(
        applied.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );
    let (state, diagnostic_code): (String, Option<String>) = sqlx::query_as(
        "SELECT state,diagnostic_code FROM solution_pack_applications WHERE plan_id=$1",
    )
    .bind(plan_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state, "invalid");
    assert_eq!(diagnostic_code.as_deref(), Some("plan_stale"));
    let preserved: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(preserved, malformed);

    let repeated = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(repeated.status(), StatusCode::CONFLICT);
    assert_eq!(
        repeated.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_application_invalid"
    );
    let application_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM solution_pack_applications WHERE plan_id=$1")
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(application_count, 1);
    let still_preserved: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(still_preserved, malformed);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn both_workspace_settings_plan_and_apply_in_either_manifest_order(pool: PgPool) {
    install_layout_extension(&pool).await;
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    for (index, extension_layout_first) in [false, true].into_iter().enumerate() {
        let plan_response = create_plan_with_publication(
            &client,
            &base_url,
            archive_with_both_workspace_settings(extension_layout_first),
            &format!("both{index}"),
            "publish",
        )
        .await;
        assert_eq!(plan_response.status(), StatusCode::CREATED);
        let plan = plan_response.json::<Value>().await.unwrap();
        assert_eq!(plan["ready"], true);
        let setting_keys = plan["actions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|action| action["resource_kind"] == "workspace_setting")
            .map(|action| action["logical_key"].as_str().unwrap())
            .collect::<BTreeSet<_>>();
        assert_eq!(
            setting_keys,
            BTreeSet::from(["workspace/explore-navigation", "workspace/extension-layout",])
        );
        let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
        assert_eq!(applied.status(), StatusCode::OK);
    }

    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let settings: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(settings["explore_navigation"].as_array().unwrap().len(), 2);
    assert_eq!(
        settings["extension_layout"]["outlets"]["navigation"]["order"],
        json!(["acme.layout:nav"])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn malformed_workspace_settings_root_fails_closed_before_layout_application(pool: PgPool) {
    install_layout_extension(&pool).await;
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    for (index, malformed) in [
        json!("scalar"),
        json!([]),
        json!({
            "extension_layout": {
                "version": 1,
                "outlets": {"navigation": {"order": []}}
            }
        }),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("UPDATE workspaces SET settings=$2 WHERE id=$1")
            .bind(workspace_id)
            .bind(malformed)
            .execute(&pool)
            .await
            .unwrap();
        let response = create_plan(
            &client,
            &base_url,
            archive_with_extension_layout(),
            &format!("malformed{index}"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let plan = response.json::<Value>().await.unwrap();
        assert_eq!(plan["ready"], false);
        assert_eq!(
            plan["actions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|action| action["logical_key"] == "workspace/extension-layout")
                .unwrap()["reason_code"],
            "invalid_current_extension_layout"
        );
        let apply = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
        assert_eq!(apply.status(), StatusCode::CONFLICT);
    }
    let applications: i64 =
        sqlx::query_scalar("SELECT count(*) FROM solution_pack_applications WHERE workspace_id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(applications, 0);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_appends_explore_navigation_and_preserves_unrelated_settings(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("UPDATE workspaces SET settings = '{\"theme\":\"dark\",\"explore_navigation\":[]}'::jsonb WHERE id=$1")
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    let inspected = inspect(&client, &base_url, archive_with_explore_navigation()).await;
    assert_eq!(inspected.status(), StatusCode::OK);
    let inspected = inspected.json::<Value>().await.unwrap();
    assert_eq!(
        inspected["resources"]["workspace_settings"][0]["entry_count"],
        1
    );

    let plan = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_explore_navigation(),
        "nav",
        "publish",
    )
    .await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    assert_eq!(plan["ready"], true);
    assert_eq!(
        plan["actions"].as_array().unwrap().last().unwrap()["action"],
        "append"
    );

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    assert_eq!(application["state"], "completed");
    let navigation_step = application["steps"].as_array().unwrap().last().unwrap();
    assert_eq!(navigation_step["resource_kind"], "workspace_setting");
    assert_eq!(navigation_step["result_snapshot"]["outcome"], "appended");
    let settings: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(settings["theme"], "dark");
    assert_eq!(
        settings["explore_navigation"][0]["blueprint_code"],
        "nav_product"
    );

    let repeated = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let entry_count: i32 = sqlx::query_scalar(
        "SELECT jsonb_array_length(settings->'explore_navigation') FROM workspaces WHERE id=$1",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(entry_count, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_declares_pack_navigation_sections_after_the_workspace_ones(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("UPDATE workspaces SET settings = '{\"explore_navigation\":[],\"explore_navigation_sections\":[\"Operations\"]}'::jsonb WHERE id=$1")
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let archive = || {
        archive_with_navigation_document(json!({
            "format_version": 1,
            "kind": "explore_navigation",
            "sections": ["Catalog"],
            "entries": [{"blueprint": "blueprints/product", "section": "Catalog"}],
        }))
    };

    let plan = create_plan_with_publication(&client, &base_url, archive(), "nav", "publish").await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    let action = plan["actions"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(action["action"], "append");
    assert_eq!(action["summary"]["entries"][0]["section"], "Catalog");

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let settings: Value = sqlx::query_scalar("SELECT settings FROM workspaces WHERE id=$1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        settings["explore_navigation_sections"],
        json!(["Operations", "Catalog"])
    );
    assert_eq!(
        settings["explore_navigation"],
        json!([{"blueprint_code": "nav_product", "section": "Catalog"}])
    );

    // The workspace moves the shortcut; the pack's section no longer holds,
    // so planning again reports the conflict instead of moving it back.
    let configured = json!({
        "explore_navigation": [{"blueprint_code": "nav_product", "section": "Operations"}],
        "sections": ["Operations", "Catalog"],
    });
    let moved = client
        .put(format!("{base_url}/workspace/navigation"))
        .json(&configured)
        .send()
        .await
        .unwrap();
    assert!(moved.status().is_success(), "{}", moved.status());
    let replanned = create_plan_with_publication(&client, &base_url, archive(), "nav", "publish")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let action = replanned["actions"].as_array().unwrap().last().unwrap();
    assert_eq!(action["action"], "conflict");
    assert_eq!(action["reason_code"], "section_mismatch");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn malformed_or_duplicate_existing_navigation_is_conflict_and_is_preserved(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    for (index, navigation) in [
        json!({"malformed": true}),
        json!([
            {"blueprint_code":"nav_product"},
            {"blueprint_code":"nav_product","visible_to_role_codes":["viewer"]}
        ]),
        json!([{"blueprint_code":"legacy","legacy_label":"preserve me"}]),
    ]
    .into_iter()
    .enumerate()
    {
        let settings = json!({"theme":"dark", "explore_navigation":navigation});
        sqlx::query("UPDATE workspaces SET settings=$1 WHERE id=$2")
            .bind(&settings)
            .bind(workspace_id)
            .execute(&pool)
            .await
            .unwrap();
        let before: String = sqlx::query_scalar(
            "SELECT (settings->'explore_navigation')::text FROM workspaces WHERE id=$1",
        )
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let plan = create_plan_with_publication(
            &client,
            &base_url,
            archive_with_explore_navigation(),
            &format!("nav{index}"),
            "publish",
        )
        .await;
        assert_eq!(plan.status(), StatusCode::CREATED);
        let plan = plan.json::<Value>().await.unwrap();
        assert_eq!(plan["ready"], false);
        let setting_action = plan["actions"].as_array().unwrap().last().unwrap();
        assert_eq!(setting_action["action"], "conflict");
        assert_eq!(setting_action["reason_code"], "invalid_current_navigation");
        let apply = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
        assert_eq!(apply.status(), StatusCode::CONFLICT);

        let after: String = sqlx::query_scalar(
            "SELECT (settings->'explore_navigation')::text FROM workspaces WHERE id=$1",
        )
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(after, before);
    }
    server.abort();
}

/// Waits until `count` sessions of the test database wait on a lock, so a
/// race starts its writers in a known order.
async fn wait_for_lock_waiters(pool: &PgPool, count: i64) {
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting >= count {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_ordinary_navigation_replacement_and_pack_append_do_not_lose_updates(
    pool: PgPool,
) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let seed =
        create_plan_with_publication(&client, &base_url, valid_archive(), "ordinary", "publish")
            .await
            .json::<Value>()
            .await
            .unwrap();
    assert_eq!(
        apply_plan(&client, &base_url, seed["id"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    let plan = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_explore_navigation(),
        "race",
        "publish",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();

    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(workspace_id)
        .fetch_one(&mut *blocker)
        .await
        .unwrap();
    let ordinary_client = client.clone();
    let ordinary_url = base_url.clone();
    let ordinary = tokio::spawn(async move {
        ordinary_client
            .put(format!("{ordinary_url}/workspace/navigation"))
            .json(&json!({"explore_navigation":[{"blueprint_code":"ordinary_product"}]}))
            .send()
            .await
            .unwrap()
    });
    wait_for_lock_waiters(&pool, 1).await;
    let apply_client = client.clone();
    let apply_url = base_url.clone();
    let plan_id = plan["id"].as_str().unwrap().to_owned();
    let apply = tokio::spawn(async move { apply_plan(&apply_client, &apply_url, &plan_id).await });
    wait_for_lock_waiters(&pool, 2).await;
    blocker.commit().await.unwrap();

    assert_eq!(ordinary.await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(apply.await.unwrap().status(), StatusCode::OK);
    let navigation: Value =
        sqlx::query_scalar("SELECT settings->'explore_navigation' FROM workspaces WHERE id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        navigation,
        json!([
            {"blueprint_code":"ordinary_product"},
            {"blueprint_code":"race_product"}
        ])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_ordinary_layout_replacement_and_pack_append_do_not_lose_updates(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    install_layout_extension(&pool).await;
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_extension_layout(),
        "layoutrace",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ready"], true);

    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(workspace_id)
        .fetch_one(&mut *blocker)
        .await
        .unwrap();
    // The test pool is small and the server's workers share it.
    let racers = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let ordinary_repository =
        AttricatRepository::new(racers, Uuid::from_u128(0x00000000000040008000000000000002));
    let ordinary = tokio::spawn(async move {
        ordinary_repository
            .update_workspace_extension_layout(json!({
                "version":1,
                "outlets": {
                    "blueprint_panel": {
                        "order":["other.extension:action"],
                        "hidden":[]
                    }
                }
            }))
            .await
    });
    wait_for_lock_waiters(&pool, 1).await;
    let apply_client = client.clone();
    let apply_url = base_url.clone();
    let plan_id = plan["id"].as_str().unwrap().to_owned();
    let apply = tokio::spawn(async move { apply_plan(&apply_client, &apply_url, &plan_id).await });
    wait_for_lock_waiters(&pool, 2).await;
    blocker.commit().await.unwrap();

    ordinary.await.unwrap().unwrap();
    assert_eq!(apply.await.unwrap().status(), StatusCode::OK);
    let layout: Value =
        sqlx::query_scalar("SELECT settings->'extension_layout' FROM workspaces WHERE id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        layout["outlets"]["blueprint_panel"]["order"],
        json!(["other.extension:action"])
    );
    assert_eq!(
        layout["outlets"]["navigation"]["order"],
        json!(["acme.layout:nav"])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn satisfied_navigation_step_is_durable_and_visibility_change_is_stale(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    let seed =
        create_plan_with_publication(&client, &base_url, valid_archive(), "satisfied", "publish")
            .await
            .json::<Value>()
            .await
            .unwrap();
    assert_eq!(
        apply_plan(&client, &base_url, seed["id"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{explore_navigation}',$1::jsonb,true) WHERE id=$2")
        .bind(json!([{"blueprint_code":"satisfied_product"}]))
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let satisfied = create_plan_with_maps(
        &client,
        &base_url,
        archive_with_explore_navigation(),
        "satisfied",
        "publish",
        &[("blueprints/product", "satisfied_product")],
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(satisfied["ready"], true, "{satisfied}");
    assert_eq!(
        satisfied["actions"].as_array().unwrap().last().unwrap()["action"],
        "satisfied"
    );
    let applied = apply_plan(&client, &base_url, satisfied["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied = applied.json::<Value>().await.unwrap();
    let setting_step = applied["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["resource_kind"] == "workspace_setting")
        .unwrap();
    assert_eq!(setting_step["result_snapshot"]["outcome"], "satisfied");

    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{explore_navigation}','[]'::jsonb,true) WHERE id=$1")
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let stale = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_explore_navigation(),
        "stalevis",
        "publish",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{explore_navigation}',$1::jsonb,true) WHERE id=$2")
        .bind(json!([{"blueprint_code":"stalevis_product","visible_to_role_codes":["viewer"]}]))
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let response = apply_plan(&client, &base_url, stale["id"].as_str().unwrap()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicate_system_and_workspace_role_codes_remain_valid_for_navigation(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO roles (id,code,workspace_id,is_system) VALUES ($1,'viewer',$2,false)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_explore_navigation_roles(&["viewer"]),
        "roles",
        "publish",
    )
    .await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    assert_eq!(plan["ready"], true);
    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let roles: Value = sqlx::query_scalar(
        "SELECT settings->'explore_navigation'->0->'visible_to_role_codes' FROM workspaces WHERE id=$1",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(roles, json!(["viewer"]));
    server.abort();
}

pub(crate) fn archive_with_lexicon() -> Vec<u8> {
    let lexicon = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "lexicon",
        "languages": [
            {"language": "pl", "entries": [
                {"key": "Product", "plural_category": "one", "text": "Produkt"},
                {"key": "Price", "text": "Cena"},
            ]},
        ],
    }))
    .unwrap();
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1,
        "id": "attricat.lexicon",
        "name": "Lexicon",
        "version": "1.0.0",
        "description": "Polish labels",
        "attricat": {"host_api": "^1.0"},
        "resources": {
            "workspace_settings": [{
                "key": "workspace/lexicon",
                "path": "workspace/lexicon.json",
                "required": false,
                "sha256": digest(&lexicon)
            }]
        }
    }))
    .unwrap();
    let mut tar_bytes = Vec::new();
    {
        let mut tar = tar::Builder::new(&mut tar_bytes);
        append_file(&mut tar, "solution-pack.json", &manifest);
        append_file(&mut tar, "workspace/lexicon.json", &lexicon);
        tar.finish().unwrap();
    }
    zstd::stream::encode_all(Cursor::new(tar_bytes), 0).unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_adds_pack_lexicon_entries_without_overriding_workspace_entries(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let entries_url = format!("{base_url}/lexicon/entries");
    let overridden = client
        .put(&entries_url)
        .json(
            &json!({"key": "Product", "language": "pl", "plural_category": "one", "text": "Towar"}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(overridden.status(), StatusCode::OK);

    let inspected = inspect(&client, &base_url, archive_with_lexicon()).await;
    assert_eq!(inspected.status(), StatusCode::OK);
    let inspected = inspected.json::<Value>().await.unwrap();
    assert_eq!(
        inspected["resources"]["workspace_settings"][0]["kind"],
        "lexicon"
    );
    assert_eq!(
        inspected["resources"]["workspace_settings"][0]["entry_count"],
        2
    );

    let plan = create_plan(&client, &base_url, archive_with_lexicon(), "lex").await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    assert_eq!(plan["ready"], true);
    let action = plan["actions"].as_array().unwrap().last().unwrap();
    assert_eq!(action["action"], "append");
    assert_eq!(action["summary"]["languages"], json!(["pl"]));

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    assert_eq!(application["state"], "completed");
    let step = application["steps"].as_array().unwrap().last().unwrap();
    assert_eq!(step["result_snapshot"]["setting"], "lexicon");
    assert_eq!(step["result_snapshot"]["written_count"], 1);

    let listed: Value = client
        .get(&entries_url)
        .query(&[("language", "pl")])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let summary: Vec<_> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["key"].as_str().unwrap().to_owned(),
                entry["text"].as_str().unwrap().to_owned(),
                entry["source"].as_str().unwrap().to_owned(),
                entry["solution_pack_id"].clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "Price".to_owned(),
                "Cena".to_owned(),
                "solution_pack".to_owned(),
                json!("attricat.lexicon")
            ),
            (
                "Product".to_owned(),
                "Towar".to_owned(),
                "workspace".to_owned(),
                Value::Null
            ),
        ]
    );

    let repeated = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM lexicon_entries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    server.abort();
}

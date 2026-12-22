//! Pack guidance and checks: persistence, reruns and predicate evaluation.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn guidance_and_checks_persist_and_reruns_are_informational_and_immutable(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let inspection = inspect(&client, &base_url, archive_with_guidance_and_checks()).await;
    assert_eq!(inspection.status(), StatusCode::OK);
    let inspection = inspection.json::<Value>().await.unwrap();
    assert_eq!(inspection["guidance"]["readme_bytes"], 46);
    assert_eq!(inspection["guidance"]["setup_checklist_items"], 1);
    assert_eq!(
        inspection["guidance"]["checks"][0]["predicate_type"],
        "blueprint_published"
    );
    assert!(inspection.to_string().find("blueprints/product").is_some());

    let plan_response = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_guidance_and_checks(),
        "guided",
        "publish",
    )
    .await;
    assert_eq!(plan_response.status(), StatusCode::CREATED);
    let plan = plan_response.json::<Value>().await.unwrap();
    assert_eq!(
        plan["readme_markdown"],
        "# Guided setup\n\nSee [publishing](#publishing)."
    );
    assert_eq!(plan["checks"][0]["predicate_type"], "blueprint_published");
    assert!(plan.get("predicate").is_none());

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    let application_id = application["id"].as_str().unwrap();
    let first_run_id = application["latest_check_run"]["id"].as_str().unwrap();
    assert_eq!(application["latest_check_run"]["passed_count"], 1);
    assert_eq!(application["state"], "completed");
    let checks_url = format!("{base_url}/solution-packs/applications/{application_id}/checks");
    assert_eq!(
        client
            .post(&checks_url)
            .body("{}")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for query in [
        "limit=0".to_owned(),
        "limit=101".to_owned(),
        format!("cursor={}", page_cursor(&json!(10001))),
    ] {
        assert_eq!(
            client
                .get(format!("{checks_url}?{query}"))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1"
        )
        .bind(application_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );

    sqlx::query(
        "UPDATE blueprints SET status='draft' WHERE workspace_id=$1 AND code='guided_product'",
    )
    .bind(Uuid::from_u128(0x00000000000040008000000000000002))
    .execute(&pool)
    .await
    .unwrap();
    let rerun = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(rerun.status(), StatusCode::CREATED);
    let rerun = rerun.json::<Value>().await.unwrap();
    assert_eq!(rerun["failed_count"], 1);
    assert_eq!(rerun["results"][0]["passed"], false);
    assert_eq!(rerun["results"][0]["reason_code"], "not_published");
    assert_eq!(
        rerun["results"][0]["evidence"],
        json!({"blueprint_code":"guided_product"})
    );

    let original = client
        .get(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks/{first_run_id}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(original.status(), StatusCode::OK);
    assert_eq!(
        original.json::<Value>().await.unwrap()["results"][0]["passed"],
        true
    );
    let history = client
        .get(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks?limit=2"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(history.status(), StatusCode::OK);
    assert_eq!(
        history.json::<Value>().await.unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1"
        )
        .bind(application_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );
    let (concurrent_first, concurrent_second) = tokio::join!(
        client.post(&checks_url).send(),
        client.post(&checks_url).send()
    );
    let concurrent_first = concurrent_first.unwrap();
    let concurrent_second = concurrent_second.unwrap();
    assert_eq!(concurrent_first.status(), StatusCode::CREATED);
    assert_eq!(concurrent_second.status(), StatusCode::CREATED);
    let concurrent_first = concurrent_first.json::<Value>().await.unwrap();
    let concurrent_second = concurrent_second.json::<Value>().await.unwrap();
    assert_ne!(concurrent_first["id"], concurrent_second["id"]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1"
        )
        .bind(application_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        4
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn near_limit_checklist_persists_without_null_optional_checks(pool: PgPool) {
    let items = (0..16)
        .map(|position| {
            json!({
                "key":format!("checklist/item_{position}"),
                "title":format!("Item {position}"),
                "markdown":"x".repeat(4000)
            })
        })
        .collect::<Vec<_>>();
    let checklist = serde_json::to_vec(&json!({"format_version":1,"items":items})).unwrap();
    assert!(checklist.len() > 64_000 && checklist.len() <= 65_536);
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let plan_response = create_plan(
        &client,
        &base_url,
        archive_with_checklist(&checklist),
        "bounded",
    )
    .await;
    assert_eq!(plan_response.status(), StatusCode::CREATED);
    let plan = plan_response.json::<Value>().await.unwrap();
    assert!(plan["setup_checklist"]["items"][0].get("check").is_none());
    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    assert!(
        application["setup_checklist"]["items"][0]
            .get("check")
            .is_none()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn all_check_predicates_evaluate_current_state_and_fail_closed_atomically(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let release_id = install_layout_extension(&pool).await;
    sqlx::query("UPDATE extension_installations SET state='enabled',configuration=$2 WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id)
        .bind(json!({"nested":{"enabled":true,"extra":"safe"},"list":[1,2],"unrelated":true}))
        .execute(&pool).await.unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_all_checks(),
        "all",
        "publish",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ready"], true);
    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    let application_id = application["id"].as_str().unwrap();
    let initial_run_id = application["latest_check_run"]["id"].as_str().unwrap();
    let initial = client
        .get(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks/{initial_run_id}"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(initial["total_count"], 6);
    assert_eq!(initial["passed_count"], 6);
    assert!(!initial.to_string().contains("safe"));
    assert!(!initial.to_string().contains("unrelated"));

    sqlx::query("UPDATE workspaces SET extensions_enabled=false WHERE id=$1")
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    let disabled = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let enabled_result = disabled["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/enabled")
        .unwrap();
    assert_eq!(enabled_result["passed"], false);
    assert_eq!(
        enabled_result["reason_code"],
        "workspace_extensions_disabled"
    );
    assert_eq!(disabled["failed_count"], 1);
    sqlx::query("UPDATE workspaces SET extensions_enabled=true WHERE id=$1")
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();

    let original_navigation: Value =
        sqlx::query_scalar("SELECT settings->'explore_navigation' FROM workspaces WHERE id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{explore_navigation}','{}'::jsonb,true) WHERE id=$1")
        .bind(workspace_id).execute(&pool).await.unwrap();
    let malformed_navigation = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let navigation_result = malformed_navigation["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/navigation")
        .unwrap();
    assert_eq!(navigation_result["passed"], false);
    assert_eq!(
        navigation_result["reason_code"],
        "invalid_workspace_navigation"
    );
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{explore_navigation}',$2,true) WHERE id=$1")
        .bind(workspace_id).bind(original_navigation).execute(&pool).await.unwrap();

    sqlx::query("UPDATE extension_installations SET configuration=$2 WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id)
        .bind(json!({"nested":{"enabled":false},"list":[1,2]}))
        .execute(&pool).await.unwrap();
    let mismatch = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let configuration_result = mismatch["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/configured")
        .unwrap();
    assert_eq!(configuration_result["passed"], false);
    assert_eq!(
        configuration_result["reason_code"],
        "configuration_mismatch"
    );

    let original_layout: Value =
        sqlx::query_scalar("SELECT settings->'extension_layout' FROM workspaces WHERE id=$1")
            .bind(workspace_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{extension_layout}','[]'::jsonb,true) WHERE id=$1")
        .bind(workspace_id).execute(&pool).await.unwrap();
    let malformed_layout = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let layout_result = malformed_layout["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/layout")
        .unwrap();
    assert_eq!(layout_result["passed"], false);
    assert_eq!(layout_result["reason_code"], "placement_mismatch");
    sqlx::query("UPDATE workspaces SET settings=jsonb_set(settings,'{extension_layout}',$2,true) WHERE id=$1")
        .bind(workspace_id).bind(original_layout).execute(&pool).await.unwrap();

    sqlx::query("UPDATE extension_installations SET state='quarantined' WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id).execute(&pool).await.unwrap();
    let quarantined = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let installed_result = quarantined["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/installed")
        .unwrap();
    assert_eq!(installed_result["passed"], false);
    assert_eq!(installed_result["reason_code"], "quarantined");
    sqlx::query("UPDATE extension_installations SET state='enabled' WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id).execute(&pool).await.unwrap();

    let incompatible_release_id = Uuid::new_v4();
    sqlx::query("INSERT INTO installed_extension_releases (id,workspace_id,extension_id,version,manifest,manifest_sha256,source) SELECT $1,workspace_id,extension_id,'2.0.0',jsonb_set(manifest,'{version}','\"2.0.0\"'::jsonb),$2,source FROM installed_extension_releases WHERE id=$3")
        .bind(incompatible_release_id).bind("9".repeat(64)).bind(release_id)
        .execute(&pool).await.unwrap();
    sqlx::query("UPDATE extension_installations SET installed_release_id=$2 WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id).bind(incompatible_release_id).execute(&pool).await.unwrap();
    let incompatible = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let installed_result = incompatible["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["key"] == "checks/installed")
        .unwrap();
    assert_eq!(installed_result["passed"], false);
    assert_eq!(installed_result["reason_code"], "incompatible_version");
    sqlx::query("UPDATE extension_installations SET installed_release_id=$2 WHERE workspace_id=$1 AND extension_id='acme.layout'")
        .bind(workspace_id).bind(release_id).execute(&pool).await.unwrap();

    let runs_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1")
            .bind(application_id.parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    let results_before: i64 = sqlx::query_scalar("SELECT count(*) FROM solution_pack_check_results WHERE run_id IN (SELECT id FROM solution_pack_check_runs WHERE application_id=$1)")
        .bind(application_id.parse::<Uuid>().unwrap()).fetch_one(&pool).await.unwrap();
    let audits_before: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE target->>'type'='solution_pack_check_run' AND target->>'application_id'=$1")
        .bind(application_id).fetch_one(&pool).await.unwrap();
    sqlx::query("UPDATE solution_pack_application_check_definitions SET predicate=$2 WHERE application_id=$1 AND position=0")
        .bind(application_id.parse::<Uuid>().unwrap())
        .bind(json!({"type":"unknown"}))
        .execute(&pool).await.unwrap();
    let failed = client
        .post(format!(
            "{base_url}/solution-packs/applications/{application_id}/checks"
        ))
        .send()
        .await
        .unwrap();
    assert!(!failed.status().is_success());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1"
        )
        .bind(application_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        runs_before
    );
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM solution_pack_check_results WHERE run_id IN (SELECT id FROM solution_pack_check_runs WHERE application_id=$1)")
        .bind(application_id.parse::<Uuid>().unwrap()).fetch_one(&pool).await.unwrap(), results_before);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_events WHERE target->>'type'='solution_pack_check_run' AND target->>'application_id'=$1")
        .bind(application_id).fetch_one(&pool).await.unwrap(), audits_before);

    server.abort();
}

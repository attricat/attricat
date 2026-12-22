//! Applying plans: dependency order, drafts, staleness, concurrency and retries.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_runs_reverse_declared_dependencies_in_dependency_order(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_reverse_order_dependency(),
        "ordered",
    )
    .await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    let logical_keys = |entries: &Value| {
        entries
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["logical_key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    // The category is declared after the product that depends on it.
    assert_eq!(
        logical_keys(&plan["actions"]),
        ["blueprints/category", "blueprints/product"]
    );
    assert_eq!(
        apply_plan(&client, &base_url, plan["id"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_publishes_default_from_targets_before_their_owner(pool: PgPool) {
    // `order_line` sorts before the `product` its default_from reads, and
    // `service` does not declare the leaf at all.
    const ORDER_LINE: &[u8] = br#"format_version: 1
code: order_line
name: Order line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: item
    value_type: relationship
    target_blueprints: [blueprints/product, blueprints/service]
    cardinality: one
  - code: unit_price_net
    value_type: number
    default_from: item.sale_price_net
"#;
    const PRODUCT: &[u8] = br#"format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: sale_price_net
    value_type: number
"#;
    const SERVICE: &[u8] = br#"format_version: 1
code: service
name: Service
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let archive = release_archive(
        "attricat.defaults",
        "1.0.0",
        &[
            ("blueprints/order_line", ORDER_LINE),
            ("blueprints/product", PRODUCT),
            ("blueprints/service", SERVICE),
        ],
    );
    let plan =
        create_plan_with_publication(&client, &base_url, archive, "defaults", "publish").await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    assert_eq!(plan["ready"], true);
    let order = plan["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| action["logical_key"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(order.last(), Some(&"blueprints/order_line"), "{order:?}");

    let applied = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let application = applied.json::<Value>().await.unwrap();
    assert_eq!(application["state"], "completed", "{application}");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_creates_draft_blueprint_once_with_safe_history(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(&client, &base_url, valid_archive(), "starter").await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    assert_eq!(plan["ready"], true);
    let plan_id = plan["id"].as_str().unwrap();

    let applied = apply_plan(&client, &base_url, plan_id).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let text = applied.text().await.unwrap();
    assert!(!text.contains("BLUEPRINT_SOURCE_SECRET"));
    assert!(!text.contains("definition"));
    assert!(!text.contains("normalized_payload"));
    let application: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(application["state"], "completed");
    assert_eq!(application["mapping_snapshot"].as_array().unwrap().len(), 1);
    assert_eq!(application["steps"].as_array().unwrap().len(), 1);
    assert_eq!(application["steps"][0]["resource_kind"], "blueprint");
    assert_eq!(
        application["steps"][0]["result_snapshot"]["status"],
        "draft"
    );

    let repeated = apply_plan(&client, &base_url, plan_id).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    assert_eq!(
        repeated.json::<Value>().await.unwrap()["id"],
        application["id"]
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM blueprints WHERE code='starter_product'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_applications WHERE plan_id=$1"
        )
        .bind(plan_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    let application_id = application["id"].as_str().unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE target->>'application_id'=$1"
        )
        .bind(application_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1 AND trigger='post_apply'"
        )
        .bind(application_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE target->>'id'=$1 AND target->>'type'='solution_pack_application'"
        )
        .bind(application_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );

    let listed = client
        .get(format!("{base_url}/solution-packs/applications"))
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed_text = listed.text().await.unwrap();
    assert!(!listed_text.contains("BLUEPRINT_SOURCE_SECRET"));
    assert!(!listed_text.contains("normalized_payload"));
    let listed: Value = serde_json::from_str(&listed_text).unwrap();
    assert_eq!(listed["items"][0]["id"], application["id"]);
    assert!(listed["items"][0].get("steps").is_none());
    assert!(listed["items"][0].get("mapping_snapshot").is_none());
    let shown = client
        .get(format!(
            "{base_url}/solution-packs/applications/{}",
            application["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(shown.status(), StatusCode::OK);
    let shown_text = shown.text().await.unwrap();
    assert!(!shown_text.contains("BLUEPRINT_SOURCE_SECRET"));
    assert!(!shown_text.contains("normalized_payload"));
    assert_eq!(
        serde_json::from_str::<Value>(&shown_text).unwrap()["steps"],
        application["steps"]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn application_read_contract_rejects_bad_inputs_and_keeps_max_pages_compact(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    for query in [
        "limit=0".to_owned(),
        "limit=101".to_owned(),
        format!("cursor={}", page_cursor(&json!(-1))),
        format!("cursor={}", page_cursor(&json!(10001))),
    ] {
        let response = client
            .get(format!("{base_url}/solution-packs/applications?{query}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"]["code"],
            "invalid_input"
        );
    }
    for path in [
        "/solution-packs/plans/not-a-uuid",
        "/solution-packs/applications/not-a-uuid",
    ] {
        let response = client
            .get(format!("{base_url}{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"]["code"],
            "bad_request"
        );
    }

    let mappings = (0..192)
        .map(|index| {
            json!({
                "position": index,
                "resource_kind": "blueprint",
                "logical_key": format!("resources/{index:03}_{}", "x".repeat(96)),
                "target_id": Uuid::new_v4(),
                "target_code": format!("target_{index:03}_{}", "x".repeat(32)),
                "target_version": Some(1),
                "mapping_kind": "create"
            })
        })
        .collect::<Vec<_>>();
    let mapping_snapshot = serde_json::to_value(mappings).unwrap();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    for index in 0..100 {
        let plan_id = Uuid::new_v4();
        sqlx::query("INSERT INTO solution_pack_plans (id,workspace_id,source_kind,source_metadata,archive_sha256,manifest_version,pack_id,pack_name,pack_version,pack_description,host_api,prefix,blueprint_publication,ready,expires_at) VALUES ($1,$2,'local_archive','{\"side_loaded\":true}'::jsonb,$3,1,$4,'Page fixture','1.0.0','Page fixture','^1.0',$5,'draft',true,clock_timestamp() + interval '24 hours')")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(format!("{index:064x}"))
            .bind(format!("attricat.page.{index}"))
            .bind(format!("page_{index}"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO solution_pack_applications (id,workspace_id,plan_id,request_id,correlation_id,source_kind,source_metadata,archive_sha256,pack_id,pack_version,blueprint_publication,state,mapping_snapshot) VALUES ($1,$2,$3,$4,$4,'local_archive','{\"side_loaded\":true}'::jsonb,$5,$6,'1.0.0','draft','running',$7)")
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(plan_id)
            .bind(Uuid::new_v4())
            .bind(format!("{index:064x}"))
            .bind(format!("attricat.page.{index}"))
            .bind(&mapping_snapshot)
            .execute(&pool)
            .await
            .unwrap();
    }

    let response = client
        .get(format!("{base_url}/solution-packs/applications?limit=100"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.bytes().await.unwrap();
    assert!(bytes.len() < 1024 * 1024);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["items"].as_array().unwrap().len(), 100);
    assert!(body["items"].as_array().unwrap().iter().all(|application| {
        application.get("mapping_snapshot").is_none()
            && application.get("steps").is_none()
            && application.get("normalized_payload").is_none()
    }));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn apply_respects_publish_and_rejects_expired_blocked_and_stale_plans(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    let published_plan =
        create_plan_with_publication(&client, &base_url, valid_archive(), "published", "publish")
            .await
            .json::<Value>()
            .await
            .unwrap();
    let published_id = published_plan["id"].as_str().unwrap();
    let published = apply_plan(&client, &base_url, published_id).await;
    assert_eq!(published.status(), StatusCode::OK);
    let published = published.json::<Value>().await.unwrap();
    assert_eq!(
        published["steps"][0]["result_snapshot"]["status"],
        "published"
    );
    assert_eq!(published["mapping_snapshot"].as_array().unwrap().len(), 1);
    assert_eq!(
        published["mapping_snapshot"][0]["logical_key"],
        "blueprints/product"
    );

    let expired = create_plan(&client, &base_url, valid_archive(), "expired")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let expired_id = expired["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    sqlx::query("UPDATE solution_pack_plans SET expires_at=created_at + interval '1 millisecond' WHERE id=$1")
        .bind(expired_id).execute(&pool).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    let response = apply_plan(&client, &base_url, &expired_id.to_string()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_expired"
    );

    let blocked = create_plan(&client, &base_url, valid_archive(), "published")
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(blocked["ready"], false);
    let response = apply_plan(&client, &base_url, blocked["id"].as_str().unwrap()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_not_ready"
    );

    let stale = create_plan(&client, &base_url, valid_archive(), "stale")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let created = client.post(format!("{base_url}/blueprints")).json(&json!({"definition": std::str::from_utf8(PRODUCT_BLUEPRINT).unwrap().replace("code: product", "code: stale_product")})).send().await.unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let response = apply_plan(&client, &base_url, stale["id"].as_str().unwrap()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );
    let invalid = apply_plan(&client, &base_url, stale["id"].as_str().unwrap()).await;
    assert_eq!(invalid.status(), StatusCode::CONFLICT);
    assert_eq!(
        invalid.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_application_invalid"
    );

    let cross_blueprint = create_plan(&client, &base_url, valid_archive(), "crossblue")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let created = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code": "crossblue_product", "data": {}}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let response = apply_plan(&client, &base_url, cross_blueprint["id"].as_str().unwrap()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn cross_kind_target_created_while_a_step_is_executing_invalidates_the_application(
    pool: PgPool,
) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(&client, &base_url, valid_archive(), "racing")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let plan_id = plan["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let (target_id, target_code): (Uuid, String) = sqlx::query_as(
        "SELECT target_id,target_code FROM solution_pack_plan_mappings WHERE plan_id=$1 AND logical_key='blueprints/product'",
    )
    .bind(plan_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let default_context: Uuid = sqlx::query_scalar(
        "SELECT id FROM attribute_contexts WHERE workspace_id=$1 AND code='default'",
    )
    .bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();

    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE attribute_contexts IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let apply_client = client.clone();
    let apply_url = base_url.clone();
    let apply =
        tokio::spawn(
            async move { apply_plan(&apply_client, &apply_url, &plan_id.to_string()).await },
        );
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    sqlx::query("INSERT INTO attribute_contexts (id,workspace_id,code,data,parent_id) VALUES ($1,$2,$3,'{}'::jsonb,$4)")
        .bind(target_id)
        .bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap())
        .bind(&target_code)
        .bind(default_context)
        .execute(&mut *blocker)
        .await
        .unwrap();
    blocker.commit().await.unwrap();

    let response = apply.await.unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "solution_pack_plan_stale"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM solution_pack_applications WHERE plan_id=$1"
        )
        .bind(plan_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        "invalid"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_apply_requests_converge_without_duplicate_resources(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(
        &client,
        &base_url,
        archive_with_guidance_and_checks(),
        "parallel",
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let plan_id = plan["id"].as_str().unwrap().to_owned();
    let (first, second) = tokio::join!(
        apply_plan(&client, &base_url, &plan_id),
        apply_plan(&client, &base_url, &plan_id)
    );
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(second.status(), StatusCode::OK);
    let first = first.json::<Value>().await.unwrap();
    let second = second.json::<Value>().await.unwrap();
    assert_eq!(first["id"], second["id"]);
    assert_eq!(first["state"], "completed");
    assert_eq!(second["state"], "completed");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM solution_pack_check_runs WHERE application_id=$1 AND trigger='post_apply'")
            .bind(first["id"].as_str().unwrap().parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM solution_pack_check_results WHERE run_id=(SELECT id FROM solution_pack_check_runs WHERE application_id=$1 AND trigger='post_apply')")
            .bind(first["id"].as_str().unwrap().parse::<Uuid>().unwrap())
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM blueprints WHERE code='parallel_product'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn failed_step_is_durable_and_retry_resumes_without_duplicate_completed_resources(
    pool: PgPool,
) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(&client, &base_url, archive_with_two_blueprints(), "resume")
        .await
        .json::<Value>()
        .await
        .unwrap();
    let plan_id = plan["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    // A constraint the product insert violates makes its step fail as an
    // ordinary error without touching the reviewed plan evidence.
    sqlx::query("ALTER TABLE blueprints ADD CONSTRAINT test_block_resume_product CHECK (code IS DISTINCT FROM 'resume_product') NOT VALID")
        .execute(&pool)
        .await
        .unwrap();

    let failed = apply_plan(&client, &base_url, &plan_id.to_string()).await;
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM solution_pack_applications WHERE plan_id=$1"
        )
        .bind(plan_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        "failed"
    );
    let failed_step: (String, Option<String>) = sqlx::query_as(
        "SELECT state, diagnostic_code FROM solution_pack_application_steps WHERE application_id=(SELECT id FROM solution_pack_applications WHERE plan_id=$1) AND logical_key='blueprints/product'",
    )
    .bind(plan_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        failed_step,
        ("failed".to_owned(), Some("step_failed".to_owned()))
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM blueprints WHERE code='resume_category'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    sqlx::query("ALTER TABLE blueprints DROP CONSTRAINT test_block_resume_product")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE solution_pack_plans SET created_at=clock_timestamp() - interval '25 hours', expires_at=clock_timestamp() - interval '1 hour' WHERE id=$1")
        .bind(plan_id)
        .execute(&pool)
        .await
        .unwrap();

    let application_id: Uuid =
        sqlx::query_scalar("SELECT id FROM solution_pack_applications WHERE plan_id=$1")
            .bind(plan_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let history_reads = async {
        let mut observations = Vec::new();
        for _ in 0..40 {
            let response = client
                .get(format!(
                    "{base_url}/solution-packs/applications/{application_id}"
                ))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            observations.push(response.json::<Value>().await.unwrap());
            tokio::task::yield_now().await;
        }
        observations
    };
    let plan_id_string = plan_id.to_string();
    let (resumed, observations) = tokio::join!(
        apply_plan(&client, &base_url, &plan_id_string),
        history_reads
    );
    for observation in observations {
        let step_states = observation["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| step["state"].as_str().unwrap())
            .collect::<Vec<_>>();
        match observation["state"].as_str().unwrap() {
            "failed" => assert!(step_states.contains(&"failed")),
            "running" => assert!(!step_states.contains(&"failed")),
            "completed" => assert!(step_states.iter().all(|state| *state == "completed")),
            state => panic!("unexpected application state {state}"),
        }
    }
    assert_eq!(resumed.status(), StatusCode::OK);
    let resumed = resumed.json::<Value>().await.unwrap();
    assert_eq!(resumed["state"], "completed");
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM blueprints WHERE code='resume_product'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    server.abort();
}

/// Issue #603: an application without sample data has no resumability
/// deadline, and it could not be abandoned, which left a stuck run with no way
/// out.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_application_without_sample_data_can_be_abandoned(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = create_plan(&client, &base_url, valid_archive(), "stuck").await;
    assert_eq!(plan.status(), StatusCode::CREATED);
    let plan = plan.json::<Value>().await.unwrap();
    let application = apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await;
    assert_eq!(application.status(), StatusCode::OK);
    let application = application.json::<Value>().await.unwrap();
    assert!(application["resumable_until"].is_null());
    let application_id = Uuid::parse_str(application["id"].as_str().unwrap()).unwrap();
    let abandon = |id: Uuid| {
        client
            .post(format!(
                "{base_url}/solution-packs/applications/{id}/abandon"
            ))
            .send()
    };

    // A completed application stays completed.
    let refused = abandon(application_id).await.unwrap();
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    sqlx::query(
        "UPDATE solution_pack_applications SET state='failed',completed_at=NULL WHERE id=$1",
    )
    .bind(application_id)
    .execute(&pool)
    .await
    .unwrap();
    let abandoned = abandon(application_id).await.unwrap();
    assert_eq!(abandoned.status(), StatusCode::OK);
    let abandoned = abandoned.json::<Value>().await.unwrap();
    assert_eq!(abandoned["state"], "abandoned");
    assert_eq!(abandoned["diagnostic_code"], "abandoned_by_administrator");

    // Housekeeping leaves a stuck application without a deadline alone.
    sqlx::query(
        "UPDATE solution_pack_applications SET state='failed',abandoned_at=NULL WHERE id=$1",
    )
    .bind(application_id)
    .execute(&pool)
    .await
    .unwrap();
    AttricatRepository::new(pool.clone(), bootstrap_workspace_id())
        .cleanup_solution_pack_sample_staging()
        .await
        .unwrap();
    let state: String =
        sqlx::query_scalar("SELECT state FROM solution_pack_applications WHERE id=$1")
            .bind(application_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(state, "failed");
    server.abort();
}

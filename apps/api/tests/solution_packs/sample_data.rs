//! Sample data: matching, temporal values, opt-in application and dataset reservation.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_matcher_rejects_an_omitted_effective_default(pool: PgPool) {
    const BLUEPRINT: &[u8] = br#"
format_version: 1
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
  - code: contact
    value_type: string
    default_value: 'Jane@example.com'
"#;
    let (base_url, server) = start_server(pool).await;
    let response = inspect(
        &authenticated_client(),
        &base_url,
        archive_with_sample_blueprint(BLUEPRINT),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(response.text().await.unwrap().contains("prohibited-v1"));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn matcher_substrings_cover_explicit_defaulted_and_encoded_values(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let base64 = format!("x{}", "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFB");
    for prohibited in [
        "dead192.0.2.1beef".to_owned(),
        base64,
        "ſabcdefabcdefabcdefabcdefſ".to_owned(),
        "000000002026-09-18".to_owned(),
        "x2026-09-18y".to_owned(),
        "ſ2026-09-18€".to_owned(),
        "000000002026-09-18T09:00:00Z9".to_owned(),
    ] {
        let encoded = prohibited
            .as_bytes()
            .iter()
            .map(|byte| format!("%{byte:02X}"))
            .collect::<String>();
        let variants = [
            prohibited.clone(),
            encoded.clone(),
            encoded.replace('%', "%25"),
        ];
        for candidate in variants {
            let default_json = serde_json::to_string(&candidate).unwrap();
            let blueprint = format!(
                "format_version: 1\ncode: product\nname: Product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [contact]\nattributes:\n  - code: contact\n    value_type: string\n    default_value: {default_json}\n"
            );
            let omitted = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[],"relationships":[]}] }"#;
            assert_eq!(
                inspect(
                    &client,
                    &base_url,
                    archive_with_sample("1.0.0", blueprint.as_bytes(), omitted)
                )
                .await
                .status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "accepted prohibited default variant {candidate} derived from {prohibited}"
            );

            let sample = serde_json::to_vec(&json!({
                "format_version":1,
                "kind":"solution_pack_sample_data",
                "classification":"synthetic",
                "records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":candidate}],"relationships":[]}]
            })).unwrap();
            assert_eq!(
                inspect(
                    &client,
                    &base_url,
                    archive_with_sample("1.0.0", PRODUCT_BLUEPRINT, &sample)
                )
                .await
                .status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "accepted prohibited explicit variant derived from {prohibited}"
            );
        }
    }

    let prohibited_default_blueprint = br#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [contact]
attributes:
  - code: contact
    value_type: string
    default_value: 'Jane@example.com'
"#;
    let safe_override = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/contact","value":"Sample contact"}],"relationships":[]}]}"#;
    assert_eq!(
        inspect(
            &client,
            &base_url,
            archive_with_sample("1.0.0", prohibited_default_blueprint, safe_override)
        )
        .await
        .status(),
        StatusCode::OK
    );
    let plan = client
        .post(format!("{base_url}/solution-packs/plans?prefix=override&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd")
        .body(archive_with_sample("1.0.0", prohibited_default_blueprint, safe_override))
        .send().await.unwrap();
    assert_eq!(
        plan.status(),
        StatusCode::CREATED,
        "{}",
        plan.text().await.unwrap()
    );
    let canonical: Value =
        sqlx::query_scalar("SELECT canonical_input FROM solution_pack_plan_sample_records LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(canonical["effective_defaults"], json!([]));
    assert_eq!(canonical["record"]["facts"][0]["value"], "Sample contact");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_temporal_values_are_type_aware_and_strict(pool: PgPool) {
    const DATE_BLUEPRINT: &[u8] = br#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [available_on]
attributes:
  - code: available_on
    value_type: date
"#;
    const VALID_DATE: &[u8] = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/available_on","value":"2026-09-18"}],"relationships":[]}]}"#;
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let valid_date = inspect(
        &client,
        &base_url,
        archive_with_sample("1.0.0", DATE_BLUEPRINT, VALID_DATE),
    )
    .await;
    assert_eq!(
        valid_date.status(),
        StatusCode::OK,
        "{}",
        valid_date.text().await.unwrap()
    );
    let invalid_adjacent_native_date = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/available_on","value":"000000002026-09-18"}],"relationships":[]}] }"#;
    assert_eq!(
        inspect(
            &client,
            &base_url,
            archive_with_sample("1.0.0", DATE_BLUEPRINT, invalid_adjacent_native_date),
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "native-date exemption must follow strict native parsing"
    );

    let time_blueprint = b"format_version: 1\ncode: product\nname: Product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [temporal]\nattributes:\n  - code: temporal\n    value_type: time\n";
    let valid_time = serde_json::to_vec(&json!({
        "format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic",
        "records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/temporal","value":{"time":"12:34:56","time_zone":"America/New_York"}}],"relationships":[]}]
    })).unwrap();
    let response = inspect(
        &client,
        &base_url,
        archive_with_sample("1.0.0", time_blueprint, &valid_time),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "{}",
        response.text().await.unwrap()
    );
    let time_plan = client
        .post(format!("{base_url}/solution-packs/plans?prefix=native_time&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd")
        .body(archive_with_sample("1.0.0", time_blueprint, &valid_time))
        .send().await.unwrap();
    assert_eq!(time_plan.status(), StatusCode::CREATED);
    let time_plan = time_plan.json::<Value>().await.unwrap();
    assert_eq!(
        apply_plan(&client, &base_url, time_plan["id"].as_str().unwrap())
            .await
            .status(),
        StatusCode::OK
    );
    for invalid_time in [
        json!({"time":"25:00:00","time_zone":"UTC"}),
        json!({"time":"12:34:56","time_zone":"Mars/Olympus"}),
        json!({"time":"12:34:56","time_zone":"UTC","extra":"rejected"}),
        json!({"time":"12:34:56","time_zone":"xQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFB"}),
    ] {
        let sample = serde_json::to_vec(&json!({
            "format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic",
            "records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/temporal","value":invalid_time}],"relationships":[]}]
        })).unwrap();
        assert_eq!(
            inspect(
                &client,
                &base_url,
                archive_with_sample("1.0.0", time_blueprint, &sample)
            )
            .await
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let time_on_string = serde_json::to_vec(&json!({
        "format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic",
        "records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":{"time":"12:34:56","time_zone":"UTC"}}],"relationships":[]}]
    })).unwrap();
    assert_eq!(
        inspect(
            &client,
            &base_url,
            archive_with_sample("1.0.0", PRODUCT_BLUEPRINT, &time_on_string)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let string_date = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"2026-09-18"}],"relationships":[]}]}"#;
    assert_eq!(
        inspect(
            &client,
            &base_url,
            archive_with_sample("1.0.0", PRODUCT_BLUEPRINT, string_date)
        )
        .await
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    for (value_type, invalid) in [
        ("date", "2026-02-30"),
        ("time", "25:00:00"),
        ("datetime", "not-a-datetime"),
    ] {
        let blueprint = format!(
            "format_version: 1\ncode: product\nname: Product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [temporal]\nattributes:\n  - code: temporal\n    value_type: '{value_type}'\n"
        );
        let sample = serde_json::to_vec(&json!({
            "format_version":1,
            "kind":"solution_pack_sample_data",
            "classification":"synthetic",
            "records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/temporal","value":invalid}],"relationships":[]}]
        })).unwrap();
        assert_eq!(
            inspect(
                &client,
                &base_url,
                archive_with_sample("1.0.0", blueprint.as_bytes(), &sample)
            )
            .await
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "accepted invalid {value_type}"
        );
    }

    for (value_type, default_value) in [
        ("date", "'2026-02-30'"),
        ("time", "{time: '25:00:00', time_zone: UTC}"),
        ("datetime", "not-a-datetime"),
    ] {
        let blueprint = format!(
            "format_version: 1\ncode: product\nname: Product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [temporal]\nattributes:\n  - code: temporal\n    value_type: '{value_type}'\n    default_value: {default_value}\n"
        );
        let empty = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[{"key":"sample-records/item","blueprint":"blueprints/product","facts":[],"relationships":[]}]}"#;
        assert_eq!(
            inspect(
                &client,
                &base_url,
                archive_with_sample("1.0.0", blueprint.as_bytes(), empty)
            )
            .await
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "accepted invalid defaulted {value_type}"
        );
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_data_requires_opt_in_and_applies_with_ordinary_audit_and_event(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    let inspection = inspect(&client, &base_url, archive_with_sample_data()).await;
    assert_eq!(inspection.status(), StatusCode::OK);
    let inspection = inspection.json::<Value>().await.unwrap();
    assert_eq!(inspection["sample_data"]["record_count"], 1);
    assert!(
        inspection["warnings"][0]
            .as_str()
            .unwrap()
            .contains("automation")
    );
    assert!(!inspection.to_string().contains("Sample Navy Shirt"));

    let unselected = create_plan_with_publication(
        &client,
        &base_url,
        archive_with_sample_data(),
        "samples_none",
        "publish",
    )
    .await;
    assert_eq!(unselected.status(), StatusCode::CREATED);
    let unselected = unselected.json::<Value>().await.unwrap();
    assert_eq!(unselected["sample_data_selected"], false);
    assert!(
        unselected["actions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|action| action["resource_kind"] != "sample_record")
    );

    let selected = client.post(format!("{base_url}/solution-packs/plans?prefix=samples&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd").body(archive_with_sample_data()).send().await.unwrap();
    assert_eq!(selected.status(), StatusCode::CREATED);
    let selected = selected.json::<Value>().await.unwrap();
    assert_eq!(selected["sample_data_selected"], true);
    assert!(
        selected["sample_automation_warning"]
            .as_str()
            .unwrap()
            .contains("record.created.v1")
    );
    assert!(!selected.to_string().contains("Sample Navy Shirt"));
    let duplicate = client.post(format!("{base_url}/solution-packs/plans?prefix=samples_again&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd").body(archive_with_sample_data()).send().await.unwrap();
    assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let applied = apply_plan(&client, &base_url, selected["id"].as_str().unwrap()).await;
    assert_eq!(applied.status(), StatusCode::OK);
    let applied = applied.json::<Value>().await.unwrap();
    assert!(!applied.to_string().contains("Sample Navy Shirt"));
    let started_at =
        chrono::DateTime::parse_from_rfc3339(applied["started_at"].as_str().unwrap()).unwrap();
    let resumable_until =
        chrono::DateTime::parse_from_rfc3339(applied["resumable_until"].as_str().unwrap()).unwrap();
    assert_eq!(resumable_until - started_at, chrono::Duration::days(30));
    let record_id: Uuid =
        sqlx::query_scalar("SELECT id FROM records WHERE 'attricat.sample'=ANY(system_tags)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_events WHERE target->>'type'='record' AND target->>'id'=$1"
        )
        .bind(record_id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap(),
        1
    );
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM domain_events WHERE aggregate_id=$1 AND event_type='record.created.v1'")
        .bind(record_id).fetch_one(&pool).await.unwrap(), 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM solution_pack_plan_sample_records")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    let retained_audit_value: Value = sqlx::query_scalar(
        "SELECT after_value FROM audit_event_changes WHERE record_id=$1 AND attribute_code='name'",
    )
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained_audit_value, json!("Sample Navy Shirt"));
    let retained_event: Value = sqlx::query_scalar(
        "SELECT payload FROM domain_events WHERE aggregate_id=$1 AND event_type='record.created.v1'",
    )
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        retained_event["facts"][0]["after_value"],
        "Sample Navy Shirt"
    );
    let detail = client
        .get(format!("{base_url}/v1/records/{record_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(detail.status(), StatusCode::OK);
    assert_eq!(
        detail.json::<Value>().await.unwrap()["record"]["is_sample"],
        true
    );
    let search = client
        .post(format!("{base_url}/v1/records/search"))
        .json(&json!({"blueprint":{"code":"samples_product"},"page":{"size":25}}))
        .send()
        .await
        .unwrap();
    assert_eq!(search.status(), StatusCode::OK);
    assert_eq!(
        search.json::<Value>().await.unwrap()["items"][0]["is_sample"],
        true
    );
    let edited = client
        .put(format!("{base_url}/v1/records/{record_id}"))
        .json(&json!({"values":[],"relationships":[],"remove_values":[],"system_tags":[]}))
        .send()
        .await
        .unwrap();
    assert_eq!(edited.status(), StatusCode::OK);
    assert_eq!(edited.json::<Value>().await.unwrap()["is_sample"], false);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_dataset_reservation_survives_every_plan_and_application_state(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    for (index, state) in [
        "ready",
        "running",
        "failed",
        "invalid",
        "abandoned",
        "completed",
        "expired",
    ]
    .into_iter()
    .enumerate()
    {
        let version = format!("2.{}.0", index + 1);
        let archive = archive_with_sample(&version, PRODUCT_BLUEPRINT, SAMPLE);
        let first = client
            .post(format!("{base_url}/solution-packs/plans?prefix=reservation_{index}&blueprint_publication=publish&include_sample_data=true"))
            .header("content-type", "application/zstd")
            .body(archive.clone())
            .send().await.unwrap();
        assert_eq!(
            first.status(),
            StatusCode::CREATED,
            "first plan for {state}"
        );
        let first = first.json::<Value>().await.unwrap();
        let plan_id = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();
        if state == "expired" {
            sqlx::query("UPDATE solution_pack_plans SET created_at=clock_timestamp()-interval '25 hours',expires_at=clock_timestamp()-interval '1 hour' WHERE id=$1")
                .bind(plan_id).execute(&pool).await.unwrap();
        } else if state != "ready" {
            let application = apply_plan(&client, &base_url, first["id"].as_str().unwrap()).await;
            assert_eq!(application.status(), StatusCode::OK, "apply for {state}");
            let application = application.json::<Value>().await.unwrap();
            if state != "completed" {
                let application_id = Uuid::parse_str(application["id"].as_str().unwrap()).unwrap();
                sqlx::query("UPDATE solution_pack_applications SET state=$2,completed_at=NULL,abandoned_at=CASE WHEN $2='abandoned' THEN clock_timestamp() ELSE NULL END WHERE id=$1")
                    .bind(application_id).bind(state).execute(&pool).await.unwrap();
            }
        }
        let duplicate = client
            .post(format!("{base_url}/solution-packs/plans?prefix=reservation_again_{index}&blueprint_publication=publish&include_sample_data=true"))
            .header("content-type", "application/zstd")
            .body(archive)
            .send().await.unwrap();
        assert_eq!(
            duplicate.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "reservation was released in {state} state"
        );
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_records_default_from_the_samples_they_link_to(pool: PgPool) {
    const BLUEPRINT: &[u8] = br#"
format_version: 1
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
  - code: price
    value_type: number
    default_from: base.price
  - code: base
    value_type: relationship
    target_blueprint: blueprints/product
    cardinality: one
"#;
    const SAMPLES: &[u8] = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[
      {"key":"sample-records/base","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"Sample base"},{"attribute":"blueprints/product/attributes/price","value":12.5}],"relationships":[]},
      {"key":"sample-records/variant","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"Sample variant"}],"relationships":[{"attribute":"blueprints/product/attributes/base","targets":["sample-records/base"]}]}
    ]}"#;
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let plan = client
        .post(format!("{base_url}/solution-packs/plans?prefix=defaults&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd")
        .body(archive_with_sample("1.0.0", BLUEPRINT, SAMPLES))
        .send()
        .await
        .unwrap();
    let plan = expect_status(plan, StatusCode::CREATED).await;
    expect_success(apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await).await;
    let (price, origin): (Value, Option<String>) = sqlx::query_as(
        "SELECT c.after_value, c.origin FROM audit_event_changes c JOIN attribute_values v ON v.record_id = c.record_id AND v.attribute_id = c.attribute_id JOIN attribute_values link ON link.record_id = c.record_id AND link.relationship_target_record_id IS NOT NULL WHERE c.attribute_code = 'price'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(price, json!(12.5));
    assert_eq!(origin.as_deref(), Some("default_from"));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn sample_records_install_past_a_record_limit_and_count_once_kept(pool: PgPool) {
    const BLUEPRINT: &[u8] = br#"
format_version: 1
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
"#;
    const SAMPLES: &[u8] = br#"{"format_version":1,"kind":"solution_pack_sample_data","classification":"synthetic","records":[
      {"key":"sample-records/one","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"Sample one"}],"relationships":[]},
      {"key":"sample-records/two","blueprint":"blueprints/product","facts":[{"attribute":"blueprints/product/attributes/name","value":"Sample two"}],"relationships":[]}
    ]}"#;
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    // Sample data does not count, so a workspace at its limit still gets it.
    api::repository::AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .set_usage_limits(api::repository::UsageLimits {
            records: Some(0),
            file_bytes: None,
        })
        .await
        .unwrap();
    let plan = client
        .post(format!("{base_url}/solution-packs/plans?prefix=limited&blueprint_publication=publish&include_sample_data=true"))
        .header("content-type", "application/zstd")
        .body(archive_with_sample("1.0.0", BLUEPRINT, SAMPLES))
        .send()
        .await
        .unwrap();
    let plan = expect_status(plan, StatusCode::CREATED).await;
    expect_success(apply_plan(&client, &base_url, plan["id"].as_str().unwrap()).await).await;
    let used = |client: Client| {
        let base_url = base_url.clone();
        async move {
            get_json(&client, format!("{base_url}/workspace/usage")).await["records"]["used"]
                .clone()
        }
    };
    assert_eq!(used(client.clone()).await, 0);

    // Keeping a sample record as real data makes it count, past the limit:
    // dropping the marker is an edit.
    let sample: Uuid = sqlx::query_scalar(
        "SELECT id FROM records WHERE 'attricat.sample' = ANY (system_tags) ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    expect_success(
        client
            .put(format!("{base_url}/v1/records/{sample}"))
            .json(&json!({"system_tags": []}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(used(client.clone()).await, 1);
    server.abort();
}

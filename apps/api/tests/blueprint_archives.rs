use crate::support;

use support::*;

fn record_blueprint(code: &str, relationship_to: Option<&str>) -> String {
    let relationship = relationship_to
        .map(|target| {
            format!(
                "\n  - code: related\n    value_type: relationship\n    target_blueprint: {target}"
            )
        })
        .unwrap_or_default();
    format!(
        "format_version: 1\ncode: {code}\nname: {code}\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string{relationship}"
    )
}

async fn post(client: &Client, url: String) -> reqwest::Response {
    client.post(url).send().await.unwrap()
}

fn listed_codes(listing: &Value) -> Vec<&str> {
    listing["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|blueprint| blueprint["code"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn archived_blueprints_take_no_new_records_but_keep_their_records_editable(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base, &record_blueprint("retired", None)).await;
    let id = blueprint["blueprint"]["id"].as_str().unwrap();
    let record = create_record(&client, &base, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();

    let archived =
        expect_success(post(&client, format!("{base}/blueprints/{id}/archive")).await).await;
    assert_eq!(archived["code"], "retired");
    assert!(archived["archived_at"].is_string());
    let event = latest_domain_event(&pool, id.parse().unwrap(), None).await;
    assert_eq!(event.event_type, "blueprint.archived.v1");

    // Left out of the blueprints records are created from, unless asked for;
    // the catalogue still lists it, marked archived.
    assert!(
        !listed_codes(&get_json(&client, format!("{base}/blueprints")).await).contains(&"retired")
    );
    let with_archived = get_json(&client, format!("{base}/blueprints?include_archived=true")).await;
    assert!(listed_codes(&with_archived).contains(&"retired"));
    let catalogue = get_json(&client, format!("{base}/blueprints/catalog")).await;
    let entry = catalogue["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["code"] == "retired")
        .unwrap();
    assert!(entry["archived_at"].is_string());

    let refused = client
        .post(format!("{base}/records"))
        .json(&json!({ "blueprint": { "code": "retired" }, "values": [] }))
        .send()
        .await
        .unwrap();
    let refused = expect_error(refused, StatusCode::CONFLICT, "blueprint_archived").await;
    assert_eq!(refused["error"]["details"]["blueprint"], "retired");

    expect_success(
        client
            .post(format!("{base}/records/{record_id}/values"))
            .json(&json!({ "values": [{ "kind": "scalar", "attribute_code": "title", "value": "Still editable" }] }))
            .send()
            .await
            .unwrap(),
    )
    .await;

    let restored =
        expect_success(post(&client, format!("{base}/blueprints/{id}/restore")).await).await;
    assert!(restored["archived_at"].is_null());
    create_record(&client, &base, &blueprint).await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn blueprints_other_blueprints_use_cannot_be_archived_or_targeted(pool: PgPool) {
    let (base, server) = start_server(pool).await;
    let client = authenticated_client();
    let target = create_blueprint(&client, &base, &record_blueprint("supplier", None)).await;
    let target_id = target["blueprint"]["id"].as_str().unwrap();
    let user = create_blueprint(
        &client,
        &base,
        &record_blueprint("purchase", Some("supplier")),
    )
    .await;
    let user_id = user["blueprint"]["id"].as_str().unwrap();

    let refused = post(&client, format!("{base}/blueprints/{target_id}/archive")).await;
    let refused = expect_error(refused, StatusCode::CONFLICT, "blueprint_in_use").await;
    assert_eq!(
        refused["error"]["details"]["blueprints"],
        json!(["purchase"])
    );

    // Once the blueprint relating to it is archived itself, nothing offers it.
    expect_success(post(&client, format!("{base}/blueprints/{user_id}/archive")).await).await;
    expect_success(post(&client, format!("{base}/blueprints/{target_id}/archive")).await).await;

    // A new relationship to an archived blueprint cannot be published.
    let refused = publish_response(
        &client,
        &base,
        &record_blueprint("invoice", Some("supplier")),
    )
    .await;
    let refused = expect_error(refused, StatusCode::CONFLICT, "blueprint_archived").await;
    assert_eq!(refused["error"]["details"]["blueprint"], "supplier");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn archiving_needs_the_publish_permission(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let blueprint = create_blueprint(&owner, &base, &record_blueprint("guarded", None)).await;
    let id = blueprint["blueprint"]["id"].as_str().unwrap();
    let writer = client_for(
        member_with_role(
            &pool,
            create_role(&pool, "writer", &["blueprints.read", "blueprints.write"]).await,
        )
        .await,
    );
    assert_eq!(
        post(&writer, format!("{base}/blueprints/{id}/archive"))
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    server.abort();
}

/// Publishing a relationship to a blueprint and archiving that blueprint at
/// the same time cannot both succeed.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_a_relationship_and_archiving_its_target_exclude_each_other(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let target = create_blueprint(&client, &base, &record_blueprint("supplier", None)).await;
    let target_id = target["blueprint"]["id"].as_str().unwrap().to_owned();
    let draft: Value = client
        .post(format!("{base}/blueprints"))
        .json(&json!({ "definition": record_blueprint("purchase", Some("supplier")) }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let publish_url = format!(
        "{base}/blueprints/{}/versions/{}/publish",
        draft["blueprint"]["id"].as_str().unwrap(),
        draft["blueprint"]["version"].as_i64().unwrap(),
    );
    // Hold the workspace row so both requests are in flight together.
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(Uuid::parse_str(BOOTSTRAP_WORKSPACE_ID).unwrap())
        .execute(&mut *held)
        .await
        .unwrap();
    let publish = tokio::spawn(client.post(publish_url).send());
    let archive = tokio::spawn(
        client
            .post(format!("{base}/blueprints/{target_id}/archive"))
            .send(),
    );
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if waiting >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    held.commit().await.unwrap();
    let published = publish.await.unwrap().unwrap().status().is_success();
    let archived = archive.await.unwrap().unwrap().status().is_success();
    assert!(
        published != archived,
        "published: {published}, archived: {archived}"
    );
    server.abort();
}

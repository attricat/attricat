use crate::support;

use support::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn creates_default_scalar_attribute_values(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: defaulted_product
name: Defaulted product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: Untitled
  - code: stock
    value_type: integer
    default_value: 0
"#,
    )
    .await;

    let record = create_record(&client, &base_url, &blueprint).await;
    let values: Vec<Value> = client
        .get(format!(
            "{base_url}/records/{}/values/current",
            record["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(values.len(), 2);
    assert!(values.iter().any(|value| value["value"] == "Untitled"));
    assert!(values.iter().any(|value| value["value"] == 0));

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn create_values_override_default_attribute_values(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: overridden_default_product
name: Overridden default product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: Untitled
"#,
    )
    .await;
    let record: Value = client
        .post(format!("{base_url}/records"))
        .json(&json!({
            "blueprint": {
                "code": blueprint["blueprint"]["code"],
                "version": blueprint["blueprint"]["version"],
            },
            "values": [{
                "kind": "scalar",
                "attribute_code": "title",
                "value": "Specified title",
            }],
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let record_id = record["id"].as_str().unwrap();
    let values: Vec<Value> = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0]["value"], "Specified title");
    let history: Vec<Value> = client
        .get(format!("{base_url}/records/{record_id}/values/history"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(history.is_empty());

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn paginates_record_changes_and_value_history_without_breaking_legacy_reads(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: paged_history_product\nname: Paged product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let id = record["id"].as_str().unwrap();
    for title in ["first", "second", "third", "fourth"] {
        client
            .post(format!("{base_url}/records/{id}/values"))
            .json(&json!({"values":[{"kind":"scalar","attribute_code":"title","value":title}]}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    for path in ["changes", "values/history"] {
        let url = format!("{base_url}/records/{id}/{path}");
        // Without `limit` the read is one page, here the whole list.
        let whole = get_json(&client, &url).await;
        let whole = whole["items"].as_array().unwrap();
        assert!(whole.len() >= 3);
        let first = get_json(&client, format!("{url}?limit=2")).await;
        assert_eq!(first["items"].as_array().unwrap().len(), 2);
        let mut next_cursor = first["next_cursor"].as_str().unwrap().to_owned();
        let second = get_json(&client, format!("{url}?limit=2&cursor={next_cursor}")).await;
        assert_ne!(first["items"], second["items"]);
        assert!(!second["items"].as_array().unwrap().is_empty());
        // Following the cursors reads every item once, and then they end.
        let mut paged = first["items"].as_array().unwrap().clone();
        loop {
            let page = get_json(&client, format!("{url}?limit=2&cursor={next_cursor}")).await;
            paged.extend(page["items"].as_array().unwrap().iter().cloned());
            match page["next_cursor"].as_str() {
                Some(cursor) => next_cursor = cursor.to_owned(),
                None => break,
            }
        }
        assert_eq!(&paged, whole);
        assert_eq!(
            client
                .get(format!("{url}?limit=51"))
                .send()
                .await
                .unwrap()
                .status(),
            reqwest::StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn restores_a_scalar_value_from_synchronous_history(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: restorable_product\nname: Restorable product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();

    for title in ["Original title", "Replacement title"] {
        client
            .post(format!("{base_url}/records/{record_id}/values"))
            .json(&json!({ "values": [{
                "kind": "scalar", "attribute_code": "title", "value": title
            }] }))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    let history: Vec<Value> = client
        .get(format!("{base_url}/records/{record_id}/values/history"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["value"], "Original title");
    let history_id = history[0]["id"].as_str().unwrap();

    client
        .post(format!(
            "{base_url}/records/{record_id}/values/history/{history_id}/restore"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let current: Vec<Value> = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0]["value"], "Original title");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM attribute_value_history WHERE record_id = $1"
        )
        .bind(record_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn stores_typed_scalar_values_in_native_columns(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: measurement
name: Measurement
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
  - code: quantity
    value_type: integer
  - code: available
    value_type: boolean
  - code: available_on
    value_type: date
  - code: released_at
    value_type: datetime
  - code: cutoff
    value_type: time
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id: Uuid = record["id"].as_str().unwrap().parse().unwrap();
    client
        .post(format!("{base_url}/records/{record_id}/values"))
        .json(&json!({ "values": [
            { "kind": "scalar", "attribute_code": "name", "value": "Widget" },
            { "kind": "scalar", "attribute_code": "price", "value": 12.50 },
            { "kind": "scalar", "attribute_code": "quantity", "value": 3 },
            { "kind": "scalar", "attribute_code": "available", "value": true },
            { "kind": "scalar", "attribute_code": "available_on", "value": "2026-08-12" },
            { "kind": "scalar", "attribute_code": "released_at", "value": "2026-08-12T14:30:00Z" },
            { "kind": "scalar", "attribute_code": "cutoff", "value": { "time": "09:30:00", "time_zone": "America/New_York" } }
        ] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let values: Vec<Value> = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(values.iter().any(|value| value["value"] == json!(true)));
    assert!(values.iter().any(|value| value["value"] == json!(12.50)));
    assert!(
        values
            .iter()
            .any(|value| value["value"] == json!("2026-08-12T14:30:00+00:00"))
    );
    assert!(
        values.iter().any(|value| value["value"]
            == json!({ "time": "09:30:00", "time_zone": "America/New_York" }))
    );
    assert_eq!(
        sqlx::query_scalar::<_, rust_decimal::Decimal>(
            "SELECT SUM(value_number) FROM attribute_values WHERE record_id = $1"
        )
        .bind(record_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        "12.50".parse().unwrap()
    );
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT value_boolean FROM attribute_values WHERE record_id = $1 AND value_boolean IS NOT NULL"
        )
        .bind(record_id)
        .fetch_one(&pool)
        .await
        .unwrap()
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn rejects_mismatched_native_value_storage_on_read(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: typed_read
name: Typed read
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id: Uuid = record["id"].as_str().unwrap().parse().unwrap();
    let attribute_id: Uuid = blueprint["attributes"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    sqlx::query(
        "INSERT INTO attribute_values (id, record_id, attribute_id, context_id, value_number) VALUES ($1, $2, $3, $4, 12.50)",
    )
    .bind(Uuid::new_v4())
    .bind(record_id)
    .bind(attribute_id)
    .bind(Uuid::from_u128(0x00000000000040008000000000000001))
    .execute(&pool)
    .await
    .unwrap();

    let response = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn rejects_values_from_another_blueprint_version(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();

    let first = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: first
name: First
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    tags: [searchable]
"#,
    )
    .await;
    let second = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: second
name: Second
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    tags: [searchable]
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &first).await;

    let response = client
        .post(format!(
            "{base_url}/records/{}/values",
            record["id"].as_str().unwrap()
        ))
        .json(&json!({
            "values": [{
                "kind": "scalar",
                "attribute_id": second["attributes"][0]["id"],
                "context_id": null,
                "value": "invalid"
            }]
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "error": {
                "code": "attribute_not_applicable",
                "message": "attribute does not belong to the record blueprint version"
            }
        })
    );

    let response = client
        .post(format!(
            "{base_url}/records/{}/values",
            record["id"].as_str().unwrap()
        ))
        .json(&json!({
            "values": [{
                "kind": "scalar",
                "attribute_id": first["attributes"][0]["id"],
                "attribute_code": "title",
                "value": "invalid"
            }]
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({
            "error": {
                "code": "invalid_input",
                "message": "provide exactly one of attribute_id or attribute_code"
            }
        })
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn multi_value_writes_archive_each_replaced_value_once(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: batched_product
name: Batched product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
  - code: stock
    value_type: integer
  - code: released_on
    value_type: date
  - code: available
    value_type: boolean
"#,
    )
    .await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    let put = |values: Value| {
        let client = client.clone();
        let url = format!("{base_url}/records/{record_id}");
        async move {
            client
                .put(url)
                .json(&json!({ "values": values }))
                .send()
                .await
                .unwrap()
        }
    };
    let response = put(json!([
        { "kind": "scalar", "attribute_code": "title", "value": "First" },
        { "kind": "scalar", "attribute_code": "price", "value": 1.5 },
        { "kind": "scalar", "attribute_code": "stock", "value": 3 },
        { "kind": "scalar", "attribute_code": "released_on", "value": "2026-01-02" },
        { "kind": "scalar", "attribute_code": "available", "value": true }
    ]))
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = put(json!([
        { "kind": "scalar", "attribute_code": "title", "value": "Second" },
        { "kind": "scalar", "attribute_code": "price", "value": 2.25 },
        { "kind": "scalar", "attribute_code": "stock", "value": 4 }
    ]))
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated: Value = response.json().await.unwrap();
    let preview = &updated["projections"]["preview"]["default"];
    assert_eq!(preview["title"], "Second");
    assert_eq!(preview["price"], 2.25);
    assert_eq!(preview["stock"], 4);
    assert_eq!(preview["released_on"], "2026-01-02");
    assert_eq!(preview["available"], true);

    let record_uuid: Uuid = record_id.parse().unwrap();
    let current: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attribute_values WHERE record_id = $1 AND relationship_target_record_id IS NULL",
    )
    .bind(record_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(current, 5);
    let archived: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT a.code, h.value_text, h.value_integer FROM attribute_value_history h JOIN attributes a ON a.id = h.attribute_id WHERE h.record_id = $1 ORDER BY a.code",
    )
    .bind(record_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        archived,
        vec![
            ("price".to_owned(), None, None),
            ("stock".to_owned(), None, Some(3)),
            ("title".to_owned(), Some("First".to_owned()), None),
        ]
    );

    // The same attribute twice in one write keeps one-at-a-time semantics:
    // the later value wins and the earlier one is archived.
    let response = put(json!([
        { "kind": "scalar", "attribute_code": "title", "value": "Third" },
        { "kind": "scalar", "attribute_code": "stock", "value": 5 },
        { "kind": "scalar", "attribute_code": "title", "value": "Fourth" }
    ]))
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let updated: Value = response.json().await.unwrap();
    assert_eq!(
        updated["projections"]["preview"]["default"]["title"],
        "Fourth"
    );
    let titles: Vec<String> = sqlx::query_scalar(
        "SELECT h.value_text FROM attribute_value_history h JOIN attributes a ON a.id = h.attribute_id WHERE h.record_id = $1 AND a.code = 'title' ORDER BY h.value_text",
    )
    .bind(record_uuid)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(titles, vec!["First", "Second", "Third"]);

    // A later invalid value rejects the whole write.
    let response = put(json!([
        { "kind": "scalar", "attribute_code": "title", "value": "Fifth" },
        { "kind": "scalar", "attribute_code": "stock", "value": "not a number" }
    ]))
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let title: String = sqlx::query_scalar(
        "SELECT v.value_text FROM attribute_values v JOIN attributes a ON a.id = v.attribute_id WHERE v.record_id = $1 AND a.code = 'title'",
    )
    .bind(record_uuid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(title, "Fourth");
    server.abort();
}

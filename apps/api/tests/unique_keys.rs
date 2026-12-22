use crate::support;

use support::*;

const PART: &str = r#"
format_version: 1
code: uk_part
name: Part
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [part_number]
unique_keys:
  - code: part_number
    attributes: [part_number]
attributes:
  - code: part_number
    value_type: string
  - code: description
    value_type: string
"#;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn single_keys_normalize_values_and_report_the_conflicting_record(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PART).await;

    let first: Value = create_record_with(
        &client,
        &base_url,
        "uk_part",
        json!([scalar("part_number", json!("ABC-1  Rev"))]),
    )
    .await;

    let duplicate = post_record(
        &client,
        &base_url,
        "uk_part",
        json!([scalar("part_number", json!("  abc-1 rev "))]),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let body: Value = duplicate.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unique_key_conflict");
    assert_eq!(body["error"]["details"]["key"], "part_number");
    assert_eq!(body["error"]["details"]["context"], "default");
    assert_eq!(body["error"]["details"]["values"], json!(["abc-1 rev"]));
    assert_eq!(
        body["error"]["details"]["conflicting_record_id"],
        first["id"]
    );

    // Records without the key attribute do not participate.
    for _ in 0..2 {
        create_record_with(
            &client,
            &base_url,
            "uk_part",
            json!([scalar("description", json!("no number"))]),
        )
        .await;
    }

    // Changing or deleting the holder releases its old value.
    let second: Value = create_record_with(
        &client,
        &base_url,
        "uk_part",
        json!([scalar("part_number", json!("XYZ"))]),
    )
    .await;
    client
        .post(format!(
            "{base_url}/records/{}/values",
            first["id"].as_str().unwrap()
        ))
        .json(&json!({ "values": [scalar("part_number", json!("ABC-2"))] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let reuse = client
        .post(format!(
            "{base_url}/records/{}/values",
            second["id"].as_str().unwrap()
        ))
        .json(&json!({ "values": [scalar("part_number", json!("abc-1 rev"))] }))
        .send()
        .await
        .unwrap();
    assert_eq!(reuse.status(), StatusCode::CREATED);
    let taken = post_record(
        &client,
        &base_url,
        "uk_part",
        json!([scalar("part_number", json!("ABC-2"))]),
    )
    .await;
    assert_eq!(taken.status(), StatusCode::CONFLICT);
    client
        .delete(format!(
            "{base_url}/records/{}",
            first["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    create_record_with(
        &client,
        &base_url,
        "uk_part",
        json!([scalar("part_number", json!("ABC-2"))]),
    )
    .await;

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_duplicate_writes_allow_exactly_one(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PART).await;

    let mut attempts = tokio::task::JoinSet::new();
    for index in 0..8 {
        let client = client.clone();
        let base_url = base_url.clone();
        attempts.spawn(async move {
            post_record(
                &client,
                &base_url,
                "uk_part",
                json!([
                    scalar("part_number", json!("RACE-1")),
                    scalar("description", json!(format!("attempt {index}"))),
                ]),
            )
            .await
            .status()
        });
    }
    let statuses = attempts.join_all().await;
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::CREATED)
            .count(),
        1,
        "{statuses:?}"
    );
    assert!(
        statuses
            .iter()
            .all(|status| *status == StatusCode::CREATED || *status == StatusCode::CONFLICT),
        "{statuses:?}"
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn composite_keys_combine_relationships_and_scalars(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_document
name: Document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
"#,
    )
    .await;
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_revision
name: Revision
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [label]
unique_keys:
  - code: document_revision
    attributes: [document, label]
    case_sensitive: true
attributes:
  - code: document
    value_type: relationship
    target_blueprint: uk_document
    cardinality: one
  - code: label
    value_type: string
"#,
    )
    .await;
    let document = |number: &'static str| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            post_record(
                &client,
                &base_url,
                "uk_document",
                json!([scalar("number", json!(number))]),
            )
            .await
            .json::<Value>()
            .await
            .unwrap()
        }
    };
    let (first, second) = (document("D-1").await, document("D-2").await);
    let revision = |document: &Value, label: &str| {
        json!([
            {"kind": "relationship", "attribute_code": "document", "context_id": null, "target_record_id": document["id"]},
            scalar("label", json!(label)),
        ])
    };
    for (document, label) in [(&first, "A"), (&second, "A"), (&first, "a")] {
        create_record_with(&client, &base_url, "uk_revision", revision(document, label)).await;
    }
    let duplicate = post_record(&client, &base_url, "uk_revision", revision(&first, "A")).await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let body: Value = duplicate.json().await.unwrap();
    assert_eq!(
        body["error"]["details"]["values"],
        json!([first["id"], "A"])
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_a_key_reports_existing_duplicates_and_then_covers_older_revisions(
    pool: PgPool,
) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let without_key = PART.replace(
        "unique_keys:\n  - code: part_number\n    attributes: [part_number]\n",
        "",
    );
    let blueprint = create_blueprint(&client, &base_url, &without_key).await;
    let blueprint_id = blueprint["blueprint"]["id"].as_str().unwrap().to_owned();
    let mut ids = Vec::new();
    for number in ["P-1", "p-1", "P-2"] {
        let record: Value = create_record_with(
            &client,
            &base_url,
            "uk_part",
            json!([scalar("part_number", json!(number))]),
        )
        .await;
        ids.push(record["id"].as_str().unwrap().to_owned());
    }

    let revision: Value = client
        .post(format!("{base_url}/blueprints/{blueprint_id}/versions"))
        .json(&json!({ "definition": PART }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let version = revision["blueprint"]["version"].as_i64().unwrap();
    let publish = || {
        client
            .post(format!(
                "{base_url}/blueprints/{blueprint_id}/versions/{version}/publish"
            ))
            .send()
    };
    let rejected = publish().await.unwrap();
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    let body: Value = rejected.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unique_key_duplicates");
    assert_eq!(body["error"]["details"]["total"], 1);
    let duplicate = &body["error"]["details"]["duplicates"][0];
    assert_eq!(duplicate["key"], "part_number");
    assert_eq!(duplicate["values"], json!(["p-1"]));
    let mut expected = vec![ids[0].clone(), ids[1].clone()];
    expected.sort();
    assert_eq!(duplicate["record_ids"], json!(expected));

    client
        .post(format!("{base_url}/records/{}/values", ids[1]))
        .json(&json!({ "values": [scalar("part_number", json!("P-3"))] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    publish().await.unwrap().error_for_status().unwrap();

    // Records pinned to revision 1 are covered by the family's key.
    let pinned_write = client
        .post(format!("{base_url}/records/{}/values", ids[2]))
        .json(&json!({ "values": [scalar("part_number", json!(" P-1 "))] }))
        .send()
        .await
        .unwrap();
    assert_eq!(pinned_write.status(), StatusCode::CONFLICT);
    assert_eq!(
        pinned_write.json::<Value>().await.unwrap()["error"]["details"]["conflicting_record_id"],
        ids[0]
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn context_scoped_keys_compare_resolved_values_in_every_context(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_page
name: Page
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [slug]
unique_keys:
  - code: slug
    attributes: [slug]
    scope: context
attributes:
  - code: slug
    value_type: string
"#,
    )
    .await;
    let polish: Value = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "uk-pl", "data": {} }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let shirt: Value = create_record_with(
        &client,
        &base_url,
        "uk_page",
        json!([scalar("slug", json!("shirt"))]),
    )
    .await;
    let dress: Value = create_record_with(
        &client,
        &base_url,
        "uk_page",
        json!([scalar("slug", json!("dress"))]),
    )
    .await;
    let set_slug = |record: &Value, context: &Value, slug: &str| {
        client
            .post(format!(
                "{base_url}/records/{}/values",
                record["id"].as_str().unwrap()
            ))
            .json(&json!({ "values": [{
                "kind": "scalar", "attribute_code": "slug",
                "context_id": context["id"], "value": slug,
            }] }))
            .send()
    };

    // The dress's Polish override collides with the shirt's inherited slug.
    let collision = set_slug(&dress, &polish, "SHIRT").await.unwrap();
    assert_eq!(collision.status(), StatusCode::CONFLICT);
    let body: Value = collision.json().await.unwrap();
    assert_eq!(body["error"]["details"]["context"], "uk-pl");
    assert_eq!(
        body["error"]["details"]["conflicting_record_id"],
        shirt["id"]
    );
    // Overriding the shirt in Polish frees "shirt" there.
    set_slug(&shirt, &polish, "koszula")
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    set_slug(&dress, &polish, "shirt")
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // A new child context inherits the Polish values and their keys.
    let web: Value = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "uk-pl-web", "data": {}, "parent_id": polish["id"] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let inherited = set_slug(&shirt, &web, "shirt").await.unwrap();
    assert_eq!(inherited.status(), StatusCode::CONFLICT);
    assert_eq!(
        inherited.json::<Value>().await.unwrap()["error"]["details"]["conflicting_record_id"],
        dress["id"]
    );

    server.abort();
}

async fn current_values(client: &Client, base_url: &str, record: &Value) -> Vec<Value> {
    client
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
        .iter()
        .map(|value| value["value"].clone())
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicating_leaves_out_enforced_key_values(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PART).await;
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_listing
name: Listing
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [slug]
unique_keys:
  - code: slug
    attributes: [slug]
    scope: context
attributes:
  - code: slug
    value_type: string
  - code: title
    value_type: string
"#,
    )
    .await;
    let polish: Value = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "uk-dup-pl", "data": {} }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let duplicate = |record: &Value| {
        client
            .post(format!(
                "{base_url}/records/{}/duplicate",
                record["id"].as_str().unwrap()
            ))
            .send()
    };

    // Workspace keys: the default-context key value is left out, other
    // values are copied, and the copy can take a value of its own.
    let part: Value = create_record_with(
        &client,
        &base_url,
        "uk_part",
        json!([
            scalar("part_number", json!("P-1")),
            scalar("description", json!("Bolt")),
        ]),
    )
    .await;
    let response = duplicate(&part).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let copy: Value = response.json().await.unwrap();
    assert_eq!(
        current_values(&client, &base_url, &copy).await,
        vec![json!("Bolt")]
    );
    client
        .post(format!(
            "{base_url}/records/{}/values",
            copy["id"].as_str().unwrap()
        ))
        .json(&json!({ "values": [scalar("part_number", json!("P-2"))] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    // Context keys: the key's values are left out in every context.
    let listing: Value = create_record_with(
        &client,
        &base_url,
        "uk_listing",
        json!([
            scalar("slug", json!("shirt")),
            scalar("title", json!("Shirt")),
        ]),
    )
    .await;
    client
        .post(format!(
            "{base_url}/records/{}/values",
            listing["id"].as_str().unwrap()
        ))
        .json(&json!({ "values": [{
            "kind": "scalar", "attribute_code": "slug",
            "context_id": polish["id"], "value": "koszula",
        }] }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let response = duplicate(&listing).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let copy: Value = response.json().await.unwrap();
    assert_eq!(
        current_values(&client, &base_url, &copy).await,
        vec![json!("Shirt")]
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicating_names_required_key_attributes_it_cannot_copy(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_required
name: Required key
kind: record
duplicate: {}
record_schema: '{"type": "object", "required": ["code"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [code]
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    value_type: string
  - code: title
    value_type: string
"#,
    )
    .await;
    let source: Value = create_record_with(
        &client,
        &base_url,
        "uk_required",
        json!([scalar("code", json!("a")), scalar("title", json!("A"))]),
    )
    .await;

    let response = client
        .post(format!(
            "{base_url}/records/{}/duplicate",
            source["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], "duplicate_needs_unique_values");
    assert_eq!(body["error"]["details"]["attributes"], json!(["code"]));

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicating_takes_the_required_key_values_its_copy_leaves_out(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_supplied
name: Supplied key
kind: record
duplicate: {}
record_schema: '{"type": "object", "required": ["code", "title"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [code]
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    value_type: string
  - code: title
    value_type: string
"#,
    )
    .await;
    let source: Value = create_record_with(
        &client,
        &base_url,
        "uk_supplied",
        json!([scalar("code", json!("a")), scalar("title", json!("A"))]),
    )
    .await;
    let path = format!(
        "{base_url}/records/{}/duplicate",
        source["id"].as_str().unwrap()
    );
    let duplicate = |values: Value| client.post(&path).json(&json!({ "values": values })).send();
    let error_code = |response: reqwest::Response| async move {
        let status = response.status();
        let body: Value = response.json().await.unwrap();
        (
            status,
            body["error"]["code"].clone(),
            body["error"]["details"].clone(),
        )
    };

    // The preview names the values a duplicate must be given; `title` is
    // required too but is copied.
    let preview: Value = client
        .get(format!("{path}/preview"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(preview["required_values"], json!(["code"]));

    // Only the attributes the copy leaves out, and only in the default
    // context, are taken.
    let (status, code, details) = error_code(
        duplicate(json!([scalar("title", json!("B"))]))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code, "duplicate_value_not_accepted");
    assert_eq!(details["attribute_code"], "title");
    let polish = create_context(&client, &base_url, "uk-supplied-pl", DEFAULT_CONTEXT).await;
    let (status, code, _) = error_code(
        duplicate(json!([{
            "kind": "scalar", "attribute_code": "code",
            "context_id": polish["id"], "value": "b",
        }]))
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code, "default_context_only");
    let (status, code, _) = error_code(
        duplicate(json!([scalar("missing", json!("b"))]))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code, "attribute_not_applicable");

    // A supplied value is checked like any new record's.
    let (status, code, _) = error_code(
        duplicate(json!([scalar("code", json!(" A "))]))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code, "unique_key_conflict");

    let response = duplicate(json!([scalar("code", json!("b"))]))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let copy: Value = response.json().await.unwrap();
    let mut copied = current_values(&client, &base_url, &copy).await;
    copied.sort_by_key(|value| value.to_string());
    assert_eq!(copied, vec![json!("A"), json!("b")]);

    server.abort();
}

const DEFAULT_CONTEXT: &str = "00000000-0000-4000-8000-000000000001";

async fn create_context(client: &Client, base_url: &str, code: &str, parent: &str) -> Value {
    client
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": code, "data": {}, "parent_id": parent }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn set_scalar(
    client: &Client,
    base_url: &str,
    record: &Value,
    context: &Value,
    code: &str,
    value: &str,
) -> reqwest::Response {
    client
        .post(format!(
            "{base_url}/records/{}/values",
            record["id"].as_str().unwrap()
        ))
        .json(&json!({ "values": [{
            "kind": "scalar", "attribute_code": code,
            "context_id": context["id"], "value": value,
        }] }))
        .send()
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn new_contexts_do_not_inherit_keys_of_attributes_without_fallback(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_handle
name: Handle
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [handle]
unique_keys:
  - code: handle
    attributes: [handle]
    scope: context
attributes:
  - code: handle
    value_type: string
    context_fallback: none
"#,
    )
    .await;
    let first = create_record_with(
        &client,
        &base_url,
        "uk_handle",
        json!([scalar("handle", json!("x"))]),
    )
    .await;
    let second = create_record_with(&client, &base_url, "uk_handle", json!([])).await;
    let polish = create_context(&client, &base_url, "uk-none-pl", DEFAULT_CONTEXT).await;

    // The first record has no Polish handle, so "x" is free there.
    set_scalar(&client, &base_url, &second, &polish, "handle", "x")
        .await
        .error_for_status()
        .unwrap();
    let taken = set_scalar(&client, &base_url, &first, &polish, "handle", "X").await;
    assert_eq!(taken.status(), StatusCode::CONFLICT);
    assert_eq!(
        taken.json::<Value>().await.unwrap()["error"]["details"]["conflicting_record_id"],
        second["id"]
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reparenting_a_context_can_swap_two_records_key_values(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        r#"
format_version: 1
code: uk_swap
name: Swap
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [slug]
unique_keys:
  - code: slug
    attributes: [slug]
    scope: context
attributes:
  - code: slug
    value_type: string
"#,
    )
    .await;
    let polish = create_context(&client, &base_url, "uk-swap-pl", DEFAULT_CONTEXT).await;
    let moved = create_context(&client, &base_url, "uk-swap-x", DEFAULT_CONTEXT).await;
    let slugs = |default: &str, local: &str| {
        let mut local_slug = scalar("slug", json!(local));
        local_slug["context_id"] = polish["id"].clone();
        json!([scalar("slug", json!(default)), local_slug])
    };
    let first = create_record_with(&client, &base_url, "uk_swap", slugs("a", "b")).await;
    create_record_with(&client, &base_url, "uk_swap", slugs("b", "a")).await;

    // X resolves a/b under default and b/a under Polish.
    client
        .put(format!(
            "{base_url}/contexts/{}",
            moved["id"].as_str().unwrap()
        ))
        .json(&json!({ "parent_id": polish["id"], "data": {} }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();

    let third = create_record_with(
        &client,
        &base_url,
        "uk_swap",
        json!([scalar("slug", json!("c"))]),
    )
    .await;
    let taken = set_scalar(&client, &base_url, &third, &moved, "slug", "b").await;
    assert_eq!(taken.status(), StatusCode::CONFLICT);
    assert_eq!(
        taken.json::<Value>().await.unwrap()["error"]["details"]["conflicting_record_id"],
        first["id"]
    );

    server.abort();
}

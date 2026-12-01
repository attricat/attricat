use crate::support;
use api::value_type::ValueType;
use support::*;

const ITEM: &str = r#"format_version: 1
code: presence_item
name: Presence item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: text
    value_type: string
    context_editable: all
  - code: amount
    value_type: number
  - code: count
    value_type: integer
  - code: flag
    value_type: boolean
  - code: day
    value_type: date
  - code: instant
    value_type: datetime
  - code: clock
    value_type: time
  - code: assignee
    value_type: string
    value_schema: '{"type":"string","x-attricat-principal":{"version":1,"kinds":["user","team"]}}'
  - code: parent
    value_type: relationship
    cardinality: one
    target_blueprint: presence_item
  - code: payload
    value_type: json
  - code: files
    value_type: file
"#;

async fn search(client: &Client, base: &str, filters: Value, version: Option<i64>) -> Value {
    expect_status(client.post(format!("{base}/v1/records/search"))
        .json(&json!({"blueprint":{"code":"presence_item","version":version},"filters":filters,"include_total":true,"page":{"size":100}}))
        .send().await.unwrap(), StatusCode::OK).await
}

fn assert_ids(response: &Value, expected: &[&Value]) {
    let mut actual = response["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    let mut expected = expected
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected, "{response}");
    assert_eq!(response["total_count"], expected.len());
}

fn presence(field: &str, value: bool) -> Value {
    json!([{"field":field,"operator":"is_set","value":value}])
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn scalar_presence_distinguishes_absence_from_false_zero_empty_and_restored_values(
    pool: PgPool,
) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, ITEM).await;
    let absent = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Absent")]),
    )
    .await;
    let present = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([
            scalar("name", "Present"),
            scalar("text", ""),
            scalar("amount", 0),
            scalar("count", 0),
            scalar("flag", false),
            scalar("day", "2026-10-01"),
            scalar("instant", "2026-10-01T10:00:00Z"),
            scalar("clock", json!({"time":"09:30","time_zone":"UTC"})),
            scalar("assignee", format!("user:{BOOTSTRAP_OWNER_ID}"))
        ]),
    )
    .await;
    let context = expect_status(
        client
            .post(format!("{base}/contexts"))
            .json(&json!({"code":"alternate","data":{}}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    expect_status(client.put(format!("{base}/v1/records/{}",absent["id"].as_str().unwrap()))
        .json(&json!({"values":[{"kind":"scalar","attribute_code":"text","context_id":context["id"],"value":"Only in alternate context"}]}))
        .send().await.unwrap(),StatusCode::OK).await;
    let workspace = bootstrap_workspace_id();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository =
        api::repository::AttricatRepository::system(pool.clone()).for_workspace(workspace);
    for field in [
        "text", "amount", "count", "flag", "day", "instant", "clock", "assignee",
    ] {
        for (value, expected) in [(true, &present), (false, &absent)] {
            let result = api::agent_tools::execute_read(
                &repository,
                actor,
                workspace,
                "search_records",
                json!({"blueprint":{"code":"presence_item"},"filters":presence(field,value)}),
            )
            .await
            .unwrap();
            assert_eq!(result["items"].as_array().unwrap().len(), 1);
            assert_eq!(result["items"][0]["id"], expected["id"]);
        }
        assert_ids(
            &search(&client, &base, presence(field, true), None).await,
            &[&present],
        );
        assert_ids(
            &search(&client, &base, presence(field, false), None).await,
            &[&absent],
        );
    }
    assert_ids(
        &search(
            &client,
            &base,
            json!([
                {"field":"amount","operator":"is_set","value":false},
                {"field":"name","operator":"eq","value":"Absent"},
                {"field":"flag","operator":"is_set","value":false}
            ]),
            None,
        )
        .await,
        &[&absent],
    );
    assert_ids(
        &search(
            &client,
            &base,
            json!([{"field":"assignee","operator":"eq","value":"@me"}]),
            None,
        )
        .await,
        &[&present],
    );
    for (field, value) in [
        ("amount", json!("false")),
        ("assignee", json!(0)),
        ("text", Value::Null),
        ("parent", json!(false)),
        ("files", json!("true")),
        ("payload", json!(false)),
        ("unknown", json!(false)),
    ] {
        let response=client.post(format!("{base}/v1/records/search")).json(&json!({"blueprint":{"code":"presence_item"},"filters":[{"field":field,"operator":"is_set","value":value}]})).send().await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field}: {value}"
        );
        let result = api::agent_tools::execute_read(&repository, actor, workspace, "search_records",
            json!({"blueprint":{"code":"presence_item"},"filters":[{"field":field,"operator":"is_set","value":value}]})).await;
        assert!(
            matches!(
                result,
                Err(api::agent_tools::ToolError::InvalidArguments(_))
            ),
            "{result:?}"
        );
    }
    let id = present["id"].as_str().unwrap();
    expect_status(
        client
            .put(format!("{base}/v1/records/{id}"))
            .json(&json!({"remove_values":[{"attribute_code":"assignee","context_id":null}]}))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("assignee", false), None).await,
        &[&absent, &present],
    );
    let history = get_json(&client, format!("{base}/records/{id}/values/history")).await;
    let entry = history
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["value"] == format!("user:{BOOTSTRAP_OWNER_ID}"))
        .unwrap();
    expect_status(
        client
            .post(format!(
                "{base}/records/{id}/values/history/{}/restore",
                entry["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("assignee", true), None).await,
        &[&present],
    );
    let (user, membership) = add_workspace_user(&pool).await;
    let limited = client_for(user);
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(Uuid::parse_str(id).unwrap()),
    )
    .await;
    let denied = limited
        .post(format!("{base}/v1/records/search"))
        .json(&json!({"blueprint":{"code":"presence_item"},"filters":presence("assignee",false)}))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let denied = api::agent_tools::execute_read(
        &repository,
        user,
        workspace,
        "search_records",
        json!({"blueprint":{"code":"presence_item"},"filters":presence("assignee",false)}),
    )
    .await;
    assert!(matches!(
        denied,
        Err(api::agent_tools::ToolError::Forbidden)
    ));
    expect_status(
        client
            .delete(format!("{base}/records/{id}"))
            .send()
            .await
            .unwrap(),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("assignee", false), None).await,
        &[&absent],
    );
    assert_ids(
        &search(&client, &base, presence("assignee", true), None).await,
        &[],
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn file_presence_requires_an_attached_file(pool: PgPool) {
    let (base, server) = start_server_with_object_store(
        pool.clone(),
        std::sync::Arc::new(api::storage::FakeObjectStore::available()),
    )
    .await;
    let client = authenticated_client();
    create_blueprint(&client, &base, ITEM).await;
    let named = |name: &str| json!([scalar("name", name)]);
    let absent = create_record_with(&client, &base, "presence_item", named("Absent")).await;
    let attached = create_record_with(&client, &base, "presence_item", named("Attached")).await;
    let cleared = create_record_with(&client, &base, "presence_item", named("Cleared")).await;
    let mut file_ids = Vec::new();
    for record in [&attached, &cleared] {
        let uploaded = expect_status(
            client
                .post(format!(
                    "{base}/records/{}/file-attributes/files/uploads",
                    record["id"].as_str().unwrap()
                ))
                .multipart(
                    reqwest::multipart::Form::new().part(
                        "file",
                        reqwest::multipart::Part::bytes(b"notes".to_vec())
                            .file_name("notes.txt")
                            .mime_str("text/plain")
                            .unwrap(),
                    ),
                )
                .send()
                .await
                .unwrap(),
            StatusCode::CREATED,
        )
        .await;
        file_ids.push(uploaded["files"][0]["id"].clone());
    }
    // Clearing every file leaves an active file value with no references.
    expect_status(
        client
            .put(format!(
                "{base}/records/{}/file-attributes/files/references",
                cleared["id"].as_str().unwrap()
            ))
            .json(&json!({"expected_file_ids":[file_ids[1]],"file_ids":[]}))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("files", true), None).await,
        &[&attached],
    );
    assert_ids(
        &search(&client, &base, presence("files", false), None).await,
        &[&absent, &cleared],
    );
    let workspace = bootstrap_workspace_id();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = api::repository::AttricatRepository::system(pool).for_workspace(workspace);
    let agent_search = |filters: Value| {
        api::agent_tools::execute_read(
            &repository,
            actor,
            workspace,
            "search_records",
            json!({"blueprint":{"code":"presence_item"},"filters":filters}),
        )
    };
    for (value, expected) in [(true, vec![&attached]), (false, vec![&absent, &cleared])] {
        let result = agent_search(presence("files", value)).await.unwrap();
        let mut ids: Vec<_> = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| &e["id"])
            .collect();
        let mut expected: Vec<_> = expected.iter().map(|e| &e["id"]).collect();
        ids.sort_by_key(|id| id.as_str());
        expected.sort_by_key(|id| id.as_str());
        assert_eq!(ids, expected, "files is_set {value}");
    }
    let rejected =
        agent_search(json!([{"field":"files","operator":"eq","value":"notes.txt"}])).await;
    assert!(
        matches!(
            rejected,
            Err(api::agent_tools::ToolError::InvalidArguments(_))
        ),
        "{rejected:?}"
    );
    let child = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Child"), relationship("parent", &attached)]),
    )
    .await;
    assert_ids(
        &search(
            &client,
            &base,
            json!([
                {"field":"parent.files","operator":"is_set","value":true}
            ]),
            None,
        )
        .await,
        &[&child],
    );
    for operator in ["eq", "contains"] {
        let response = client
            .post(format!("{base}/v1/records/search"))
            .json(&json!({"blueprint":{"code":"presence_item"},"filters":[{"field":"files","operator":operator,"value":"notes.txt"}]}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn presence_traverses_paths_and_preserves_version_and_blueprint_scope(pool: PgPool) {
    let (base, server) = start_server(pool).await;
    let client = authenticated_client();
    let first = create_blueprint(&client, &base, ITEM).await;
    let absent = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Absent")]),
    )
    .await;
    let present = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Present"), scalar("amount", 0)]),
    )
    .await;
    let child = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Child"), relationship("parent", &present)]),
    )
    .await;
    let empty_child = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([
            scalar("name", "Empty child"),
            relationship("parent", &absent)
        ]),
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("parent.amount", true), None).await,
        &[&child],
    );
    assert_ids(
        &search(&client, &base, presence("parent.amount", false), None).await,
        &[&absent, &present, &empty_child],
    );
    let other = create_blueprint(
        &client,
        &base,
        &ITEM.replace("presence_item", "other_family"),
    )
    .await;
    create_record(&client, &base, &other).await;
    assert_ids(
        &search(&client, &base, presence("amount", false), None).await,
        &[&absent, &child, &empty_child],
    );
    let id = first["blueprint"]["id"].as_str().unwrap();
    let definition = ITEM.replace(
        "code: amount\n    value_type: number",
        "code: amount\n    value_type: string",
    ) + "  - code: new_field\n    value_type: string\n";
    let draft = expect_status(
        client
            .post(format!("{base}/blueprints/{id}/versions"))
            .json(&json!({"definition":definition}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let version = draft["blueprint"]["version"].as_i64().unwrap();
    expect_status(
        client
            .post(format!("{base}/blueprints/{id}/versions/{version}/publish"))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let newer = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([
            scalar("name", "New"),
            scalar("amount", ""),
            scalar("new_field", "present")
        ]),
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("amount", true), None).await,
        &[&present, &newer],
    );
    assert_ids(
        &search(&client, &base, presence("amount", true), Some(1)).await,
        &[&present],
    );
    assert_ids(
        &search(&client, &base, presence("amount", true), Some(version)).await,
        &[&newer],
    );
    assert_ids(
        &search(&client, &base, presence("new_field", false), None).await,
        &[&absent, &present, &child, &empty_child],
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn presence_searches_attached_reusable_values_and_round_trips_saved_views(pool: PgPool) {
    let (base, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, ITEM).await;
    let absent = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Unattached")]),
    )
    .await;
    let present = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Attached")]),
    )
    .await;
    let draft=expect_status(client.post(format!("{base}/reusable-attributes")).json(&json!({"definition":"code: weight\nname: Weight\nvalue_type: number\nsearchable: true\ndefault_value: 0"})).send().await.unwrap(),StatusCode::CREATED).await;
    let published = expect_status(
        client
            .post(format!(
                "{base}/reusable-attribute-revisions/{}/publish",
                draft["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    expect_status(
        client
            .post(format!(
                "{base}/v1/records/{}/reusable-attributes",
                present["id"].as_str().unwrap()
            ))
            .json(&json!({"reusable_attribute_revision_id":published["id"]}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("default:weight", true), None).await,
        &[&present],
    );
    assert_ids(
        &search(&client, &base, presence("default:weight", false), None).await,
        &[&absent],
    );
    assert_ids(
        &search(
            &client,
            &base,
            json!([
                {"field":"default:weight","operator":"is_set","value":false},
                {"field":"amount","operator":"is_set","value":false}
            ]),
            None,
        )
        .await,
        &[&absent],
    );
    let state = json!({"blueprint":"presence_item","attributeFilters":presence("assignee",false)});
    let view=expect_status(client.post(format!("{base}/saved-views")).json(&json!({"kind":"explorer_search","name":"Unassigned","state":state,"visibility":"workspace"})).send().await.unwrap(),StatusCode::CREATED).await;
    let stored = get_json(
        &client,
        format!("{base}/saved-views/{}", view["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(stored["state"], state);
    let link = expect_status(
        client
            .post(format!("{base}/view-state-links"))
            .json(&json!({"kind":"explorer_search","state":state}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let linked = get_json(
        &client,
        format!("{base}/view-state-links/{}", link["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(linked["state"], state);
    for value in [json!("false"), json!(0)] {
        let bad=client.post(format!("{base}/saved-views")).json(&json!({"kind":"explorer_search","name":"Invalid presence","visibility":"workspace","state":{"blueprint":"presence_item","attributeFilters":[{"field":"assignee","operator":"is_set","value":value}]}})).send().await.unwrap();
        assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn absence_is_scoped_and_paginated_and_requires_no_reachable_value(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let definition = format!(
        "{ITEM}  - code: children\n    value_type: relationship\n    cardinality: many\n    target_blueprint: presence_item\n"
    );
    let blueprint = create_blueprint(&client, &base, &definition).await;
    let absent = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Absent")]),
    )
    .await;
    let present = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Present"), scalar("amount", 0)]),
    )
    .await;
    let mixed = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([
            scalar("name", "Mixed children"),
            relationship("children", &absent),
            relationship("children", &present)
        ]),
    )
    .await;
    let empty = create_record_with(
        &client,
        &base,
        "presence_item",
        json!([
            scalar("name", "Empty child"),
            relationship("children", &absent)
        ]),
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("children.amount", true), None).await,
        &[&mixed],
    );
    assert_ids(
        &search(&client, &base, presence("children.amount", false), None).await,
        &[&absent, &present, &empty],
    );
    let mut cursor = Value::Null;
    let mut ids = Vec::new();
    loop {
        assert!(ids.len() < 4, "pagination did not terminate");
        let page=expect_status(client.post(format!("{base}/v1/records/search"))
            .json(&json!({"blueprint":{"code":"presence_item"},"filters":presence("children.amount",false),"page":{"size":1,"cursor":cursor},"include_total":true}))
            .send().await.unwrap(),StatusCode::OK).await;
        if cursor.is_null() {
            assert_eq!(page["total_count"], 3);
        }
        ids.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["id"].as_str().unwrap().to_owned()),
        );
        cursor = page["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    ids.sort();
    let mut expected = [&absent, &present, &empty]
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .to_vec();
    expected.sort();
    assert_eq!(ids, expected);
    // Exercise repository isolation even when passed another workspace's known blueprint ID.
    let other_workspace = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces(id,slug,name,login_identifier) VALUES($1,'presence-other','Presence other','presence-other.local')")
        .bind(other_workspace).execute(&pool).await.unwrap();
    let system = api::repository::AttricatRepository::system(pool);
    system.initialize_workspace(other_workspace).await.unwrap();
    let other = system.for_workspace(other_workspace);
    let context = other.search_context("default").await.unwrap().unwrap();
    for value in ["true", "false"] {
        let filter = api::repository::RecordSearchFilter {
            field: "amount".into(),
            reverse: None,
            reusable: false,
            relationship_path: vec![],
            leaf_field: "amount".into(),
            operator: "is_set".into(),
            value_type: ValueType::Number,
            value: value.into(),
        };
        let blueprint_id = Uuid::parse_str(blueprint["blueprint"]["id"].as_str().unwrap()).unwrap();
        let filters = api::repository::ResolvedRecordFilters {
            filters: vec![filter],
            ..api::repository::ResolvedRecordFilters::in_context(context.clone())
        };
        let ids = other
            .matching_record_ids(
                blueprint_id,
                None,
                api::repository::RecordMatching {
                    ids: None,
                    filters: Some(&filters),
                    broad: false,
                },
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(ids.is_empty());
    }
    expect_status(
        client
            .delete(format!(
                "{base}/records/{}",
                present["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert_ids(
        &search(&client, &base, presence("children.amount", true), None).await,
        &[],
    );
    assert_ids(
        &search(&client, &base, presence("children.amount", false), None).await,
        &[&absent, &mixed, &empty],
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn filters_narrow_every_sort_and_cursor_page_without_narrowing_outdated_counts(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    // A table column through `parent` needs its target published first.
    let blueprint = create_blueprint(&client, &base, ITEM).await;
    let id = blueprint["blueprint"]["id"].as_str().unwrap();
    let publish = |definition: String| {
        let client = &client;
        let base = &base;
        async move {
            let revision = expect_status(
                client
                    .post(format!("{base}/blueprints/{id}/versions"))
                    .json(&json!({"definition": definition}))
                    .send()
                    .await
                    .unwrap(),
                StatusCode::CREATED,
            )
            .await;
            let version = revision["blueprint"]["version"].as_i64().unwrap();
            expect_status(
                client
                    .post(format!("{base}/blueprints/{id}/versions/{version}/publish"))
                    .send()
                    .await
                    .unwrap(),
                StatusCode::OK,
            )
            .await;
            version
        }
    };
    let definition = ITEM.replacen(
        "attributes:",
        "  table:\n    type: table\n    columns:\n      - {field: name, label: Name}\n      - {field: amount, label: Amount}\n      - {field: parent.name, label: Parent}\nattributes:",
        1,
    );
    let filtered_version = publish(definition.clone()).await;
    let create = |values: Value| create_record_with(&client, &base, "presence_item", values);
    let root = create(json!([scalar("name", "Root"), scalar("amount", 1)])).await;
    let apple = create(json!([
        scalar("name", "Apple"),
        scalar("amount", 5),
        relationship("parent", &root)
    ]))
    .await;
    let banana = create(json!([
        scalar("name", "Banana"),
        scalar("amount", 7),
        relationship("parent", &root)
    ]))
    .await;
    let cherry = create(json!([scalar("name", "Cherry"), scalar("amount", 9)])).await;
    let date = create(json!([
        scalar("name", "Date"),
        relationship("parent", &root)
    ]))
    .await;

    let at_least_five = json!({"field": "amount", "operator": "gte", "value": 5});
    let under_root = json!({"field": "parent.name", "operator": "eq", "value": "Root"});
    let linked_to_root =
        json!({"field": "parent", "selected_target_ids": [root["id"].as_str().unwrap()]});
    let cases = [
        (
            json!({"filters": [at_least_five]}),
            vec![&apple, &banana, &cherry],
        ),
        (
            json!({"filters": [{"field": "amount", "operator": "is_set", "value": false}]}),
            vec![&date],
        ),
        (
            json!({"filters": [under_root]}),
            vec![&apple, &banana, &date],
        ),
        (
            json!({"relationship_filters": [linked_to_root]}),
            vec![&apple, &banana, &date],
        ),
        // Every branch's parameters line up, and all of them must match.
        (
            json!({"filters": [at_least_five, under_root], "relationship_filters": [linked_to_root]}),
            vec![&apple, &banana],
        ),
        // A text query and filters narrow each other.
        (
            json!({"query": "Apple", "filters": [at_least_five]}),
            vec![&apple],
        ),
        (json!({"query": "Date", "filters": [at_least_five]}), vec![]),
    ];
    let sorts = [
        Value::Null,
        json!({"field": "name", "direction": "asc"}),
        json!({"field": "amount", "direction": "desc"}),
        json!({"field": "parent.name", "direction": "asc"}),
        json!({"field": "blueprint_version", "direction": "desc"}),
        json!({"field": "system_tag:attricat.sample", "direction": "asc"}),
    ];
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = api::repository::AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id());
    let blueprint_code = api::model::SearchBlueprint {
        code: "presence_item".to_owned(),
        version: None,
    };
    for (request, expected) in &cases {
        let field = |name: &str| request.get(name).cloned().unwrap_or_else(|| json!([]));
        let filters: Vec<api::model::SearchFilter> =
            serde_json::from_value(field("filters")).unwrap();
        let relationship_filters: Vec<api::model::RelationshipFilter> =
            serde_json::from_value(field("relationship_filters")).unwrap();
        let scope = repository
            .resolve_search_scope(api::repository::SearchScopeRequest {
                blueprint: &blueprint_code,
                query: request["query"].as_str(),
                filters: &filters,
                relationship_filters: &relationship_filters,
                context_code: "default",
                actor,
            })
            .await
            .unwrap();
        let mut expected: Vec<_> = expected
            .iter()
            .map(|row| row["id"].as_str().unwrap().parse::<Uuid>().unwrap())
            .collect();
        expected.sort();
        for sort in &sorts {
            let sort: Option<api::model::SearchSort> =
                serde_json::from_value(sort.clone()).unwrap();
            // Matches few enough to load, and more than that, inside each statement.
            for loaded_filter_matches in [api::repository::MAX_LOADED_FILTER_MATCHES, 0] {
                let mut ids = Vec::new();
                let mut cursor: Option<String> = None;
                loop {
                    assert!(ids.len() <= expected.len(), "{request} {sort:?}: {ids:?}");
                    let page = repository
                        .search_page(
                            &scope,
                            api::repository::SearchPageRequest {
                                code: "presence_item",
                                system_tags: &[],
                                outdated: false,
                                export_status: None,
                                data_quality: None,
                                sort: sort.as_ref(),
                                cursor: cursor.as_deref(),
                                limit: 1,
                                loaded_filter_matches,
                                include_total: true,
                                include_previews: false,
                            },
                            &|_| {},
                        )
                        .await
                        .unwrap();
                    if cursor.is_none() {
                        assert_eq!(
                            page.total_count,
                            Some(expected.len() as i64),
                            "{request} {sort:?}"
                        );
                    }
                    ids.extend(page.items.iter().map(|row| row.id));
                    cursor = page.next_cursor;
                    if cursor.is_none() {
                        break;
                    }
                }
                ids.sort();
                assert_eq!(ids, expected, "{request} {sort:?} {loaded_filter_matches}");
            }
        }
    }

    // A tree facet's selection applies together with a filter.
    let context: Uuid =
        sqlx::query_scalar("SELECT id FROM attribute_contexts WHERE code = 'default'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let faceted = expect_status(
        client
            .post(format!("{base}/v1/records/search"))
            .json(&json!({
                "blueprint": {"code": "presence_item"},
                "filters": [at_least_five],
                "relationship_tree_facets": [{
                    "hierarchy_field": "parent",
                    "context_id": context,
                    "selected_target_ids": [root["id"]],
                }],
                "include_total": true,
                "page": {"size": 100},
            }))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    assert_ids(&faceted, &[&apple, &banana]);

    // The hidden-outdated count covers every older record, not only the filter's.
    let version = publish(format!(
        "{definition}  - code: extra\n    value_type: string\n"
    ))
    .await;
    let current = search(&client, &base, json!([at_least_five]), Some(version)).await;
    assert_ids(&current, &[]);
    assert_eq!(current["hidden_outdated_count"], 5);
    assert_ids(
        &search(
            &client,
            &base,
            json!([at_least_five]),
            Some(filtered_version),
        )
        .await,
        &[&apple, &banana, &cherry],
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn filters_resolve_contexts_pinned_revisions_and_deleted_targets(pool: PgPool) {
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let definition = ITEM.replacen(
        "  - code: text\n    value_type: string\n    context_editable: all\n",
        "  - code: text\n    value_type: string\n    context_editable: all\n  - code: strict\n    value_type: string\n    context_editable: all\n    context_fallback: none\n",
        1,
    );
    let blueprint = create_blueprint(&client, &base, &definition).await;
    let context = expect_status(
        client
            .post(format!("{base}/contexts"))
            .json(&json!({"code": "presence_child", "data": {}}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let in_child = |code: &str, value: &str| json!({"kind": "scalar", "attribute_code": code, "context_id": context["id"], "value": value});
    let create = |values: Value| create_record_with(&client, &base, "presence_item", values);
    let inherited = create(json!([
        scalar("name", "Inherited"),
        scalar("text", "base"),
        scalar("strict", "base")
    ]))
    .await;
    let overridden = create(json!([
        scalar("name", "Overridden"),
        scalar("text", "base"),
        scalar("strict", "base"),
        in_child("text", "child"),
        in_child("strict", "child")
    ]))
    .await;
    let search_in = |filters: Value, context_code: &'static str| {
        let request = client
            .post(format!("{base}/v1/records/search"))
            .json(&json!({
                "blueprint": {"code": "presence_item"},
                "context_code": context_code,
                "filters": filters,
                "include_total": true,
                "page": {"size": 100},
            }));
        async move { expect_status(request.send().await.unwrap(), StatusCode::OK).await }
    };
    let eq = |field: &str, value: &str| json!([{"field": field, "operator": "eq", "value": value}]);

    // The nearest context with a value wins, so an override hides the value it
    // replaced, and a record without one falls back.
    assert_ids(
        &search_in(eq("text", "base"), "default").await,
        &[&inherited, &overridden],
    );
    assert_ids(
        &search_in(eq("text", "base"), "presence_child").await,
        &[&inherited],
    );
    assert_ids(
        &search_in(eq("text", "child"), "presence_child").await,
        &[&overridden],
    );
    // Without fallback, only the requested context's own value counts.
    assert_ids(
        &search_in(eq("strict", "base"), "presence_child").await,
        &[],
    );
    assert_ids(
        &search_in(eq("strict", "child"), "presence_child").await,
        &[&overridden],
    );
    assert_ids(
        &search_in(presence("strict", false), "presence_child").await,
        &[&inherited],
    );

    // Each hop reads the revision its record is pinned to.
    let old_target = create(json!([scalar("name", "Target"), scalar("text", "old")])).await;
    let old_source = create(json!([
        scalar("name", "Old"),
        relationship("parent", &old_target)
    ]))
    .await;
    let id = blueprint["blueprint"]["id"].as_str().unwrap();
    let revision = expect_status(
        client
            .post(format!("{base}/blueprints/{id}/versions"))
            .json(&json!({"definition": format!("{definition}  - code: extra\n    value_type: string\n")}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let version = revision["blueprint"]["version"].as_i64().unwrap();
    expect_status(
        client
            .post(format!("{base}/blueprints/{id}/versions/{version}/publish"))
            .send()
            .await
            .unwrap(),
        StatusCode::OK,
    )
    .await;
    let new_target = create(json!([scalar("name", "Target"), scalar("text", "new")])).await;
    let new_source = create(json!([
        scalar("name", "New"),
        relationship("parent", &new_target)
    ]))
    .await;
    assert_ids(
        &search_in(eq("parent.name", "Target"), "default").await,
        &[&old_source, &new_source],
    );
    assert_ids(
        &search_in(eq("parent.text", "old"), "default").await,
        &[&old_source],
    );
    assert_ids(
        &search_in(eq("parent.text", "new"), "default").await,
        &[&new_source],
    );
    let current = search(&client, &base, eq("parent.name", "Target"), Some(version)).await;
    assert_ids(&current, &[&new_source]);

    // A deleted target no longer matches, and the path then counts as absent.
    expect_status(
        client
            .delete(format!(
                "{base}/records/{}",
                old_target["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::NO_CONTENT,
    )
    .await;
    assert_ids(
        &search_in(eq("parent.name", "Target"), "default").await,
        &[&new_source],
    );
    let absent = search_in(presence("parent.name", false), "default").await;
    assert!(
        absent["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == old_source["id"]),
        "{absent}"
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn searches_past_the_loaded_limit_keep_totals_and_pages(pool: PgPool) {
    const LOADED: i64 = 3;
    let (base, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, ITEM).await;
    create_record_with(
        &client,
        &base,
        "presence_item",
        json!([scalar("name", "Other"), scalar("amount", 2)]),
    )
    .await;
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository =
        api::repository::AttricatRepository::system(pool).for_workspace(bootstrap_workspace_id());
    let blueprint = api::model::SearchBlueprint {
        code: "presence_item".to_owned(),
        version: None,
    };
    let filters: Vec<api::model::SearchFilter> =
        serde_json::from_value(json!([{"field": "amount", "operator": "eq", "value": 1}])).unwrap();
    let mut expected = Vec::new();
    // Past the limit alone, then enough matches for the sample to call it broad.
    for matches in [LOADED + 3, LOADED + 15] {
        for index in expected.len() as i64..matches {
            let record = create_record_with(
                &client,
                &base,
                "presence_item",
                json!([
                    scalar("name", format!("Wanted {index}")),
                    scalar("amount", 1)
                ]),
            )
            .await;
            expected.push(record["id"].as_str().unwrap().parse::<Uuid>().unwrap());
        }
        expected.sort();
        for (query, filters) in [(None, &filters[..]), (Some("Wanted"), &[][..])] {
            let scope = repository
                .resolve_search_scope(api::repository::SearchScopeRequest {
                    blueprint: &blueprint,
                    query,
                    filters,
                    relationship_filters: &[],
                    context_code: "default",
                    actor,
                })
                .await
                .unwrap();
            let mut ids = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let page = repository
                    .search_page(
                        &scope,
                        api::repository::SearchPageRequest {
                            code: "presence_item",
                            system_tags: &[],
                            outdated: false,
                            export_status: None,
                            data_quality: None,
                            sort: None,
                            cursor: cursor.as_deref(),
                            limit: 2,
                            loaded_filter_matches: LOADED,
                            include_total: true,
                            include_previews: false,
                        },
                        &|_| {},
                    )
                    .await
                    .unwrap();
                if cursor.is_none() {
                    assert_eq!(page.total_count, Some(expected.len() as i64));
                }
                ids.extend(page.items.iter().map(|row| row.id));
                cursor = page.next_cursor;
                if cursor.is_none() {
                    break;
                }
            }
            ids.sort();
            assert_eq!(ids, expected, "{query:?}");
        }
    }
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn disabling_jit_lasts_for_the_connection(pool: PgPool) {
    let mut connection = pool.acquire().await.unwrap();
    api::disable_jit(&mut connection).await.unwrap();
    let setting: String = sqlx::query_scalar("SHOW jit")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    assert_eq!(setting, "off");
}

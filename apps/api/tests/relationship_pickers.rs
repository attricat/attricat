//! What a relationship picker offers and shows: labels that name values of
//! linked records (`dropdown_option` paths), plain search terms that match
//! through them, and `picker_filter` conditions on the offered targets.

use crate::support;

use support::*;

const PRODUCT: &str = r#"
format_version: 1
code: lp_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: code
    value_type: string
  - code: weight
    value_type: number
"#;

/// A stock item labelled by its number and its product's name and code.
const STOCK_ITEM: &str = r#"
format_version: 1
code: lp_stock_item
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number, product.name, product.code]
attributes:
  - code: number
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: lp_product
    cardinality: one
  - code: quantity
    value_type: number
"#;

/// A document whose picker offers only stock items holding stock.
const ISSUE: &str = r#"
format_version: 1
code: lp_issue
name: Issue
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: stock_item
    value_type: relationship
    target_blueprint: lp_stock_item
    cardinality: one
    picker_filter:
      - {field: quantity, operator: gt, value: 0}
"#;

async fn draft_response(client: &Client, base_url: &str, definition: &str) -> reqwest::Response {
    client
        .post(format!("{base_url}/blueprints"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap()
}

/// The message of a refused draft or publication of `definition`.
async fn refusal(client: &Client, base_url: &str, definition: &str) -> String {
    let response = draft_response(client, base_url, definition).await;
    let body = if response.status() == StatusCode::CREATED {
        let draft: Value = response.json().await.unwrap();
        expect_status(
            client
                .post(format!(
                    "{base_url}/blueprints/{}/versions/{}/publish",
                    draft["blueprint"]["id"].as_str().unwrap(),
                    draft["blueprint"]["version"].as_i64().unwrap(),
                ))
                .send()
                .await
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await
    } else {
        expect_status(response, StatusCode::UNPROCESSABLE_ENTITY).await
    };
    body["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

async fn product(client: &Client, base_url: &str, name: &str, code: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "lp_product",
        json!([scalar("name", name), scalar("code", code)]),
    )
    .await
}

async fn stock_item(client: &Client, base_url: &str, number: &str, product: &Value) -> Value {
    create_record_with(
        client,
        base_url,
        "lp_stock_item",
        json!([scalar("number", number), relationship("product", product)]),
    )
    .await
}

/// The default-context labels of `records`, by ID, as `client` reads them.
async fn labels(client: &Client, base_url: &str, records: &[&Value]) -> Vec<Value> {
    let body = expect_success(
        client
            .post(format!("{base_url}/records/labels"))
            .json(&json!({"record_ids": records.iter().map(|record| &record["id"]).collect::<Vec<_>>()}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    records
        .iter()
        .map(|record| {
            body["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == record["id"])
                .map(|item| item["display"]["default"].clone())
                .unwrap_or(Value::Null)
        })
        .collect()
}

/// The IDs and default labels of the stock items a plain search finds.
async fn search(client: &Client, base_url: &str, query: &str) -> Vec<(String, Value)> {
    let body = expect_success(
        client
            .post(format!("{base_url}/records/search"))
            .json(&json!({
                "blueprint": {"code": "lp_stock_item"},
                "query": query,
                "page": {"size": 25},
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let mut found: Vec<(String, Value)> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["id"].as_str().unwrap().to_owned(),
                item["display"]["default"].clone(),
            )
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn id(record: &Value) -> String {
    record["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn labels_show_linked_values_and_follow_their_changes(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    let stock = create_blueprint(&client, &base_url, STOCK_ITEM).await;
    assert_eq!(
        stock["blueprint"]["views"]["dropdown_option"]["fields"],
        json!(["number", "product.name", "product.code"])
    );
    let bolt = product(&client, &base_url, "Bolt M8", "B-8").await;
    let bolts = stock_item(&client, &base_url, "STK-1", &bolt).await;
    assert_eq!(
        labels(&client, &base_url, &[&bolts]).await,
        [json!("STK-1 · Bolt M8 · B-8")]
    );
    // Search results and pickers show the same label.
    assert_eq!(
        search(&client, &base_url, "STK-1").await,
        [(id(&bolts), json!("STK-1 · Bolt M8 · B-8"))]
    );

    // Renaming the product changes the label without saving the stock item.
    expect_success(
        client
            .put(format!("{base_url}/records/{}", id(&bolt)))
            .json(&json!({"values": [scalar("name", "Bolt M10")]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        labels(&client, &base_url, &[&bolts]).await,
        [json!("STK-1 · Bolt M10 · B-8")]
    );

    // A stock item without a product shows its own fields only.
    let loose = create_record_with(
        &client,
        &base_url,
        "lp_stock_item",
        json!([scalar("number", "STK-2")]),
    )
    .await;
    assert_eq!(
        labels(&client, &base_url, &[&loose]).await,
        [json!("STK-2")]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn plain_terms_match_through_label_paths(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    create_blueprint(&client, &base_url, STOCK_ITEM).await;
    let bolt = product(&client, &base_url, "Bolt M8", "B-8").await;
    let nut = product(&client, &base_url, "Nut M8", "N-8").await;
    let bolts = stock_item(&client, &base_url, "STK-1", &bolt).await;
    let nuts = stock_item(&client, &base_url, "STK-2", &nut).await;

    let ids = |found: Vec<(String, Value)>| found.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    // By the product's name or code, as well as the item's own number.
    assert_eq!(ids(search(&client, &base_url, "bolt").await), [id(&bolts)]);
    assert_eq!(ids(search(&client, &base_url, "N-8").await), [id(&nuts)]);
    assert_eq!(ids(search(&client, &base_url, "STK-2").await), [id(&nuts)]);
    let mut both = vec![id(&bolts), id(&nuts)];
    both.sort();
    assert_eq!(ids(search(&client, &base_url, "M8").await), both);
    // Every term must match, each in its own way.
    assert_eq!(
        ids(search(&client, &base_url, "M8 STK-1").await),
        [id(&bolts)]
    );
    assert!(search(&client, &base_url, "washer").await.is_empty());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn labels_and_search_hide_values_the_reader_cannot_read(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let products = create_blueprint(&owner, &base_url, PRODUCT).await;
    let stock = create_blueprint(&owner, &base_url, STOCK_ITEM).await;
    let bolt = product(&owner, &base_url, "Bolt M8", "B-8").await;
    let nut = product(&owner, &base_url, "Nut M8", "N-8").await;
    let bolts = stock_item(&owner, &base_url, "STK-1", &bolt).await;
    let nuts = stock_item(&owner, &base_url, "STK-2", &nut).await;
    let blueprint_id = |blueprint: &Value| {
        Uuid::parse_str(blueprint["blueprint"]["id"].as_str().unwrap()).unwrap()
    };

    // A reader of the stock items, and of one product only.
    let (reader_id, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::BlueprintFamily(blueprint_id(&stock)),
    )
    .await;
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(record_uuid(&bolt)),
    )
    .await;
    let reader = client_for(reader_id);
    assert_eq!(
        labels(&reader, &base_url, &[&bolts, &nuts]).await,
        [json!("STK-1 · Bolt M8 · B-8"), json!("STK-2")]
    );
    // Searching the records API needs a workspace-wide read, so a scoped
    // reader searches through the repository, as an agent tool does.
    let workspace_id = bootstrap_workspace_id();
    let scoped = api::repository::AttricatRepository::new(pool.clone(), workspace_id)
        .with_authorization_actor(api::repository::AuthorizationActor {
            user_id: reader_id,
            token_id: None,
        });
    let stock_blueprint = scoped
        .get_blueprint_by_code("lp_stock_item")
        .await
        .unwrap()
        .unwrap();
    let found = |query: &'static str| {
        let scoped = scoped.clone();
        let stock_blueprint = stock_blueprint.clone();
        async move {
            let mut ids: Vec<String> = scoped
                .text_query_record_ids(&stock_blueprint, None, query, 25)
                .await
                .unwrap()
                .into_iter()
                .map(|id| id.to_string())
                .collect();
            ids.sort();
            ids
        }
    };
    // The unreadable product's name finds nothing, the readable one's does.
    assert!(found("nut").await.is_empty());
    assert_eq!(found("M8").await, [id(&bolts)]);
    assert_eq!(found("bolt").await, [id(&bolts)]);
    // The item's own number still finds it.
    assert_eq!(found("STK-2").await, [id(&nuts)]);

    // With the product family readable too, both match by name.
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::BlueprintFamily(blueprint_id(&products)),
    )
    .await;
    assert_eq!(found("nut").await, [id(&nuts)]);
    assert_eq!(
        labels(&reader, &base_url, &[&nuts]).await,
        [json!("STK-2 · Nut M8 · N-8")]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn label_paths_and_picker_filters_are_checked(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    for (index, (from, to, expected)) in [
        ("product.code]", "product.missing]", "missing"),
        (
            "product.code]",
            "product.name.code]",
            "views.dropdown_option field 'product.name.code'",
        ),
        (
            "product.code]",
            "number.code]",
            "must be one to three relationships",
        ),
        (
            "product.code]",
            "a.b.c.d.e]",
            "must be one to three relationships",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let definition = STOCK_ITEM.replace(from, to).replace(
            "code: lp_stock_item\n",
            &format!("code: lp_stock_item_{index}\n"),
        );
        assert_ne!(definition, STOCK_ITEM);
        let message = refusal(&client, &base_url, &definition).await;
        assert!(message.contains(expected), "{to}: {message}");
    }
    let many = STOCK_ITEM
        .replace(
            "    target_blueprint: lp_product\n    cardinality: one\n",
            "    target_blueprint: lp_product\n    cardinality: many\n",
        )
        .replace("code: lp_stock_item\n", "code: lp_stock_item_many\n");
    assert!(
        refusal(&client, &base_url, &many)
            .await
            .contains("must be one to three relationships with cardinality: one")
    );
    create_blueprint(&client, &base_url, STOCK_ITEM).await;

    // Picker filters name the target's attributes with fitting operators.
    for (index, (from, to, expected)) in [
        (
            "field: quantity",
            "field: missing",
            "'missing' is not an attribute of 'lp_stock_item'",
        ),
        (
            "operator: gt",
            "operator: contains",
            "operator 'contains' does not apply to number",
        ),
        (
            "value: 0",
            "value: zero",
            "value of 'quantity' is not a valid number",
        ),
        (
            "operator: gt",
            "operator: near",
            "needs one of the operators",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let definition = ISSUE
            .replace(from, to)
            .replace("code: lp_issue\n", &format!("code: lp_issue_{index}\n"));
        assert_ne!(definition, ISSUE);
        let message = refusal(&client, &base_url, &definition).await;
        assert!(message.contains(expected), "{to}: {message}");
    }
    let several = ISSUE
        .replace(
            "    target_blueprint: lp_stock_item\n",
            "    target_blueprints: [lp_stock_item, lp_product]\n",
        )
        .replace("code: lp_issue\n", "code: lp_issue_several\n");
    assert!(
        refusal(&client, &base_url, &several)
            .await
            .contains("exactly one target blueprint")
    );
    let issue = create_blueprint(&client, &base_url, ISSUE).await;
    let stock_item = issue["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|attribute| attribute["code"] == "stock_item")
        .unwrap()
        .clone();
    assert_eq!(
        stock_item["picker_filter"],
        json!([{"field": "quantity", "operator": "gt", "value": 0}])
    );

    // The filter shapes the picker only: a save may link any stock item.
    let bolt = product(&client, &base_url, "Bolt M8", "B-8").await;
    let empty = create_record_with(
        &client,
        &base_url,
        "lp_stock_item",
        json!([
            scalar("number", "STK-9"),
            relationship("product", &bolt),
            scalar("quantity", 0)
        ]),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "lp_issue",
        json!([scalar("number", "I-1"), relationship("stock_item", &empty)]),
    )
    .await;
    server.abort();
}

/// Publishes a new revision of a blueprint and returns the publish response.
async fn publish_revision(
    client: &Client,
    base_url: &str,
    blueprint: &Value,
    definition: &str,
) -> Value {
    let id = blueprint["blueprint"]["id"].as_str().unwrap();
    let draft: Value = client
        .post(format!("{base_url}/blueprints/{id}/versions"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let version = draft["blueprint"]["version"].as_i64().unwrap();
    client
        .post(format!(
            "{base_url}/blueprints/{id}/versions/{version}/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_a_target_warns_about_picker_filters_it_no_longer_fits(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, PRODUCT).await;
    let stock_item = create_blueprint(&client, &base_url, STOCK_ITEM).await;
    let issue = create_blueprint(&client, &base_url, ISSUE).await;

    let renamed = publish_revision(
        &client,
        &base_url,
        &stock_item,
        &STOCK_ITEM.replace("Stock item", "Stock line"),
    )
    .await;
    assert_eq!(renamed["reference_warnings"], json!([]));

    // Publication goes ahead; the issue's picker would fail, so it is named.
    let without_quantity = publish_revision(
        &client,
        &base_url,
        &stock_item,
        &STOCK_ITEM.replace("  - code: quantity\n", "  - code: on_hand\n"),
    )
    .await;
    assert_eq!(without_quantity["blueprint"]["version"], 3);
    assert_eq!(
        without_quantity["reference_warnings"],
        json!([{
            "blueprint_id": issue["blueprint"]["id"],
            "blueprint_code": "lp_issue",
            "blueprint_name": "Issue",
            "attribute_code": "stock_item",
            "setting": "picker_filter",
            "message": "relationship attribute 'stock_item' has an invalid picker_filter: 'quantity' is not an attribute of 'lp_stock_item'",
        }])
    );
    server.abort();
}

/// A task whose picker offers only open tasks; `{open}` is its open flag.
fn task_definition(parent_filter: &str, open: &str) -> String {
    format!(
        r#"
format_version: 1
code: lp_task
name: Task
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: parent
    value_type: relationship
    target_blueprint: lp_task
    cardinality: one
{parent_filter}{open}"#
    )
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_picker_filter_on_its_own_blueprint_is_checked_against_the_new_revision(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let filter = "    picker_filter:\n      - {field: open, operator: eq, value: true}\n";
    let open = "  - code: open\n    value_type: boolean\n";
    let task = create_blueprint(&client, &base_url, &task_definition("", "")).await;
    let id = task["blueprint"]["id"].as_str().unwrap();
    let publish_as = async |definition: String, expected: StatusCode| -> Value {
        let draft = expect_status(
            client
                .post(format!("{base_url}/blueprints/{id}/versions"))
                .json(&json!({ "definition": definition }))
                .send()
                .await
                .unwrap(),
            StatusCode::CREATED,
        )
        .await;
        expect_status(
            client
                .post(format!(
                    "{base_url}/blueprints/{id}/versions/{}/publish",
                    draft["blueprint"]["version"]
                ))
                .send()
                .await
                .unwrap(),
            expected,
        )
        .await
    };

    // The filter and the attribute it names arrive in the same revision.
    publish_as(task_definition(filter, open), StatusCode::OK).await;
    // The filter cannot outlive the attribute.
    let refused = publish_as(
        task_definition(filter, ""),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("'open' is not an attribute of 'lp_task'"),
        "{refused}"
    );
    server.abort();
}

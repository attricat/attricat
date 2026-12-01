//! Reverse hops in search selectors and filters: orders found by the items on
//! their order lines, although an order holds no relationship to its lines.

use crate::support;

use api::model::{RelationshipFilter, SearchBlueprint};
use api::repository::{AttricatRepository, AuthorizationActor, SearchScopeRequest};
use reqwest::StatusCode;
use support::*;

const CATEGORY: &str = r#"
format_version: 1
code: rh_category
name: Category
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
    target_blueprint: rh_category
    cardinality: one
"#;

const ITEM: &str = r#"
format_version: 1
code: rh_item
name: Item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: rh_category
    cardinality: one
"#;

/// An order holds no relationship to its lines. Its `rh_promo` relationship
/// is named like the promo blueprint, which links to orders as well.
const ORDER: &str = r#"
format_version: 1
code: rh_order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: rh_promo
    value_type: relationship
    target_blueprint: rh_item
    cardinality: one
"#;

const ORDER_LINE: &str = r#"
format_version: 1
code: rh_order_line
name: OrderLine
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: rh_order
    cardinality: one
  - code: item
    value_type: relationship
    target_blueprint: rh_item
    cardinality: one
  - code: quantity
    value_type: integer
"#;

/// Links to orders through one relationship, so `rh_promo` could be a
/// reverse hop if the order's own relationship didn't come first.
const PROMO: &str = r#"
format_version: 1
code: rh_promo
name: Promo
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: order
    value_type: relationship
    target_blueprint: rh_order
    cardinality: one
"#;

/// Links to orders through two relationships, so a reverse hop through it
/// can't say which to follow.
const TRANSFER: &str = r#"
format_version: 1
code: rh_transfer
name: Transfer
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: from_order
    value_type: relationship
    target_blueprint: rh_order
    cardinality: one
  - code: to_order
    value_type: relationship
    target_blueprint: rh_order
    cardinality: one
"#;

struct Catalog {
    blueprints: Vec<Value>,
    tools: Value,
    widget: Value,
    gadget: Value,
    gizmo: Value,
    /// Lines: widget × 2 and gadget × 7.
    first: Value,
    first_widget_line: Value,
    /// A line: widget × 1.
    second: Value,
    /// A line: gadget × 1, and a deleted widget line.
    third: Value,
    /// A gizmo line, and a widget line whose link to it is no longer active.
    fourth: Value,
}

impl Catalog {
    fn blueprint_id(&self, code: &str) -> Uuid {
        let blueprint = self
            .blueprints
            .iter()
            .find(|blueprint| blueprint["blueprint"]["code"] == code)
            .unwrap();
        Uuid::parse_str(blueprint["blueprint"]["id"].as_str().unwrap()).unwrap()
    }
}

async fn catalog(client: &Client, base_url: &str) -> Catalog {
    let mut blueprints = Vec::new();
    for definition in [CATEGORY, ITEM, ORDER, ORDER_LINE, PROMO, TRANSFER] {
        blueprints.push(create_blueprint(client, base_url, definition).await);
    }
    let tools = create_record_with(
        client,
        base_url,
        "rh_category",
        json!([scalar("name", "Tools")]),
    )
    .await;
    let item = |name: &'static str| {
        let tools = &tools;
        async move {
            create_record_with(
                client,
                base_url,
                "rh_item",
                json!([scalar("name", name), relationship("category", tools)]),
            )
            .await
        }
    };
    let widget = item("Widget").await;
    let gadget = item("Gadget").await;
    let gizmo = create_record_with(
        client,
        base_url,
        "rh_item",
        json!([scalar("name", "Gizmo")]),
    )
    .await;
    let order = |number: &'static str| async move {
        create_record_with(
            client,
            base_url,
            "rh_order",
            json!([scalar("number", number)]),
        )
        .await
    };
    let first = order("O-1").await;
    let second = order("O-2").await;
    let third = order("O-3").await;
    let fourth = order("O-4").await;
    let line = |order: &Value, item: &Value, quantity: i64| {
        let values = json!([
            relationship("order", order),
            relationship("item", item),
            scalar("quantity", quantity),
        ]);
        async move { create_record_with(client, base_url, "rh_order_line", values).await }
    };
    let first_widget_line = line(&first, &widget, 2).await;
    line(&first, &gadget, 7).await;
    line(&second, &widget, 1).await;
    line(&third, &gadget, 1).await;
    let deleted = line(&third, &widget, 9).await;
    expect_success(
        client
            .delete(format!(
                "{base_url}/records/{}",
                deleted["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    line(&fourth, &gizmo, 1).await;
    let unlinked = line(&fourth, &widget, 9).await;
    expect_success(
        client
            .post(format!(
                "{base_url}/records/{}/relationships/replace",
                unlinked["id"].as_str().unwrap()
            ))
            .json(&json!({"relationships": [{"attribute_code": "order", "target_record_ids": []}]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    Catalog {
        blueprints,
        tools,
        widget,
        gadget,
        gizmo,
        first,
        first_widget_line,
        second,
        third,
        fourth,
    }
}

/// The sorted IDs of the orders a search returns.
async fn order_ids(client: &Client, base_url: &str, body: Value) -> Vec<String> {
    let mut body = body;
    body["blueprint"] = json!({"code": "rh_order"});
    body["page"] = json!({"size": 25});
    let response = expect_success(
        client
            .post(format!("{base_url}/v1/records/search"))
            .json(&body)
            .send()
            .await
            .unwrap(),
    )
    .await;
    let mut ids: Vec<String> = response["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

fn ids(records: &[&Value]) -> Vec<String> {
    let mut ids: Vec<String> = records
        .iter()
        .map(|record| record["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

fn id(record: &Value) -> &str {
    record["id"].as_str().unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn selectors_reach_back_through_linking_records(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let catalog = catalog(&client, &base_url).await;
    let query = |query: String| json!({ "query": query });

    // Through the lines' items, by the line blueprint's code or name in any
    // case; the deleted line and the line no longer linked to its order don't
    // count.
    for selector in [
        "rh_order_line.item.name:widget",
        "RH_ORDER_LINE.item.name:widget",
        "orderline.item.name:widget",
    ] {
        assert_eq!(
            order_ids(&client, &base_url, query(selector.to_owned())).await,
            ids(&[&catalog.first, &catalog.second]),
            "{selector}"
        );
    }
    // Free text on the item, and on the line's own values.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query("rh_order_line.item:gadget".into())
        )
        .await,
        ids(&[&catalog.first, &catalog.third])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query("rh_order_line.quantity:>=5".into())
        )
        .await,
        ids(&[&catalog.first])
    );
    // Free text on any of the line's own values.
    assert_eq!(
        order_ids(&client, &base_url, query("rh_order_line:7".into())).await,
        ids(&[&catalog.first])
    );
    // By ID, through the item or of the line itself.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query(format!("rh_order_line.item.@id:{}", id(&catalog.widget)))
        )
        .await,
        ids(&[&catalog.first, &catalog.second])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query(format!(
                "rh_order_line.@id:{}",
                id(&catalog.first_widget_line)
            ))
        )
        .await,
        ids(&[&catalog.first])
    );
    // Three hops in all, the reverse hop counted.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query("rh_order_line.item.category.name:tools".into())
        )
        .await,
        ids(&[&catalog.first, &catalog.second, &catalog.third])
    );
    // A reverse hop and its leaf combine with other terms.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query("rh_order_line.item.name:widget number:O-2".into())
        )
        .await,
        ids(&[&catalog.second])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            query("rh_order_line.item.name:gizmo".into())
        )
        .await,
        ids(&[&catalog.fourth])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reverse_hops_follow_precedence_and_limits(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let catalog = catalog(&client, &base_url).await;
    // The order's own `rh_promo` relationship, to an item, wins over the
    // promo blueprint linking to orders.
    expect_success(
        client
            .post(format!(
                "{base_url}/records/{}/relationships/replace",
                id(&catalog.second)
            ))
            .json(&json!({"relationships": [{"attribute_code": "rh_promo", "target_record_ids": [catalog.gizmo["id"]]}]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "rh_promo",
        json!([
            scalar("name", "Gizmo week"),
            relationship("order", &catalog.first)
        ]),
    )
    .await;
    assert_eq!(
        order_ids(&client, &base_url, json!({"query": "rh_promo.name:gizmo"})).await,
        ids(&[&catalog.second])
    );

    let search = |body: Value| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            let mut body = body;
            body["blueprint"] = json!({"code": "rh_order"});
            body["page"] = json!({"size": 25});
            client
                .post(format!("{base_url}/v1/records/search"))
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    };
    // Two relationships to orders: which one the path means is unclear.
    for body in [
        json!({"query": "rh_transfer.name:x"}),
        json!({"relationship_filters": [{"field": "rh_transfer.from_order", "selected_target_ids": [catalog.first["id"]]}]}),
        json!({"filters": [{"field": "rh_transfer.name", "operator": "eq", "value": "x"}]}),
    ] {
        let error = expect_error(
            search(body).await,
            StatusCode::BAD_REQUEST,
            "ambiguous_reverse_relationship",
        )
        .await;
        assert_eq!(error["error"]["details"]["blueprint"], "rh_transfer");
        assert_eq!(error["error"]["details"]["target"], "rh_order");
        assert_eq!(
            error["error"]["details"]["relationships"],
            json!(["from_order", "to_order"])
        );
    }
    // The reverse hop counts against the three hops a path may follow.
    expect_error(
        search(json!({"query": "rh_order_line.item.category.parent.name:tools"})).await,
        StatusCode::BAD_REQUEST,
        "invalid_input",
    )
    .await;
    expect_error(
        search(json!({"relationship_filters": [{"field": "rh_order_line.item.category.parent", "selected_target_ids": [catalog.first["id"]]}]})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    expect_error(
        search(json!({"filters": [{"field": "rh_order_line.item.category.parent.name", "operator": "eq", "value": "x"}]})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    // Three hops in all still resolve in a filter.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({"relationship_filters": [{"field": "rh_order_line.item.category", "selected_target_ids": [catalog.tools["id"]]}]})
        )
        .await,
        ids(&[&catalog.first, &catalog.second, &catalog.third])
    );
    // A blueprint that doesn't link to orders is no reverse hop.
    expect_error(
        search(json!({"query": "rh_category.name:tools"})).await,
        StatusCode::BAD_REQUEST,
        "invalid_input",
    )
    .await;
    // An unknown match mode has its own code.
    let error = expect_error(
        search(json!({"relationship_filters": [{"field": "rh_order_line.item", "selected_target_ids": [catalog.widget["id"]], "match": "every"}]})).await,
        StatusCode::BAD_REQUEST,
        "invalid_relationship_match",
    )
    .await;
    assert_eq!(error["error"]["details"]["value"], "every");
    assert_eq!(error["error"]["details"]["allowed"], json!(["any", "all"]));

    // `all` tests each selected record on its own, so it is bounded.
    let many: Vec<String> = (0..101).map(|_| Uuid::new_v4().to_string()).collect();
    expect_error(
        search(json!({"relationship_filters": [{"field": "rh_order_line.item", "selected_target_ids": many, "match": "all"}]})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    // A miscased relationship of the order is reported, not read as a
    // reverse hop through the promo blueprint of that code.
    expect_error(
        search(json!({"filters": [{"field": "RH_PROMO.name", "operator": "eq", "value": "x"}]}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    // A blueprint is found by its current name only.
    let promo = catalog
        .blueprints
        .iter()
        .find(|blueprint| blueprint["blueprint"]["code"] == "rh_promo")
        .unwrap();
    let revision = expect_success(
        client
            .post(format!(
                "{base_url}/blueprints/{}/versions",
                promo["blueprint"]["id"].as_str().unwrap()
            ))
            .json(&json!({"definition": PROMO.replace("name: Promo", "name: Deal")}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    expect_success(
        client
            .post(format!(
                "{base_url}/blueprints/{}/versions/{}/publish",
                revision["blueprint"]["id"].as_str().unwrap(),
                revision["blueprint"]["version"]
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        order_ids(&client, &base_url, json!({"query": "deal.name:gizmo"})).await,
        ids(&[&catalog.first])
    );
    expect_error(
        search(json!({"query": "promo.name:gizmo"})).await,
        StatusCode::BAD_REQUEST,
        "invalid_input",
    )
    .await;

    // The Explorer finds reverse hops through the linking blueprints.
    let incoming = get_json(
        &client,
        format!("{base_url}/blueprints/by-code/rh_order/incoming-relationships"),
    )
    .await;
    assert_eq!(
        incoming["items"],
        json!([
            {"blueprint": "rh_order_line", "fields": ["order"], "owned_by": null},
            {"blueprint": "rh_promo", "fields": ["order"], "owned_by": null},
            {"blueprint": "rh_transfer", "fields": ["from_order", "to_order"], "owned_by": null},
        ])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn filters_match_any_or_all_of_the_selected_records(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let catalog = catalog(&client, &base_url).await;
    let filter = |targets: &[&Value], mode: Option<&str>| {
        let mut filter = json!({
            "field": "rh_order_line.item",
            "selected_target_ids": targets.iter().map(|target| target["id"].clone()).collect::<Vec<_>>(),
        });
        if let Some(mode) = mode {
            filter["match"] = json!(mode);
        }
        json!({ "relationship_filters": [filter] })
    };
    // One item, and the deleted and unlinked lines never count.
    assert_eq!(
        order_ids(&client, &base_url, filter(&[&catalog.widget], None)).await,
        ids(&[&catalog.first, &catalog.second])
    );
    // Any of two, the default.
    for mode in [None, Some("any")] {
        assert_eq!(
            order_ids(
                &client,
                &base_url,
                filter(&[&catalog.widget, &catalog.gadget], mode)
            )
            .await,
            ids(&[&catalog.first, &catalog.second, &catalog.third])
        );
    }
    // All of two: the first order's lines each cover one of them.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            filter(&[&catalog.widget, &catalog.gadget], Some("all"))
        )
        .await,
        ids(&[&catalog.first])
    );
    // The third order's deleted widget line doesn't complete it, nor does the
    // fourth order's unlinked one.
    assert!(
        order_ids(
            &client,
            &base_url,
            filter(&[&catalog.widget, &catalog.gizmo], Some("all"))
        )
        .await
        .is_empty()
    );
    // With one selected record, `all` is `any`.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({"relationship_filters": [{"field": "rh_order_line.item", "selected_target_ids": [catalog.widget["id"]], "match": "all"}]})
        )
        .await,
        ids(&[&catalog.first, &catalog.second])
    );
    // A scalar filter through the hop, alone and with the relationship filter.
    let mut both = filter(&[&catalog.widget], None);
    both["filters"] = json!([{"field": "rh_order_line.quantity", "operator": "gte", "value": 2}]);
    assert_eq!(
        order_ids(&client, &base_url, both).await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({"filters": [{"field": "rh_order_line.quantity", "operator": "lt", "value": 2}]})
        )
        .await,
        ids(&[&catalog.second, &catalog.third, &catalog.fourth])
    );
    // With a text query, so filters run per record.
    let mut narrowed = filter(&[&catalog.widget, &catalog.gadget], Some("all"));
    narrowed["query"] = json!("O-*");
    assert_eq!(
        order_ids(&client, &base_url, narrowed).await,
        ids(&[&catalog.first])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reverse_hops_never_reveal_unreadable_linking_records(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let catalog = catalog(&owner, &base_url).await;

    // A reader of orders and items, but not of order lines.
    let (reader_id, membership) = add_workspace_user(&pool).await;
    for code in ["rh_order", "rh_item", "rh_category"] {
        grant_role(
            &pool,
            membership,
            VIEWER_ROLE_ID,
            GrantScope::BlueprintFamily(catalog.blueprint_id(code)),
        )
        .await;
    }
    // One line readable on its own is not every line.
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::Record(record_uuid(&catalog.first_widget_line)),
    )
    .await;
    // Searching the records API needs a workspace-wide read, so a scoped
    // reader searches through the repository, as an agent tool does.
    let scoped = AttricatRepository::new(pool.clone(), bootstrap_workspace_id())
        .with_authorization_actor(AuthorizationActor {
            user_id: reader_id,
            token_id: None,
        });
    let found = |query: String, filters: Vec<RelationshipFilter>| {
        let scoped = scoped.clone();
        async move {
            let blueprint = SearchBlueprint {
                code: "rh_order".into(),
                version: None,
            };
            let scope = scoped
                .resolve_search_scope(SearchScopeRequest {
                    blueprint: &blueprint,
                    query: Some(&query),
                    filters: &[],
                    relationship_filters: &filters,
                    context_code: "default",
                    actor: reader_id,
                })
                .await
                .unwrap();
            let mut ids: Vec<String> = scoped
                .matching_record_ids(scope.current.blueprint.id, None, scope.matching(), 25)
                .await
                .unwrap()
                .into_iter()
                .map(|id| id.to_string())
                .collect();
            ids.sort();
            ids
        }
    };
    let widget_filter = || {
        vec![RelationshipFilter {
            field: "rh_order_line.item".into(),
            selected_target_ids: vec![record_uuid(&catalog.widget)],
            match_mode: None,
        }]
    };
    assert!(
        found("rh_order_line.item.name:widget".into(), Vec::new())
            .await
            .is_empty()
    );
    assert!(
        found(
            format!("rh_order_line.@id:{}", id(&catalog.first_widget_line)),
            Vec::new()
        )
        .await
        .is_empty()
    );
    assert!(found(String::new(), widget_filter()).await.is_empty());
    // An unreadable blueprint linking through several relationships matches
    // nothing rather than naming them in an ambiguity error.
    assert!(
        found("rh_transfer.name:x".into(), Vec::new())
            .await
            .is_empty()
    );
    // The orders themselves are still found.
    assert_eq!(
        found("number:O-1".into(), Vec::new()).await,
        ids(&[&catalog.first])
    );

    // With the lines readable, they lead to the orders.
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::BlueprintFamily(catalog.blueprint_id("rh_order_line")),
    )
    .await;
    assert_eq!(
        found("rh_order_line.item.name:widget".into(), Vec::new()).await,
        ids(&[&catalog.first, &catalog.second])
    );
    assert_eq!(
        found(String::new(), widget_filter()).await,
        ids(&[&catalog.first, &catalog.second])
    );
    server.abort();
}

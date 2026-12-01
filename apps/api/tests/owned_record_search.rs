//! Search through owned records: orders found by what their lines (the
//! order's `lines` attribute, `value_type: owned_records`) link to, through
//! plain terms, `lines.…` paths and `lines` relationship filters, and reverse
//! hops that follow the `back_link` beside other relationships to the
//! searched blueprint.

use crate::support;

use api::model::{RelationshipFilter, SearchBlueprint};
use api::repository::{AttricatRepository, AuthorizationActor, SearchScopeRequest};
use support::*;

const ITEM: &str = r#"
format_version: 1
code: os_item
name: Item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
"#;

const ORDER: &str = r#"
format_version: 1
code: os_order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: lines
    value_type: owned_records
    blueprint: os_line
    back_link: order
"#;

/// Part of its order, and linked to another order it replaces, so a hop
/// through it follows the owning relationship.
const LINE: &str = r#"
format_version: 1
code: os_line
name: Line
kind: record
record_schema: '{"type":"object","required":["order"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: os_order
    cardinality: one
    context_editable: default
  - code: replaces_order
    value_type: relationship
    target_blueprint: os_order
    cardinality: one
  - code: item
    value_type: relationship
    target_blueprint: os_item
    cardinality: one
  - code: tool
    value_type: relationship
    target_blueprint: os_item
    cardinality: one
  - code: quantity
    value_type: integer
"#;

/// Links to orders without being part of them.
const SHIPMENT: &str = r#"
format_version: 1
code: os_shipment
name: Shipment
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [reference]
attributes:
  - code: reference
    value_type: string
  - code: order
    value_type: relationship
    target_blueprint: os_order
    cardinality: one
  - code: item
    value_type: relationship
    target_blueprint: os_item
    cardinality: one
"#;

struct Catalog {
    blueprints: Vec<Value>,
    widget: Value,
    gadget: Value,
    /// A widget line, quantity 7.
    first: Value,
    /// A gadget line, and a shipment of a widget.
    second: Value,
    /// A gadget line, with a widget as its tool, that replaces the first
    /// order.
    third: Value,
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
    for definition in [ITEM, ORDER, LINE, SHIPMENT] {
        blueprints.push(create_blueprint(client, base_url, definition).await);
    }
    let item = |name: &'static str| async move {
        create_record_with(client, base_url, "os_item", json!([scalar("name", name)])).await
    };
    let widget = item("Widget").await;
    let gadget = item("Gadget").await;
    let order = |number: &'static str| async move {
        create_record_with(
            client,
            base_url,
            "os_order",
            json!([scalar("number", number)]),
        )
        .await
    };
    let first = order("O-1").await;
    let second = order("O-2").await;
    let third = order("O-3").await;
    let create = |blueprint: &'static str, values: Value| async move {
        create_record_with(client, base_url, blueprint, values).await
    };
    create(
        "os_line",
        json!([
            relationship("order", &first),
            relationship("item", &widget),
            scalar("quantity", 7),
        ]),
    )
    .await;
    create(
        "os_line",
        json!([
            relationship("order", &second),
            relationship("item", &gadget),
            scalar("quantity", 1),
        ]),
    )
    .await;
    create(
        "os_shipment",
        json!([
            relationship("order", &second),
            relationship("item", &widget)
        ]),
    )
    .await;
    create(
        "os_line",
        json!([
            relationship("order", &third),
            relationship("replaces_order", &first),
            relationship("item", &gadget),
            relationship("tool", &widget),
            scalar("quantity", 1),
        ]),
    )
    .await;
    Catalog {
        blueprints,
        widget,
        gadget,
        first,
        second,
        third,
    }
}

/// The sorted IDs of the orders a search returns.
async fn order_ids(client: &Client, base_url: &str, body: Value) -> Vec<String> {
    let mut body = body;
    body["blueprint"] = json!({"code": "os_order"});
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

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn plain_terms_match_what_owned_records_link_to(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let catalog = catalog(&client, &base_url).await;
    let query = |query: &str| json!({ "query": query });

    // Through any relationship of the lines, but not the shipment's, which
    // is not part of its order, nor the order a line replaces.
    assert_eq!(
        order_ids(&client, &base_url, query("widget")).await,
        ids(&[&catalog.first, &catalog.third])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("O-1")).await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("gadg*")).await,
        ids(&[&catalog.second, &catalog.third])
    );
    // The order's own values still match, and terms still intersect.
    assert_eq!(
        order_ids(&client, &base_url, query("O-2")).await,
        ids(&[&catalog.second])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("gadget O-3")).await,
        ids(&[&catalog.third])
    );
    // The line's own values are not searched by a plain term.
    assert!(order_ids(&client, &base_url, query("7")).await.is_empty());

    // A reverse hop through the lines follows their owning relationship,
    // though they link to orders through another as well.
    assert_eq!(
        order_ids(&client, &base_url, query("os_line.item.name:widget")).await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("os_line.tool.name:widget")).await,
        ids(&[&catalog.third])
    );

    // The same paths start at the owned_records attribute.
    assert_eq!(
        order_ids(&client, &base_url, query("lines.item.name:widget")).await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("lines.tool.name:widget")).await,
        ids(&[&catalog.third])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("lines.quantity:>=5")).await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(&client, &base_url, query("LINES.item:gadget")).await,
        ids(&[&catalog.second, &catalog.third])
    );
    // A line's relationship back to an order is not something it contains.
    assert_eq!(
        order_ids(&client, &base_url, query("lines.replaces_order.number:O-1")).await,
        ids(&[&catalog.third])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({"filters": [{"field": "lines.quantity", "operator": "gte", "value": 5}]}),
        )
        .await,
        ids(&[&catalog.first])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({"filters": [{"field": "lines.item.name", "operator": "eq", "value": "Gadget"}]}),
        )
        .await,
        ids(&[&catalog.second, &catalog.third])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({
                "relationship_filters": [{
                    "field": "lines.tool",
                    "selected_target_ids": [catalog.widget["id"]],
                }],
            }),
        )
        .await,
        ids(&[&catalog.third])
    );

    // The owned_records attribute as a relationship filter: a line links to
    // the record through any of its relationships.
    let contains = |selected: Vec<&Value>, mode: &str| {
        json!({
            "relationship_filters": [{
                "field": "lines",
                "selected_target_ids": selected.iter().map(|record| record["id"].clone()).collect::<Vec<_>>(),
                "match": mode,
            }],
        })
    };
    assert_eq!(
        order_ids(&client, &base_url, contains(vec![&catalog.widget], "any")).await,
        ids(&[&catalog.first, &catalog.third])
    );
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            contains(vec![&catalog.widget, &catalog.gadget], "any")
        )
        .await,
        ids(&[&catalog.first, &catalog.second, &catalog.third])
    );
    // All: each selected record on a line, through either relationship.
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            contains(vec![&catalog.widget, &catalog.gadget], "all")
        )
        .await,
        ids(&[&catalog.third])
    );
    // A line's relationship back to an order is not something it contains.
    assert_eq!(
        order_ids(&client, &base_url, contains(vec![&catalog.first], "any")).await,
        Vec::<String>::new()
    );
    // Items have no owned_records attribute, so `lines` names nothing there.
    let response = client
        .post(format!("{base_url}/v1/records/search"))
        .json(&json!({
            "blueprint": {"code": "os_item"},
            "relationship_filters": [{
                "field": "lines",
                "selected_target_ids": [catalog.gadget["id"]],
            }],
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error(), "{}", response.status());
    // The removed `@contains` field is unknown.
    let response = client
        .post(format!("{base_url}/v1/records/search"))
        .json(&json!({
            "blueprint": {"code": "os_order"},
            "relationship_filters": [{
                "field": "@contains",
                "selected_target_ids": [catalog.gadget["id"]],
            }],
        }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error(), "{}", response.status());
    assert_eq!(
        order_ids(
            &client,
            &base_url,
            json!({
                "relationship_filters": [{
                    "field": "os_line.item",
                    "selected_target_ids": [catalog.widget["id"]],
                }],
            }),
        )
        .await,
        ids(&[&catalog.first])
    );

    // The Explorer learns which linking blueprint is part of orders.
    let incoming = get_json(
        &client,
        format!("{base_url}/blueprints/by-code/os_order/incoming-relationships"),
    )
    .await;
    assert_eq!(
        incoming["items"],
        json!([
            {"blueprint": "os_line", "fields": ["order", "replaces_order"], "owned_by": "order"},
            {"blueprint": "os_shipment", "fields": ["order"], "owned_by": null},
        ])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn owned_record_terms_follow_the_owner_and_never_reveal_unreadable_records(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let catalog = catalog(&owner, &base_url).await;

    let scoped_for = |user_id: Uuid| {
        AttricatRepository::new(pool.clone(), bootstrap_workspace_id()).with_authorization_actor(
            AuthorizationActor {
                user_id,
                token_id: None,
            },
        )
    };
    async fn found(
        scoped: &AttricatRepository,
        actor: Uuid,
        query: &str,
        filters: Vec<RelationshipFilter>,
    ) -> Vec<String> {
        let blueprint = SearchBlueprint {
            code: "os_order".into(),
            version: None,
        };
        let scope = scoped
            .resolve_search_scope(SearchScopeRequest {
                blueprint: &blueprint,
                query: Some(query),
                filters: &[],
                relationship_filters: &filters,
                context_code: "default",
                actor,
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
    let contains_widget = || {
        vec![RelationshipFilter {
            field: "lines".into(),
            selected_target_ids: vec![record_uuid(&catalog.widget)],
            match_mode: None,
        }]
    };

    // A reader of orders, but not of items: the lines are readable as part
    // of the orders, but what they link to is not.
    let (reader_id, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::BlueprintFamily(catalog.blueprint_id("os_order")),
    )
    .await;
    let scoped = scoped_for(reader_id);
    assert!(
        found(&scoped, reader_id, "widget", Vec::new())
            .await
            .is_empty()
    );
    assert_eq!(
        found(&scoped, reader_id, "O-1", Vec::new()).await,
        ids(&[&catalog.first])
    );

    // With items readable, the lines lead to them without a grant of their
    // own: they follow their orders.
    grant_role(
        &pool,
        membership,
        VIEWER_ROLE_ID,
        GrantScope::BlueprintFamily(catalog.blueprint_id("os_item")),
    )
    .await;
    assert_eq!(
        found(&scoped, reader_id, "widget", Vec::new()).await,
        ids(&[&catalog.first, &catalog.third])
    );
    assert_eq!(
        found(&scoped, reader_id, "", contains_widget()).await,
        ids(&[&catalog.first, &catalog.third])
    );
    assert_eq!(
        found(&scoped, reader_id, "lines.quantity:>=5", Vec::new()).await,
        ids(&[&catalog.first])
    );

    server.abort();
}

//! What being part of a record means beyond duplication: deleting an order
//! deletes its lines and their components, an order's locking status locks
//! its lines, a line stays with its order, `owned_records` attributes hold
//! no values, `include=owned_records` reads the tree, publication checks the
//! `back_link`, and a grant on an order covers its lines.
use crate::support;

use api::repository::{AttricatRepository, RecordMatching};
use support::*;

const STATUS: &str = r#"{"type":"string","enum":["draft","closed","picking"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"closed","label":"Closed","lock":"all"},{"code":"picking","label":"Picking","lock":["lines"]}],"transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"closed"},{"from":"closed","to":"draft"},{"from":"draft","to":"picking"},{"from":"picking","to":"draft"}]}}"#;

const LINE_STATUS: &str = r#"{"type":"string","enum":["open","done"],"x-attricat-status":{"version":1,"options":[{"code":"open","label":"Open"},{"code":"done","label":"Done","lock":"all"}],"transitions":[{"from":null,"to":"open"},{"from":"open","to":"done"}]}}"#;

fn order_blueprint() -> String {
    format!(
        r#"format_version: 1
code: ors_order
name: Order
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: status
    value_type: string
    default_value: draft
    value_schema: '{STATUS}'
  - code: lines
    value_type: owned_records
    blueprint: ors_line
    back_link: order"#
    )
}

/// `back_link` is the line's relationship to the order, shaped by
/// `order_link`; `required` is its record schema's `required`.
fn line_blueprint(order_link: &str, required: &str) -> String {
    format!(
        r#"format_version: 1
code: ors_line
name: Line
kind: record
record_schema: '{{"type":"object","required":{required}}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
attributes:
  - code: order
    value_type: relationship
{order_link}
  - code: note
    value_type: string
  - code: status
    value_type: string
    default_value: open
    value_schema: '{LINE_STATUS}'
  - code: components
    value_type: owned_records
    blueprint: ors_component
    back_link: line"#
    )
}

const ORDER_LINK: &str = "    target_blueprint: ors_order
    cardinality: one
    context_editable: default";

fn line_definition() -> String {
    line_blueprint(ORDER_LINK, r#"["order"]"#)
}

const COMPONENT: &str = r#"format_version: 1
code: ors_component
name: Component
kind: record
record_schema: '{"type":"object","required":["line"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [part]
attributes:
  - code: line
    value_type: relationship
    target_blueprint: ors_line
    cardinality: one
    context_editable: default
  - code: part
    value_type: string"#;

struct Catalog {
    order: Value,
    line: Value,
    component: Value,
}

async fn catalog(client: &Client, base_url: &str) -> Catalog {
    Catalog {
        order: create_blueprint(client, base_url, &order_blueprint()).await,
        line: create_blueprint(client, base_url, &line_definition()).await,
        component: create_blueprint(client, base_url, COMPONENT).await,
    }
}

fn blueprint_id(blueprint: &Value) -> Uuid {
    blueprint["blueprint"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

fn id(record: &Value) -> Uuid {
    record_uuid(record)
}

async fn new_order(client: &Client, base_url: &str, title: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "ors_order",
        json!([scalar("title", title)]),
    )
    .await
}

async fn new_line(client: &Client, base_url: &str, order: &Value, note: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "ors_line",
        json!([relationship("order", order), scalar("note", note)]),
    )
    .await
}

async fn new_component(client: &Client, base_url: &str, line: &Value, part: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "ors_component",
        json!([relationship("line", line), scalar("part", part)]),
    )
    .await
}

async fn delete(client: &Client, base_url: &str, record: &Value) -> reqwest::Response {
    client
        .delete(format!("{base_url}/records/{}", id(record)))
        .send()
        .await
        .unwrap()
}

/// Writes `values` to the record, at its current version.
async fn put(client: &Client, base_url: &str, record: &Value, values: Value) -> reqwest::Response {
    let form = get_json(client, format!("{base_url}/v1/records/{}", id(record))).await;
    client
        .put(format!("{base_url}/v1/records/{}", id(record)))
        .json(&json!({
            "expected_updated_at": form["record"]["updated_at"],
            "values": values,
        }))
        .send()
        .await
        .unwrap()
}

async fn set_status(client: &Client, base_url: &str, record: &Value, status: &str) {
    expect_success(put(client, base_url, record, json!([scalar("status", status)])).await).await;
}

async fn is_live(pool: &PgPool, record: &Value) -> bool {
    sqlx::query_scalar("SELECT deleted_at IS NULL FROM records WHERE id = $1")
        .bind(id(record))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn deleting_an_order_deletes_its_lines_and_their_components(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    catalog(&client, &base_url).await;
    let order = new_order(&client, &base_url, "Spring").await;
    let first = new_line(&client, &base_url, &order, "first").await;
    let second = new_line(&client, &base_url, &order, "second").await;
    let component = new_component(&client, &base_url, &first, "bolt").await;
    let other = new_order(&client, &base_url, "Other").await;
    let other_line = new_line(&client, &base_url, &other, "elsewhere").await;

    expect_status(
        delete(&client, &base_url, &order).await,
        StatusCode::NO_CONTENT,
    )
    .await;
    for record in [&order, &first, &second, &component] {
        assert!(!is_live(&pool, record).await, "{record}");
    }
    assert!(is_live(&pool, &other).await);
    assert!(is_live(&pool, &other_line).await);

    // Each record is deleted with its own event, the deepest first.
    let deleted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT aggregate_id FROM domain_events WHERE event_type = 'record.deleted.v1' ORDER BY sequence",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(deleted.len(), 4, "{deleted:?}");
    assert_eq!(deleted[0], id(&component));
    let mut lines = deleted[1..3].to_vec();
    lines.sort();
    let mut expected = vec![id(&first), id(&second)];
    expected.sort();
    assert_eq!(lines, expected);
    assert_eq!(deleted[3], id(&order));

    // A line that cannot be deleted keeps the whole order, its other lines
    // included.
    let done = new_line(&client, &base_url, &other, "done").await;
    set_status(&client, &base_url, &done, "done").await;
    expect_error(
        delete(&client, &base_url, &other).await,
        StatusCode::CONFLICT,
        "record_locked",
    )
    .await;
    for record in [&other, &other_line, &done] {
        assert!(is_live(&pool, record).await, "{record}");
    }
    let events: i64 = count(
        &pool,
        "SELECT count(*) FROM domain_events WHERE event_type = 'record.deleted.v1'",
    )
    .await;
    assert_eq!(events, 4);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_locked_order_locks_its_lines_and_their_components(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    catalog(&client, &base_url).await;
    let order = new_order(&client, &base_url, "Locked").await;
    let line = new_line(&client, &base_url, &order, "first").await;
    let component = new_component(&client, &base_url, &line, "bolt").await;

    for status in ["closed", "picking"] {
        set_status(&client, &base_url, &order, status).await;
        expect_error(
            post_record(
                &client,
                &base_url,
                "ors_line",
                json!([relationship("order", &order), scalar("note", "late")]),
            )
            .await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        expect_error(
            put(
                &client,
                &base_url,
                &line,
                json!([scalar("note", "changed")]),
            )
            .await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        expect_error(
            delete(&client, &base_url, &line).await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        // The order's owner lock reaches the line's components too.
        expect_error(
            put(
                &client,
                &base_url,
                &component,
                json!([scalar("part", "nut")]),
            )
            .await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        expect_error(
            post_record(
                &client,
                &base_url,
                "ors_component",
                json!([relationship("line", &line), scalar("part", "nut")]),
            )
            .await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        expect_error(
            delete(&client, &base_url, &component).await,
            StatusCode::CONFLICT,
            "record_locked",
        )
        .await;
        assert!(is_live(&pool, &line).await);
        assert!(is_live(&pool, &component).await);
        set_status(&client, &base_url, &order, "draft").await;
    }

    // An unlocked order's lines are written as any record.
    expect_success(
        put(
            &client,
            &base_url,
            &line,
            json!([scalar("note", "changed")]),
        )
        .await,
    )
    .await;
    new_line(&client, &base_url, &order, "second").await;
    expect_status(
        delete(&client, &base_url, &component).await,
        StatusCode::NO_CONTENT,
    )
    .await;
    expect_status(
        delete(&client, &base_url, &line).await,
        StatusCode::NO_CONTENT,
    )
    .await;

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_line_stays_with_its_order_and_owned_records_hold_no_values(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    catalog(&client, &base_url).await;
    let order = new_order(&client, &base_url, "First").await;
    let other = new_order(&client, &base_url, "Second").await;
    let line = new_line(&client, &base_url, &order, "first").await;

    let form = get_json(&client, format!("{base_url}/v1/records/{}", id(&line))).await;
    let body = expect_error(
        client
            .put(format!("{base_url}/v1/records/{}", id(&line)))
            .json(&json!({
                "expected_updated_at": form["record"]["updated_at"],
                "relationships": [{"attribute_code": "order", "target_record_ids": [other["id"]]}],
            }))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "owned_record_moved",
    )
    .await;
    assert_eq!(body["error"]["details"]["attribute"], "order", "{body}");
    // Saving the same order again is no move.
    expect_success(
        put(
            &client,
            &base_url,
            &line,
            json!([relationship("order", &order), scalar("note", "kept")]),
        )
        .await,
    )
    .await;

    for value in [scalar("lines", "x"), relationship("lines", &line)] {
        let body = expect_error(
            put(&client, &base_url, &order, json!([value.clone()])).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "owned_records_readonly",
        )
        .await;
        assert_eq!(body["error"]["details"]["attribute"], "lines", "{body}");
        expect_error(
            post_record(
                &client,
                &base_url,
                "ors_order",
                json!([scalar("title", "New"), value]),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "owned_records_readonly",
        )
        .await;
    }

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn include_owned_records_reads_the_nested_tree_in_creation_order(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    catalog(&client, &base_url).await;
    let order = new_order(&client, &base_url, "Tree").await;
    let first = new_line(&client, &base_url, &order, "first").await;
    let second = new_line(&client, &base_url, &order, "second").await;
    let deleted = new_line(&client, &base_url, &order, "deleted").await;
    let bolt = new_component(&client, &base_url, &second, "bolt").await;
    let nut = new_component(&client, &base_url, &second, "nut").await;
    expect_status(
        delete(&client, &base_url, &deleted).await,
        StatusCode::NO_CONTENT,
    )
    .await;
    let other = new_order(&client, &base_url, "Other").await;
    new_line(&client, &base_url, &other, "elsewhere").await;

    let plain = get_json(&client, format!("{base_url}/v1/records/{}", id(&order))).await;
    assert!(plain.get("owned_records").is_none(), "{plain}");

    let form = get_json(
        &client,
        format!("{base_url}/v1/records/{}?include=owned_records", id(&order)),
    )
    .await;
    let owned = &form["owned_records"];
    assert_eq!(owned.as_object().unwrap().len(), 1, "{owned}");
    let lines = owned["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{owned}");
    assert_eq!(lines[0]["record"]["id"], first["id"]);
    // A line without components carries no `owned_records`.
    assert!(lines[0].get("owned_records").is_none(), "{}", lines[0]);
    assert_eq!(lines[1]["record"]["id"], second["id"]);
    assert_eq!(
        lines[1]["record"]["blueprint_id"], second["blueprint_id"],
        "{}",
        lines[1]
    );
    let components = lines[1]["owned_records"]["components"].as_array().unwrap();
    let component_ids: Vec<&Value> = components
        .iter()
        .map(|component| &component["record"]["id"])
        .collect();
    assert_eq!(component_ids, [&bolt["id"], &nut["id"]]);
    assert!(components[0].get("owned_records").is_none());

    // A line includes its own components.
    let line_form = get_json(
        &client,
        format!(
            "{base_url}/v1/records/{}?include=owned_records",
            id(&second)
        ),
    )
    .await;
    assert_eq!(
        line_form["owned_records"]["components"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // A component owns nothing.
    let component_form = get_json(
        &client,
        format!("{base_url}/v1/records/{}?include=owned_records", id(&nut)),
    )
    .await;
    assert_eq!(component_form["owned_records"], json!({}));

    let (status, body) = status_json(
        client
            .get(format!(
                "{base_url}/v1/records/{}?include=values",
                id(&order)
            ))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::UNPROCESSABLE_ENTITY,
        "{status}: {body}"
    );
    assert_eq!(body["error"]["code"], "invalid_input", "{body}");

    server.abort();
}

/// Saves `definition` as a new blueprint's first draft.
async fn draft(client: &Client, base_url: &str, definition: &str) -> Value {
    expect_status(
        client
            .post(format!("{base_url}/blueprints"))
            .json(&json!({ "definition": definition }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await
}

/// Asks to publish the draft `version` of `blueprint`.
async fn publish_version(
    client: &Client,
    base_url: &str,
    blueprint: &Value,
    version: i64,
) -> reqwest::Response {
    client
        .post(format!(
            "{base_url}/blueprints/{}/versions/{version}/publish",
            blueprint_id(blueprint),
        ))
        .send()
        .await
        .unwrap()
}

/// Saves `definition` as a new draft of a blueprint with a first draft or
/// revision `blueprint`, and asks to publish it.
async fn publish_revision(
    client: &Client,
    base_url: &str,
    blueprint: &Value,
    definition: &str,
) -> reqwest::Response {
    let revision = expect_success(
        client
            .post(format!(
                "{base_url}/blueprints/{}/versions",
                blueprint_id(blueprint)
            ))
            .json(&json!({ "definition": definition }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    publish_version(
        client,
        base_url,
        blueprint,
        revision["blueprint"]["version"].as_i64().unwrap(),
    )
    .await
}

async fn invalid_definition(response: reqwest::Response, expected: &str) {
    let body = expect_error(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_blueprint_definition",
    )
    .await;
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains(expected), "{expected}: {message}");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_checks_the_back_link_and_the_single_owner(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();

    // The owner may be published before the blueprint it owns; the line is
    // checked when it is published.
    expect_success(publish_response(&client, &base_url, &order_blueprint()).await).await;
    let line = draft(
        &client,
        &base_url,
        &line_blueprint(ORDER_LINK, r#"["note"]"#),
    )
    .await;
    invalid_definition(
        publish_version(&client, &base_url, &line, 1).await,
        "record_schema.required",
    )
    .await;
    invalid_definition(
        publish_revision(
            &client,
            &base_url,
            &line,
            &line_blueprint(
                "    target_blueprint: ors_order\n    cardinality: many\n    context_editable: default",
                r#"["order"]"#,
            ),
        )
        .await,
        "cardinality: one",
    )
    .await;
    expect_success(publish_revision(&client, &base_url, &line, &line_definition()).await).await;

    // A revision of the line that breaks the order's back_link is refused.
    invalid_definition(
        publish_revision(
            &client,
            &base_url,
            &line,
            &line_blueprint(
                "    target_blueprint: ors_order\n    cardinality: one",
                r#"["order"]"#,
            ),
        )
        .await,
        "context_editable: default",
    )
    .await;
    invalid_definition(
        publish_revision(&client, &base_url, &line, &line_blueprint(ORDER_LINK, "[]")).await,
        "record_schema.required",
    )
    .await;
    // A fitting revision publishes.
    expect_success(
        publish_revision(
            &client,
            &base_url,
            &line,
            &line_definition().replace("name: Line", "name: Order line"),
        )
        .await,
    )
    .await;

    // Lines are part of orders only, though their `order` may link to a
    // shipment as well.
    let shipment = r#"format_version: 1
code: ors_shipment
name: Shipment
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [reference]
attributes:
  - code: reference
    value_type: string"#;
    let shipment_blueprint = create_blueprint(&client, &base_url, shipment).await;
    expect_success(
        publish_revision(
            &client,
            &base_url,
            &line,
            &line_blueprint(
                "    target_blueprints: [ors_order, ors_shipment]\n    cardinality: one\n    context_editable: default",
                r#"["order"]"#,
            ),
        )
        .await,
    )
    .await;
    invalid_definition(
        publish_revision(
            &client,
            &base_url,
            &shipment_blueprint,
            &format!(
                "{shipment}\n  - code: lines\n    value_type: owned_records\n    blueprint: ors_line\n    back_link: order"
            ),
        )
        .await,
        "already owns",
    )
    .await;

    // An owner published after the blueprint it owns is checked at once.
    expect_success(publish_response(&client, &base_url, COMPONENT).await).await;
    let wrong_link = r#"format_version: 1
code: ors_kit
name: Kit
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: parts
    value_type: owned_records
    blueprint: ors_component
    back_link: part"#;
    let kit = draft(&client, &base_url, wrong_link).await;
    invalid_definition(
        publish_version(&client, &base_url, &kit, 1).await,
        "'part' of 'ors_component' is not a relationship",
    )
    .await;
    invalid_definition(
        publish_revision(
            &client,
            &base_url,
            &kit,
            &wrong_link.replace("back_link: part", "back_link: kit"),
        )
        .await,
        "'kit' is not an attribute",
    )
    .await;
    // The component's `line` targets lines, not kits.
    invalid_definition(
        publish_revision(
            &client,
            &base_url,
            &kit,
            &wrong_link.replace("back_link: part", "back_link: line"),
        )
        .await,
        "must target 'ors_kit'",
    )
    .await;

    server.abort();
}

/// The orders, lines and components of two orders, and a user without
/// grants.
struct Grants {
    catalog: Catalog,
    order: Value,
    line: Value,
    component: Value,
    other_order: Value,
    other_line: Value,
    user: Uuid,
    membership: Uuid,
}

async fn grants(pool: &PgPool, client: &Client, base_url: &str) -> Grants {
    let catalog = catalog(client, base_url).await;
    let order = new_order(client, base_url, "Mine").await;
    let line = new_line(client, base_url, &order, "mine").await;
    let component = new_component(client, base_url, &line, "bolt").await;
    let other_order = new_order(client, base_url, "Theirs").await;
    let other_line = new_line(client, base_url, &other_order, "theirs").await;
    new_component(client, base_url, &other_line, "nut").await;
    let (user, membership) = add_workspace_user(pool).await;
    Grants {
        catalog,
        order,
        line,
        component,
        other_order,
        other_line,
        user,
        membership,
    }
}

async fn status_of(client: &Client, url: String) -> StatusCode {
    client.get(url).send().await.unwrap().status()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_record_grant_on_an_order_covers_its_lines(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let setup = grants(&pool, &owner, &base_url).await;
    let reader = create_role(&pool, "ors_reader", &["records.read"]).await;
    grant_role(
        &pool,
        setup.membership,
        reader,
        GrantScope::Record(id(&setup.order)),
    )
    .await;
    let client = client_for(setup.user);
    let record_url = |record: &Value| format!("{base_url}/v1/records/{}", id(record));

    for record in [&setup.order, &setup.line, &setup.component] {
        assert_eq!(
            status_of(&client, record_url(record)).await,
            StatusCode::OK,
            "{record}"
        );
    }
    for record in [&setup.other_order, &setup.other_line] {
        assert!(
            status_of(&client, record_url(record))
                .await
                .is_client_error(),
            "{record}"
        );
    }
    let form = get_json(
        &client,
        format!("{}?include=owned_records", record_url(&setup.order)),
    )
    .await;
    assert_eq!(
        form["owned_records"]["lines"][0]["record"]["id"],
        setup.line["id"]
    );
    assert_eq!(
        form["owned_records"]["lines"][0]["owned_records"]["components"][0]["record"]["id"],
        setup.component["id"]
    );

    // Searching a blueprint takes a grant on the blueprint, for lines as for
    // orders: a record grant reads records, it does not list them.
    for blueprint in ["ors_order", "ors_line"] {
        expect_error(
            client
                .post(format!("{base_url}/v1/records/search"))
                .json(&json!({"blueprint": {"code": blueprint}, "page": {"size": 25}}))
                .send()
                .await
                .unwrap(),
            StatusCode::FORBIDDEN,
            "forbidden",
        )
        .await;
    }

    // Facets over components by line count every component but show only
    // the readable order's line: the grant check follows the owner chain.
    let repository = AttricatRepository::new(pool.clone(), bootstrap_workspace_id());
    let groups = repository
        .relationship_target_groups(
            blueprint_id(&setup.catalog.component),
            None,
            RecordMatching::ALL,
            "line",
            &[blueprint_id(&setup.catalog.line)],
            repository
                .search_context("default")
                .await
                .unwrap()
                .unwrap()
                .requested_id(),
            setup.user,
            bootstrap_workspace_id(),
            20,
        )
        .await
        .unwrap();
    assert_eq!(groups.groups, [(id(&setup.line), 1)]);
    assert_eq!(groups.total, 2);
    assert_eq!(groups.linked, 2);

    // Reading is not writing.
    expect_error(
        put(
            &client,
            &base_url,
            &setup.line,
            json!([scalar("note", "x")]),
        )
        .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_record_write_grant_on_an_order_writes_and_deletes_its_lines(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let setup = grants(&pool, &owner, &base_url).await;
    let editor = create_role(
        &pool,
        "ors_editor",
        &["records.read", "records.write", "records.delete"],
    )
    .await;
    grant_role(
        &pool,
        setup.membership,
        editor,
        GrantScope::Record(id(&setup.order)),
    )
    .await;
    let client = client_for(setup.user);

    expect_success(
        put(
            &client,
            &base_url,
            &setup.line,
            json!([scalar("note", "edited")]),
        )
        .await,
    )
    .await;
    expect_success(
        put(
            &client,
            &base_url,
            &setup.component,
            json!([scalar("part", "washer")]),
        )
        .await,
    )
    .await;
    let response = client
        .put(format!("{base_url}/v1/records/{}", id(&setup.other_line)))
        .json(&json!({"values": [scalar("note", "x")]}))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_client_error(), "{}", response.status());
    assert!(
        delete(&client, &base_url, &setup.other_line)
            .await
            .status()
            .is_client_error()
    );
    assert!(is_live(&pool, &setup.other_line).await);

    // Creating a line still takes a grant across the workspace.
    assert!(
        post_record(
            &client,
            &base_url,
            "ors_line",
            json!([relationship("order", &setup.order), scalar("note", "new")]),
        )
        .await
        .status()
        .is_client_error()
    );

    expect_status(
        delete(&client, &base_url, &setup.line).await,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert!(!is_live(&pool, &setup.line).await);
    assert!(!is_live(&pool, &setup.component).await);

    // A family grant on orders covers every order's lines.
    let (family_user, family_membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        family_membership,
        editor,
        GrantScope::BlueprintFamily(blueprint_id(&setup.catalog.order)),
    )
    .await;
    expect_success(
        put(
            &client_for(family_user),
            &base_url,
            &setup.other_line,
            json!([scalar("note", "family")]),
        )
        .await,
    )
    .await;

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_draft_owner_revision_owns_nothing_yet(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    // Orders start without `lines`, so lines are plain records.
    let unowned = order_blueprint()
        .replace(
            "\n  - code: lines\n    value_type: owned_records\n    blueprint: ors_line\n    back_link: order",
            "",
        )
        .replace(r#""lock":["lines"]"#, r#""lock":"all""#);
    let order_blueprint_value = create_blueprint(&client, &base_url, &unowned).await;
    create_blueprint(&client, &base_url, &line_definition()).await;
    let first = new_order(&client, &base_url, "First").await;
    let second = new_order(&client, &base_url, "Second").await;
    let line = new_line(&client, &base_url, &first, "line").await;
    let move_to = |target: &Value| {
        let target = target["id"].clone();
        let client = client.clone();
        let base_url = base_url.clone();
        let line = line.clone();
        async move {
            let form = get_json(&client, format!("{base_url}/v1/records/{}", id(&line))).await;
            client
                .put(format!("{base_url}/v1/records/{}", id(&line)))
                .json(&json!({
                    "expected_updated_at": form["record"]["updated_at"],
                    "relationships": [{"attribute_code": "order", "target_record_ids": [target]}],
                }))
                .send()
                .await
                .unwrap()
        }
    };

    // A saved, unpublished draft that adds `lines` owns nothing yet.
    let revision = expect_success(
        client
            .post(format!(
                "{base_url}/blueprints/{}/versions",
                blueprint_id(&order_blueprint_value)
            ))
            .json(&json!({ "definition": order_blueprint() }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    expect_success(move_to(&second).await).await;

    // Once published, the line stays with its order.
    expect_success(
        publish_version(
            &client,
            &base_url,
            &order_blueprint_value,
            revision["blueprint"]["version"].as_i64().unwrap(),
        )
        .await,
    )
    .await;
    expect_error(
        move_to(&first).await,
        StatusCode::CONFLICT,
        "owned_record_moved",
    )
    .await;

    server.abort();
}

/// A blueprint whose records are part of another's says which, so clients
/// create them with their owner rather than on their own.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_owned_blueprint_names_its_owner(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    catalog(&client, &base_url).await;
    let by_code = |code: &str| get_json(&client, format!("{base_url}/blueprints/by-code/{code}"));

    let line = by_code("ors_line").await;
    assert_eq!(
        line["owner"],
        json!({"blueprint": "ors_order", "attribute": "lines", "back_link": "order"})
    );
    let component = by_code("ors_component").await;
    assert_eq!(component["owner"]["blueprint"], "ors_line");
    assert_eq!(component["owner"]["back_link"], "line");
    // An order is part of nothing.
    assert!(by_code("ors_order").await.get("owner").is_none());

    server.abort();
}

/// A status graph in which a new order may start closed, so a duplicate
/// copies the order's closed status along with its lines.
const CLOSABLE_STATUS: &str = r#"{"type":"string","enum":["draft","closed"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"closed","label":"Closed","lock":"all"}],"transitions":[{"from":null,"to":"draft"},{"from":null,"to":"closed"},{"from":"draft","to":"closed"},{"from":"closed","to":"draft"}]}}"#;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicating_a_locked_order_copies_its_lines(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let order = format!(
        "{}\nduplicate: {{}}",
        order_blueprint().replace(STATUS, CLOSABLE_STATUS)
    );
    create_blueprint(&client, &base_url, &order).await;
    create_blueprint(&client, &base_url, &line_definition()).await;
    create_blueprint(&client, &base_url, COMPONENT).await;
    let source = new_order(&client, &base_url, "Closed").await;
    new_line(&client, &base_url, &source, "first").await;
    new_line(&client, &base_url, &source, "second").await;
    set_status(&client, &base_url, &source, "closed").await;

    let copy = expect_status(
        client
            .post(format!("{base_url}/v1/records/{}/duplicate", id(&source)))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let tree = get_json(
        &client,
        format!(
            "{base_url}/v1/records/{}?include=owned_records",
            copy["id"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(
        tree["owned_records"]["lines"].as_array().unwrap().len(),
        2,
        "{tree}"
    );
    // The copy is closed, so its lines are locked like the source's.
    let copied_line = tree["owned_records"]["lines"][0]["record"].clone();
    expect_error(
        put(
            &client,
            &base_url,
            &copied_line,
            json!([scalar("note", "changed")]),
        )
        .await,
        StatusCode::CONFLICT,
        "record_locked",
    )
    .await;

    server.abort();
}

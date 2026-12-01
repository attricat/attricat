//! `duplicate` and `owned_records`: duplicating a record copies the
//! records that are part of it through its `owned_records` attributes, such
//! as an order's lines and their components, down to
//! [`MAX_OWNED_RECORD_DEPTH`] levels.
use crate::support;

use api::repository::MAX_OWNED_RECORD_DEPTH;
use support::*;

/// An order that owns the records of each `(attribute, blueprint,
/// back_link)`, and copies them with itself.
fn order(owned: &[(&str, &str, &str)]) -> String {
    let mut source = String::from(
        r#"format_version: 1
code: own_order
name: Order
kind: record
duplicate: {}
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string"#,
    );
    for (attribute, blueprint, back_link) in owned {
        source.push_str(&format!(
            "\n  - code: {attribute}\n    value_type: owned_records\n    blueprint: {blueprint}\n    back_link: {back_link}"
        ));
    }
    source
}

/// Orders own their lines, which own their components.
fn order_with_lines() -> String {
    order(&[("lines", "own_line", "order")])
}

/// Lines number per order: the `position` key includes the owner, so a copy
/// keeps it, while `reference` is unique across lines and is left out.
const LINE: &str = r#"format_version: 1
code: own_line
name: Order line
kind: record
duplicate: {}
record_schema: '{"type":"object","required":["order","position"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
unique_keys:
  - code: position
    attributes: [order, position]
  - code: reference
    attributes: [reference]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: own_order
    cardinality: one
    context_editable: default
  - code: components
    value_type: owned_records
    blueprint: own_component
    back_link: line
  - code: position
    value_type: integer
  - code: reference
    value_type: string
  - code: number
    value_type: string
    generated: {format: 'L-{n:03}'}
  - code: note
    value_type: string"#;

const COMPONENT: &str = r#"format_version: 1
code: own_component
name: Line component
kind: record
record_schema: '{"type":"object","required":["line"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [part]
attributes:
  - code: line
    value_type: relationship
    target_blueprint: own_line
    cardinality: one
    context_editable: default
  - code: part
    value_type: string"#;

/// A line whose required `sku` is unique across lines, so no copy can have it.
const KEYED_LINE: &str = r#"format_version: 1
code: own_keyed_line
name: Keyed line
kind: record
record_schema: '{"type":"object","required":["order","sku"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: own_order
    cardinality: one
    context_editable: default
  - code: sku
    value_type: string"#;

const STOCK_ITEM: &str = r#"format_version: 1
code: own_stock_item
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
unique_keys:
  - code: item
    attributes: [item]
attributes:
  - code: item
    value_type: string
  - code: quantity
    value_type: number
    balance: {}"#;

/// A receipt line of an order that posts stock when its own status becomes
/// `posted`, with `duplicate` settings for its copies.
fn receipt_line(code: &str, duplicate: &str) -> String {
    format!(
        r#"format_version: 1
code: {code}
name: Receipt line
kind: record
{duplicate}
record_schema: '{{"type":"object","required":["order"]}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
movements:
  - code: receive
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: own_stock_item
      balance: quantity
      key: item
      values: {{item: item}}
      create_missing: true
    apply_on: [{{attribute: status, to: posted}}]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: own_order
    cardinality: one
    context_editable: default
  - code: item
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: status
    value_type: string
    default_value: draft
    value_schema: '{STATUS}'
  - code: stock_item
    value_type: relationship
    target_blueprint: own_stock_item
    cardinality: one"#
    )
}

const STATUS: &str = r#"{"type":"string","enum":["draft","posted"],"x-attricat-status":{"version":1,"options":[{"code":"draft","label":"Draft"},{"code":"posted","label":"Posted"}]}}"#;

/// A goods document whose lines post stock when the document is posted,
/// with `duplicate` settings for its copies.
fn document(code: &str, duplicate: &str, line: &str) -> String {
    format!(
        r#"format_version: 1
code: {code}
name: Document
kind: record
{duplicate}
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
    blueprint: {line}
    back_link: document"#
    )
}

/// A line of `document` that its document's posting posts.
fn document_line(code: &str, document: &str) -> String {
    format!(
        r#"format_version: 1
code: {code}
name: Document line
kind: record
record_schema: '{{"type":"object","required":["document"]}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
movements:
  - code: receive
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: own_stock_item
      balance: quantity
      key: item
      values: {{item: item}}
      create_missing: true
    apply_on: [{{relationship: document, attribute: status, to: posted}}]
attributes:
  - code: document
    value_type: relationship
    target_blueprint: {document}
    cardinality: one
    context_editable: default
  - code: item
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: own_stock_item
    cardinality: one"#
    )
}

/// Part `level` of an assembly: part of `parent` (the order, or the part
/// one level up), and owning the parts one level down unless it is the last.
fn part(level: usize, parent: &str, last: bool) -> String {
    let parts = if last {
        String::new()
    } else {
        format!(
            "\n  - code: parts\n    value_type: owned_records\n    blueprint: own_part_{}\n    back_link: parent",
            level + 1
        )
    };
    format!(
        r#"format_version: 1
code: own_part_{level}
name: Part {level}
kind: record
record_schema: '{{"type":"object","required":["parent"]}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: parent
    value_type: relationship
    target_blueprint: {parent}
    cardinality: one
    context_editable: default
  - code: name
    value_type: string{parts}"#
    )
}

fn id(record: &Value) -> Uuid {
    record_uuid(record)
}

async fn duplicate(client: &Client, base_url: &str, record: &Value) -> reqwest::Response {
    client
        .post(format!("{base_url}/v1/records/{}/duplicate", id(record)))
        .send()
        .await
        .unwrap()
}

/// Live records of `blueprint` whose `attribute` links to `owner`, in the
/// order the incoming-relationship table lists them.
async fn owned_by(pool: &PgPool, blueprint: &str, attribute: &str, owner: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(
        r#"SELECT r.id FROM records r
           JOIN blueprints b ON b.id = r.blueprint_id AND b.version = r.blueprint_version
           JOIN attribute_values av ON av.record_id = r.id AND av.active
           JOIN attributes a ON a.id = av.attribute_id
           WHERE b.code = $1 AND a.code = $2 AND av.relationship_target_record_id = $3
             AND r.deleted_at IS NULL
           ORDER BY r.created_at, r.id"#,
    )
    .bind(blueprint)
    .bind(attribute)
    .bind(owner)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The record's form values, as returned by `GET /v1/records/{id}`.
async fn values(client: &Client, base_url: &str, record_id: Uuid) -> Vec<Value> {
    get_json(client, format!("{base_url}/v1/records/{record_id}")).await["values"]
        .as_array()
        .unwrap()
        .clone()
}

/// The value of `code` in `context_id`, or the default context.
fn value_of(values: &[Value], code: &str, context_id: Option<&str>) -> Option<Value> {
    values
        .iter()
        .find(|value| {
            value["attribute_code"] == code
                && match context_id {
                    Some(context) => value["context_id"] == context,
                    None => true,
                }
        })
        .map(|value| {
            if value["kind"] == "relationship" {
                value["target_record_id"].clone()
            } else {
                value["value"].clone()
            }
        })
}

async fn record_count(pool: &PgPool, blueprint: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM records r JOIN blueprints b ON b.id = r.blueprint_id AND b.version = r.blueprint_version WHERE b.code = $1 AND r.deleted_at IS NULL",
    )
    .bind(blueprint)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn line(client: &Client, base_url: &str, order: &Value, position: i64, note: &str) -> Value {
    create_record_with(
        client,
        base_url,
        "own_line",
        json!([
            relationship("order", order),
            scalar("position", position),
            scalar(
                "reference",
                format!("R-{}-{position}", order["id"].as_str().unwrap())
            ),
            scalar("note", note),
        ]),
    )
    .await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn duplicating_an_order_copies_its_lines_and_their_components(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let order_blueprint = create_blueprint(&client, &base_url, &order_with_lines()).await;
    let lines_attribute = order_blueprint["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|attribute| attribute["code"] == "lines")
        .unwrap();
    assert_eq!(lines_attribute["value_type"], "owned_records");
    assert_eq!(lines_attribute["owned_blueprint_code"], "own_line");
    assert_eq!(lines_attribute["back_link"], "order");
    create_blueprint(&client, &base_url, LINE).await;
    create_blueprint(&client, &base_url, COMPONENT).await;
    let context: Value = expect_success(
        client
            .post(format!("{base_url}/contexts"))
            .json(&json!({"code": "own_pl", "data": {}}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let context_id = context["id"].as_str().unwrap().to_owned();

    let order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Spring order")]),
    )
    .await;
    // Created out of position order: copies keep the creation order.
    let third = line(&client, &base_url, &order, 3, "third").await;
    let first = line(&client, &base_url, &order, 1, "first").await;
    let second = line(&client, &base_url, &order, 2, "second").await;
    expect_success(
        client
            .put(format!("{base_url}/v1/records/{}", id(&first)))
            .json(&json!({"values": [{
                "kind": "scalar", "attribute_code": "note",
                "context_id": context_id, "value": "pierwsza"
            }]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "own_component",
        json!([relationship("line", &second), scalar("part", "bolt")]),
    )
    .await;
    // Deleted lines and other orders' lines are not copied.
    let deleted = line(&client, &base_url, &order, 4, "deleted").await;
    expect_status(
        client
            .delete(format!("{base_url}/records/{}", id(&deleted)))
            .send()
            .await
            .unwrap(),
        StatusCode::NO_CONTENT,
    )
    .await;
    let other_order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Other")]),
    )
    .await;
    line(&client, &base_url, &other_order, 1, "elsewhere").await;

    let preview = get_json(
        &client,
        format!("{base_url}/v1/records/{}/duplicate/preview", id(&order)),
    )
    .await;
    let expected_counts = json!([
        {"blueprint_code": "own_line", "blueprint_name": "Order line", "count": 3},
        {"blueprint_code": "own_component", "blueprint_name": "Line component", "count": 1},
    ]);
    assert_eq!(preview["owned_records"], expected_counts, "{preview}");

    let copy = expect_status(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(copy["owned_records"], expected_counts, "{copy}");
    assert_ne!(copy["id"], order["id"]);
    let copy_id = id(&copy);
    assert_eq!(
        value_of(&values(&client, &base_url, copy_id).await, "title", None),
        Some(json!("Spring order"))
    );

    let source_lines = owned_by(&pool, "own_line", "order", id(&order)).await;
    assert_eq!(source_lines, [id(&third), id(&first), id(&second)]);
    let copied_lines = owned_by(&pool, "own_line", "order", copy_id).await;
    assert_eq!(copied_lines.len(), 3);
    let mut notes = Vec::new();
    for (source, copied) in source_lines.iter().zip(&copied_lines) {
        let source_values = values(&client, &base_url, *source).await;
        let copied_values = values(&client, &base_url, *copied).await;
        notes.push(value_of(&copied_values, "note", None).unwrap());
        assert_eq!(
            value_of(&copied_values, "order", None),
            Some(json!(copy_id.to_string()))
        );
        // The position key includes the owner, so it is kept.
        assert_eq!(
            value_of(&copied_values, "position", None),
            value_of(&source_values, "position", None)
        );
        // A key without the owner could never be shared, so it is left out.
        assert_eq!(value_of(&copied_values, "reference", None), None);
        // Generated values are numbered anew.
        let number = value_of(&copied_values, "number", None).unwrap();
        assert_ne!(Some(number), value_of(&source_values, "number", None));
    }
    assert_eq!(notes, [json!("third"), json!("first"), json!("second")]);
    let copied_first = values(&client, &base_url, copied_lines[1]).await;
    assert_eq!(
        value_of(&copied_first, "note", Some(&context_id)),
        Some(json!("pierwsza"))
    );

    // The component of the second line is copied onto the second line's copy.
    let copied_components = owned_by(&pool, "own_component", "line", copied_lines[2]).await;
    assert_eq!(copied_components.len(), 1);
    assert_eq!(
        value_of(
            &values(&client, &base_url, copied_components[0]).await,
            "part",
            None
        ),
        Some(json!("bolt"))
    );
    // The source is unchanged.
    assert_eq!(
        owned_by(&pool, "own_component", "line", id(&second))
            .await
            .len(),
        1
    );
    assert_eq!(
        owned_by(&pool, "own_line", "order", id(&order)).await.len(),
        3
    );

    // Every copy is created with its own audit entry and event.
    let mut created = vec![copy_id, copied_components[0]];
    created.extend(&copied_lines);
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM domain_events WHERE event_type = 'record.created.v1' AND aggregate_id = ANY($1)",
    )
    .bind(&created)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(events, 5);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT record_id) FROM audit_event_changes WHERE record_id = ANY($1)",
    )
    .bind(&created)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 5);

    // Duplicating a line on its own keeps no new owner, so the position key
    // applies as to any record: its required attributes cannot be copied.
    let body = expect_error(
        duplicate(&client, &base_url, &first).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "duplicate_needs_unique_values",
    )
    .await;
    assert_eq!(body["error"]["details"]["blueprint_code"], "own_line");
    assert_eq!(
        body["error"]["details"]["attributes"],
        json!(["order", "position"])
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_owned_record_without_its_required_unique_value_refuses_the_whole_duplicate(
    pool: PgPool,
) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        &order(&[("lines", "own_keyed_line", "order")]),
    )
    .await;
    create_blueprint(&client, &base_url, KEYED_LINE).await;
    let order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Keyed")]),
    )
    .await;
    // An order without lines copies as before.
    expect_status(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "own_keyed_line",
        json!([relationship("order", &order), scalar("sku", "SKU-1")]),
    )
    .await;
    let orders = record_count(&pool, "own_order").await;
    let body = expect_error(
        duplicate(&client, &base_url, &order).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "duplicate_needs_unique_values",
    )
    .await;
    assert_eq!(body["error"]["details"]["blueprint_code"], "own_keyed_line");
    assert_eq!(body["error"]["details"]["attributes"], json!(["sku"]));
    assert_eq!(record_count(&pool, "own_order").await, orders);
    assert_eq!(record_count(&pool, "own_keyed_line").await, 1);

    server.abort();
}

/// Sets a record's status, which may post its movements.
async fn set_status(client: &Client, base_url: &str, record: &Value, status: &str) {
    let form = get_json(client, format!("{base_url}/v1/records/{}", id(record))).await;
    expect_success(
        client
            .put(format!("{base_url}/v1/records/{}", id(record)))
            .json(&json!({
                "expected_updated_at": form["record"]["updated_at"],
                "values": [scalar("status", status)],
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
}

async fn applications(pool: &PgPool) -> i64 {
    count(pool, "SELECT count(*) FROM record_movement_applications").await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn owned_records_are_copied_only_when_their_copies_post_nothing(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        &order(&[
            ("lines", "own_receipt_line", "order"),
            ("draft_lines", "own_draft_receipt_line", "order"),
        ]),
    )
    .await;
    create_blueprint(&client, &base_url, STOCK_ITEM).await;
    // Copies of these lines keep their status; copies of the draft lines
    // start as drafts.
    create_blueprint(&client, &base_url, &receipt_line("own_receipt_line", "")).await;
    create_blueprint(
        &client,
        &base_url,
        &receipt_line(
            "own_draft_receipt_line",
            "duplicate:\n  values: {status: draft}",
        ),
    )
    .await;
    let order_with = |title: &str| {
        create_record_with(
            &client,
            &base_url,
            "own_order",
            json!([scalar("title", title)]),
        )
    };
    let receipt_line_of = |blueprint: &'static str, order: &Value| {
        create_record_with(
            &client,
            &base_url,
            blueprint,
            json!([
                relationship("order", order),
                scalar("item", "bolt"),
                scalar("quantity", 5),
            ]),
        )
    };

    // Draft lines have posted nothing, and their copies post nothing either.
    let order = order_with("Receipt").await;
    let receipt_line = receipt_line_of("own_receipt_line", &order).await;
    let copy = expect_status(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    let copied_lines = owned_by(&pool, "own_receipt_line", "order", id(&copy)).await;
    assert_eq!(copied_lines.len(), 1);
    assert_eq!(applications(&pool).await, 0);

    // A posted line's copy would keep `posted` and post again.
    set_status(&client, &base_url, &receipt_line, "posted").await;
    assert_eq!(applications(&pool).await, 1);
    let orders = record_count(&pool, "own_order").await;
    let lines = record_count(&pool, "own_receipt_line").await;
    let body = expect_error(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CONFLICT,
        "duplicate_owned_movements_applied",
    )
    .await;
    assert_eq!(
        body["error"]["details"]["blueprint_codes"],
        json!(["own_receipt_line"])
    );
    assert_eq!(record_count(&pool, "own_order").await, orders);
    assert_eq!(record_count(&pool, "own_receipt_line").await, lines);
    assert_eq!(applications(&pool).await, 1);

    // A line whose copies start as drafts copies after posting, unposted.
    let order = order_with("Draft copies").await;
    let draft_line = receipt_line_of("own_draft_receipt_line", &order).await;
    set_status(&client, &base_url, &draft_line, "posted").await;
    assert_eq!(applications(&pool).await, 2);
    let copy = expect_status(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    let copied_lines = owned_by(&pool, "own_draft_receipt_line", "order", id(&copy)).await;
    assert_eq!(copied_lines.len(), 1);
    assert_eq!(
        value_of(
            &values(&client, &base_url, copied_lines[0]).await,
            "status",
            None
        ),
        Some(json!("draft"))
    );
    assert_eq!(applications(&pool).await, 2);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn lines_posted_by_their_document_copy_only_into_an_unposted_document(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url, STOCK_ITEM).await;
    create_blueprint(
        &client,
        &base_url,
        &document("own_document", "duplicate: {}", "own_document_line"),
    )
    .await;
    create_blueprint(
        &client,
        &base_url,
        &document(
            "own_draft_document",
            "duplicate:\n  values: {status: draft}",
            "own_draft_document_line",
        ),
    )
    .await;
    create_blueprint(
        &client,
        &base_url,
        &document_line("own_document_line", "own_document"),
    )
    .await;
    create_blueprint(
        &client,
        &base_url,
        &document_line("own_draft_document_line", "own_draft_document"),
    )
    .await;
    let posted_document = |blueprint: &'static str, line_blueprint: &'static str| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            let document = create_record_with(
                &client,
                &base_url,
                blueprint,
                json!([scalar("title", "Goods receipt")]),
            )
            .await;
            create_record_with(
                &client,
                &base_url,
                line_blueprint,
                json!([
                    relationship("document", &document),
                    scalar("item", "nut"),
                    scalar("quantity", 3),
                ]),
            )
            .await;
            set_status(&client, &base_url, &document, "posted").await;
            document
        }
    };

    // A copy that stays posted would get lines its posting never posted.
    let document = posted_document("own_document", "own_document_line").await;
    assert_eq!(applications(&pool).await, 1);
    let documents = record_count(&pool, "own_document").await;
    let body = expect_error(
        duplicate(&client, &base_url, &document).await,
        StatusCode::CONFLICT,
        "duplicate_owned_movements_applied",
    )
    .await;
    assert_eq!(
        body["error"]["details"]["blueprint_codes"],
        json!(["own_document_line"])
    );
    assert_eq!(record_count(&pool, "own_document").await, documents);

    // A copy that starts as a draft gets unposted lines, posted later with it.
    let document = posted_document("own_draft_document", "own_draft_document_line").await;
    assert_eq!(applications(&pool).await, 2);
    let copy = expect_status(
        duplicate(&client, &base_url, &document).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        value_of(&values(&client, &base_url, id(&copy)).await, "status", None),
        Some(json!("draft"))
    );
    let copied_lines = owned_by(&pool, "own_draft_document_line", "document", id(&copy)).await;
    assert_eq!(copied_lines.len(), 1);
    assert_eq!(applications(&pool).await, 2);
    set_status(&client, &base_url, &copy, "posted").await;
    assert_eq!(applications(&pool).await, 3);

    server.abort();
}

/// An order line whose movement its goods document's posting posts; the
/// document is not part of the order, so a copy links to the same one.
const ORDER_RECEIPT_LINE: &str = r#"format_version: 1
code: own_order_receipt_line
name: Order receipt line
kind: record
record_schema: '{"type":"object","required":["order"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [item]
movements:
  - code: receive
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: own_stock_item
      balance: quantity
      key: item
      values: {item: item}
      create_missing: true
    apply_on: [{relationship: document, attribute: status, to: posted}]
attributes:
  - code: order
    value_type: relationship
    target_blueprint: own_order
    cardinality: one
    context_editable: default
  - code: document
    value_type: relationship
    target_blueprint: own_document
    cardinality: one
    context_editable: default
  - code: item
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: own_stock_item
    cardinality: one"#;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn lines_posted_through_another_record_are_not_copied_onto_it(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        &order(&[("lines", "own_order_receipt_line", "order")]),
    )
    .await;
    create_blueprint(&client, &base_url, STOCK_ITEM).await;
    create_blueprint(
        &client,
        &base_url,
        &document("own_document", "duplicate: {}", "own_document_line"),
    )
    .await;
    create_blueprint(&client, &base_url, ORDER_RECEIPT_LINE).await;
    let order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Linked receipt")]),
    )
    .await;
    let document = create_record_with(
        &client,
        &base_url,
        "own_document",
        json!([scalar("title", "Goods receipt")]),
    )
    .await;
    create_record_with(
        &client,
        &base_url,
        "own_order_receipt_line",
        json!([
            relationship("order", &order),
            relationship("document", &document),
            scalar("item", "washer"),
            scalar("quantity", 2),
        ]),
    )
    .await;
    set_status(&client, &base_url, &document, "posted").await;
    assert_eq!(applications(&pool).await, 1);

    // The copy would join the posted document's settled lines unposted.
    let orders = record_count(&pool, "own_order").await;
    let lines = record_count(&pool, "own_order_receipt_line").await;
    expect_error(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CONFLICT,
        "movement_lines_locked",
    )
    .await;
    assert_eq!(record_count(&pool, "own_order").await, orders);
    assert_eq!(record_count(&pool, "own_order_receipt_line").await, lines);
    assert_eq!(applications(&pool).await, 1);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_reader_of_the_order_reads_and_copies_its_lines(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let order_blueprint = create_blueprint(&client, &base_url, &order_with_lines()).await;
    let line_blueprint = create_blueprint(&client, &base_url, LINE).await;
    let order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Restricted")]),
    )
    .await;
    line(&client, &base_url, &order, 1, "secret").await;
    let family = |blueprint: &Value| -> Uuid {
        blueprint["blueprint"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    };

    // May create records anywhere, but read only orders.
    let writer = create_role(&pool, "own_writer", &["records.write"]).await;
    let reader = create_role(&pool, "own_reader", &["records.read"]).await;

    // Reading the lines but not the order is not enough: the copy would
    // show the order's values.
    let (line_reader, line_membership) = add_workspace_user(&pool).await;
    grant_role(&pool, line_membership, writer, GrantScope::Workspace).await;
    grant_role(
        &pool,
        line_membership,
        reader,
        GrantScope::BlueprintFamily(family(&line_blueprint)),
    )
    .await;
    let orders = record_count(&pool, "own_order").await;
    expect_error(
        duplicate(&client_for(line_reader), &base_url, &order).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;
    assert_eq!(record_count(&pool, "own_order").await, orders);

    // The lines are part of the order, so its readers read them too.
    let (user, membership) = add_workspace_user(&pool).await;
    grant_role(&pool, membership, writer, GrantScope::Workspace).await;
    grant_role(
        &pool,
        membership,
        reader,
        GrantScope::BlueprintFamily(family(&order_blueprint)),
    )
    .await;
    let restricted = client_for(user);
    let preview = get_json(
        &restricted,
        format!("{base_url}/v1/records/{}/duplicate/preview", id(&order)),
    )
    .await;
    assert_eq!(
        preview["owned_records"],
        json!([{"blueprint_code": "own_line", "blueprint_name": "Order line", "count": 1}]),
        "{preview}"
    );
    let copy = expect_status(
        duplicate(&restricted, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(copy["owned_records"][0]["count"], 1);
    assert_eq!(record_count(&pool, "own_line").await, 2);

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn nested_owned_records_are_copied_down_to_the_depth_limit(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(
        &client,
        &base_url,
        &order(&[("parts", "own_part_1", "parent")]),
    )
    .await;
    // One level deeper than Core follows.
    let levels = MAX_OWNED_RECORD_DEPTH + 1;
    for level in 1..=levels {
        let parent = if level == 1 {
            "own_order".to_owned()
        } else {
            format!("own_part_{}", level - 1)
        };
        create_blueprint(&client, &base_url, &part(level, &parent, level == levels)).await;
    }
    let order = create_record_with(
        &client,
        &base_url,
        "own_order",
        json!([scalar("title", "Assembly")]),
    )
    .await;
    let mut parent = order.clone();
    for level in 1..=levels {
        parent = create_record_with(
            &client,
            &base_url,
            &format!("own_part_{level}"),
            json!([
                relationship("parent", &parent),
                scalar("name", format!("level {level}"))
            ]),
        )
        .await;
    }
    let copy = expect_status(
        duplicate(&client, &base_url, &order).await,
        StatusCode::CREATED,
    )
    .await;
    let expected: Vec<Value> = (1..=MAX_OWNED_RECORD_DEPTH)
        .map(|level| {
            json!({
                "blueprint_code": format!("own_part_{level}"),
                "blueprint_name": format!("Part {level}"),
                "count": 1,
            })
        })
        .collect();
    assert_eq!(copy["owned_records"], json!(expected));
    let mut owner = id(&copy);
    for level in 1..=MAX_OWNED_RECORD_DEPTH {
        let parts = owned_by(&pool, &format!("own_part_{level}"), "parent", owner).await;
        assert_eq!(parts.len(), 1, "level {level}");
        owner = parts[0];
    }
    // The deepest level is past the limit and stays with the source only.
    assert!(
        owned_by(&pool, &format!("own_part_{levels}"), "parent", owner)
            .await
            .is_empty()
    );
    assert_eq!(record_count(&pool, &format!("own_part_{levels}")).await, 1);

    // A part's blueprint declares no duplicate, so a part cannot be copied
    // on its own, though it is copied as part of its order.
    let body = expect_error(
        duplicate(&client, &base_url, &parent).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "duplicate_disabled",
    )
    .await;
    assert_eq!(
        body["error"]["details"]["blueprint_code"],
        format!("own_part_{levels}")
    );
    let preview = expect_error(
        client
            .get(format!(
                "{base_url}/v1/records/{}/duplicate/preview",
                id(&parent)
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "duplicate_disabled",
    )
    .await;
    assert_eq!(
        preview["error"]["details"]["blueprint_code"],
        format!("own_part_{levels}")
    );

    server.abort();
}

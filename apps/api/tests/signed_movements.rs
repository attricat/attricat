//! Signed movements: a correction's quantity may be positive, negative or
//! zero. A negative quantity moves the other way, and zero moves nothing.

use crate::support;

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use support::*;

const PRODUCT: &str = r#"
format_version: 1
code: sg_product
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

const UNIT_CONVERSION: &str = r#"
format_version: 1
code: sg_unit_conversion
name: Unit conversion
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [unit]
unique_keys:
  - code: product_unit
    attributes: [product, unit]
attributes:
  - code: product
    value_type: relationship
    target_blueprint: sg_product
    cardinality: one
  - code: unit
    value_type: string
  - code: factor
    value_type: number
"#;

const STOCK_ITEM: &str = r#"
format_version: 1
code: sg_stock_item
name: Stock item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
unique_keys:
  - code: product
    attributes: [product]
attributes:
  - code: product
    value_type: relationship
    target_blueprint: sg_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    balance: {min: 0}
  - code: corrections
    value_type: integer
    balance: {}
"#;

/// An ordinary, unsigned goods receipt.
const RECEIPT: &str = r#"
format_version: 1
code: sg_receipt
name: Receipt
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
attributes:
  - code: product
    value_type: relationship
    target_blueprint: sg_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: sg_stock_item
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target:
      relationship: stock_item
      blueprint: sg_stock_item
      balance: quantity
      key: product
      values: {product: product}
      create_missing: true
"#;

/// A stock correction applied when created, in a converted unit when it
/// links one.
const CORRECTION: &str = r#"
format_version: 1
code: sg_correction
name: Correction
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
attributes:
  - code: product
    value_type: relationship
    target_blueprint: sg_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: conversion
    value_type: relationship
    target_blueprint: sg_unit_conversion
    cardinality: one
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: sg_stock_item
    cardinality: one
  - code: base_quantity
    value_type: number
  - code: reverses
    value_type: relationship
    target_blueprint: sg_correction
    cardinality: one
    context_editable: default
movements:
  - code: stock
    direction: in
    quantity: quantity
    signed: true
    factor: {relationship: conversion, attribute: factor}
    result: base_quantity
    target:
      relationship: stock_item
      blueprint: sg_stock_item
      balance: quantity
      key: product
      values: {product: product}
    reversal: {relationship: reverses}
"#;

const DOCUMENT: &str = r#"
format_version: 1
code: sg_document
name: Correction document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: status
    value_type: string
    value_schema: |-
      {"type":"string","enum":["draft","posted"],"x-attricat-status":{"version":1,
        "options":[{"code":"draft","label":"Draft"},{"code":"posted","label":"Posted"}],
        "transitions":[{"from":null,"to":"draft"},{"from":"draft","to":"posted"}]}}
"#;

/// A line of a correction document, applied when the document is posted.
/// `tally` counts the corrections that moved stock, so it requires `stock`.
const LINE: &str = r#"
format_version: 1
code: sg_line
name: Correction line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [quantity]
attributes:
  - code: document
    value_type: relationship
    target_blueprint: sg_document
    cardinality: one
    context_editable: default
  - code: product
    value_type: relationship
    target_blueprint: sg_product
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: count
    value_type: integer
    context_editable: default
  - code: stock_item
    value_type: relationship
    target_blueprint: sg_stock_item
    cardinality: one
  - code: base_quantity
    value_type: number
movements:
  - code: stock
    direction: in
    quantity: quantity
    signed: true
    result: base_quantity
    target: {relationship: stock_item, blueprint: sg_stock_item, balance: quantity,
             key: product, values: {product: product}}
    apply_on: [{relationship: document, attribute: status, to: posted}]
  - code: tally
    direction: in
    quantity: count
    target: {relationship: stock_item, blueprint: sg_stock_item, balance: corrections,
             key: product, values: {product: product}}
    apply_on: [{relationship: document, attribute: status, to: posted}]
    requires: [stock]
"#;

struct Fixture {
    client: Client,
    base_url: String,
    pool: PgPool,
}

impl Fixture {
    async fn new(pool: PgPool) -> (Self, tokio::task::JoinHandle<()>) {
        let (base_url, server) = start_server(pool.clone()).await;
        let client = authenticated_client();
        for definition in [
            PRODUCT,
            UNIT_CONVERSION,
            STOCK_ITEM,
            RECEIPT,
            CORRECTION,
            DOCUMENT,
            LINE,
        ] {
            expect_status(
                publish_response(&client, &base_url, definition).await,
                StatusCode::OK,
            )
            .await;
        }
        (
            Self {
                client,
                base_url,
                pool,
            },
            server,
        )
    }

    async fn create(&self, blueprint: &str, values: Value) -> Value {
        create_record_with(&self.client, &self.base_url, blueprint, values).await
    }

    async fn post(&self, blueprint: &str, values: Value) -> reqwest::Response {
        post_record(&self.client, &self.base_url, blueprint, values).await
    }

    /// A product with `quantity` received into stock, and its stock item.
    async fn stocked(&self, name: &str, quantity: i64) -> (Value, Uuid) {
        let product = self
            .create("sg_product", json!([scalar("name", name)]))
            .await;
        let receipt = self
            .create(
                "sg_receipt",
                json!([
                    relationship("product", &product),
                    scalar("quantity", quantity)
                ]),
            )
            .await;
        let stock_item = self.linked(&receipt, "stock_item").await.unwrap();
        (product, stock_item)
    }

    async fn correct(
        &self,
        product: &Value,
        quantity: Value,
        conversion: Option<&Value>,
    ) -> reqwest::Response {
        let mut values = vec![
            relationship("product", product),
            scalar("quantity", quantity),
        ];
        if let Some(conversion) = conversion {
            values.push(relationship("conversion", conversion));
        }
        self.post("sg_correction", Value::Array(values)).await
    }

    /// The default-context number of a record attribute, as stored.
    async fn number(&self, record_id: Uuid, code: &str) -> Option<String> {
        sqlx::query_scalar::<_, Option<String>>(
            r#"SELECT COALESCE(av.value_number::text, av.value_integer::text)
               FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id
               JOIN attribute_contexts c ON c.id = av.context_id AND c.code = $3
               WHERE av.record_id = $1 AND a.code = $2 AND av.active
                 AND av.relationship_target_record_id IS NULL"#,
        )
        .bind(record_id)
        .bind(code)
        .bind(DEFAULT_CONTEXT_CODE)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
        .flatten()
    }

    async fn stock(&self, stock_item: Uuid) -> String {
        self.number(stock_item, "quantity").await.unwrap()
    }

    async fn result(&self, record: &Value) -> Option<String> {
        self.number(record_uuid(record), "base_quantity").await
    }

    async fn linked(&self, record: &Value, code: &str) -> Option<Uuid> {
        sqlx::query_scalar(
            r#"SELECT av.relationship_target_record_id FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id
               WHERE av.record_id = $1 AND a.code = $2 AND av.active"#,
        )
        .bind(record_uuid(record))
        .bind(code)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }

    /// The record's applications as `(movement, direction, amount)`.
    async fn applications(&self, record: &Value) -> Vec<(String, String, String)> {
        sqlx::query_as(
            r#"SELECT movement_code, direction, amount::text
               FROM record_movement_applications
               WHERE record_id = $1 ORDER BY movement_code"#,
        )
        .bind(record_uuid(record))
        .fetch_all(&self.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|(code, direction, amount): (String, String, String)| {
            let amount = amount
                .parse::<rust_decimal::Decimal>()
                .unwrap()
                .normalize()
                .to_string();
            (code, direction, amount)
        })
        .collect()
    }

    /// The stock item's movement history as `(record, direction, amount)`.
    async fn ledger(&self, stock_item: Uuid) -> Vec<(Value, String, String)> {
        let page = get_json(
            &self.client,
            format!("{}/v1/records/{stock_item}/movements", self.base_url),
        )
        .await;
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["record_id"].clone(),
                    item["direction"].as_str().unwrap().to_owned(),
                    item["amount"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    fn record_url(&self, record: &Value) -> String {
        format!(
            "{}/v1/records/{}",
            self.base_url,
            record["id"].as_str().unwrap()
        )
    }

    async fn form(&self, record: &Value) -> Value {
        get_json(&self.client, self.record_url(record)).await
    }

    async fn post_document(&self, document: &Value) -> reqwest::Response {
        let current = self.form(document).await;
        self.client
            .put(self.record_url(document))
            .json(&json!({
                "expected_updated_at": current["record"]["updated_at"],
                "values": [scalar("status", "posted")],
            }))
            .send()
            .await
            .unwrap()
    }

    async fn line(&self, document: &Value, product: &Value, quantity: Value) -> reqwest::Response {
        let mut values = vec![
            relationship("document", document),
            relationship("product", product),
            scalar("count", 1),
        ];
        if !quantity.is_null() {
            values.push(scalar("quantity", quantity));
        }
        self.post("sg_line", Value::Array(values)).await
    }

    async fn delete(&self, record: &Value) -> reqwest::Response {
        self.client
            .delete(format!(
                "{}/records/{}",
                self.base_url,
                record["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap()
    }
}

fn applied(code: &str, direction: &str, amount: &str) -> (String, String, String) {
    (code.to_owned(), direction.to_owned(), amount.to_owned())
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn signed_quantities_move_both_ways_and_respect_the_minimum(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 100).await;
    let box_of_12 = fixture
        .create(
            "sg_unit_conversion",
            json!([
                relationship("product", &bolt),
                scalar("unit", "box"),
                scalar("factor", 12)
            ]),
        )
        .await;

    // A positive quantity moves in `direction`, as an unsigned one does.
    let more = expect_success(fixture.correct(&bolt, json!(3), None).await).await;
    assert_eq!(fixture.stock(stock_item).await, "103");
    assert_eq!(fixture.result(&more).await.as_deref(), Some("3"));
    assert_eq!(
        fixture.applications(&more).await,
        [applied("stock", "in", "3")]
    );

    // A negative one moves its absolute value the other way; the result
    // keeps the sign.
    let less = expect_success(fixture.correct(&bolt, json!(-5), None).await).await;
    assert_eq!(fixture.stock(stock_item).await, "98");
    assert_eq!(fixture.result(&less).await.as_deref(), Some("-5"));
    assert_eq!(
        fixture.applications(&less).await,
        [applied("stock", "out", "5")]
    );
    assert_eq!(fixture.linked(&less, "stock_item").await, Some(stock_item));

    // The factor scales the signed quantity.
    let boxes = expect_success(fixture.correct(&bolt, json!(-2), Some(&box_of_12)).await).await;
    assert_eq!(fixture.stock(stock_item).await, "74");
    assert_eq!(fixture.result(&boxes).await.as_deref(), Some("-24"));
    assert_eq!(
        fixture.applications(&boxes).await,
        [applied("stock", "out", "24")]
    );
    let half_box = expect_success(fixture.correct(&bolt, json!(0.5), Some(&box_of_12)).await).await;
    assert_eq!(fixture.stock(stock_item).await, "80");
    assert_eq!(fixture.result(&half_box).await.as_deref(), Some("6"));

    // The minimum applies to the direction the stock actually moves.
    let body = expect_error(
        fixture.correct(&bolt, json!(-81), None).await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    let details = &body["error"]["details"];
    assert_eq!(details["available"], "80", "{body}");
    assert_eq!(details["requested"], "81", "{body}");
    assert_eq!(fixture.stock(stock_item).await, "80");

    // The history keeps positive amounts with a direction, so replaying it
    // needs no sign handling.
    let ledger = fixture.ledger(stock_item).await;
    let moves: Vec<(&str, &str)> = ledger
        .iter()
        .map(|(_, direction, amount)| (direction.as_str(), amount.as_str()))
        .collect();
    assert_eq!(
        moves,
        [
            ("in", "100"),
            ("in", "3"),
            ("out", "5"),
            ("out", "24"),
            ("in", "6")
        ]
    );
    assert_eq!(ledger[2].0, less["id"]);
    assert_eq!(
        fixture.form(&less).await["applied_movements"],
        json!(["stock"])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_zero_or_empty_signed_quantity_applies_nothing(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 10).await;

    for quantity in [json!(0), json!(0.0), json!(-0)] {
        let zero = expect_success(fixture.correct(&bolt, quantity, None).await).await;
        assert!(fixture.applications(&zero).await.is_empty());
        // Core writes neither a result nor a target for a movement that did
        // not apply.
        assert_eq!(fixture.result(&zero).await, None);
        assert_eq!(fixture.linked(&zero, "stock_item").await, None);
        assert_eq!(fixture.form(&zero).await["applied_movements"], json!([]));
    }
    let empty = expect_success(
        fixture
            .post("sg_correction", json!([relationship("product", &bolt)]))
            .await,
    )
    .await;
    assert!(fixture.applications(&empty).await.is_empty());
    assert_eq!(fixture.stock(stock_item).await, "10");
    assert_eq!(fixture.ledger(stock_item).await.len(), 1);

    // Nothing applied, so there is nothing to reverse, and the record may be
    // deleted like any record without an applied movement.
    expect_error(
        fixture
            .post("sg_correction", json!([relationship("reverses", &empty)]))
            .await,
        StatusCode::CONFLICT,
        "movement_not_applied",
    )
    .await;
    expect_success(fixture.delete(&empty).await).await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_reversal_moves_back_a_negative_application(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 10).await;
    let less = expect_success(fixture.correct(&bolt, json!(-4), None).await).await;
    assert_eq!(fixture.stock(stock_item).await, "6");

    let reversal = expect_success(
        fixture
            .post("sg_correction", json!([relationship("reverses", &less)]))
            .await,
    )
    .await;
    assert_eq!(fixture.stock(stock_item).await, "10");
    assert_eq!(
        fixture.applications(&reversal).await,
        [applied("stock", "in", "4")]
    );
    // The reversal copies the original's inputs and result.
    assert_eq!(
        fixture
            .number(record_uuid(&reversal), "quantity")
            .await
            .as_deref(),
        Some("-4")
    );
    assert_eq!(fixture.result(&reversal).await.as_deref(), Some("-4"));
    expect_error(
        fixture
            .post("sg_correction", json!([relationship("reverses", &less)]))
            .await,
        StatusCode::CONFLICT,
        "movement_already_reversed",
    )
    .await;

    // Reversing a positive correction takes its stock back out, within the
    // minimum.
    let more = expect_success(fixture.correct(&bolt, json!(5), None).await).await;
    expect_success(fixture.correct(&bolt, json!(-12), None).await).await;
    assert_eq!(fixture.stock(stock_item).await, "3");
    expect_error(
        fixture
            .post("sg_correction", json!([relationship("reverses", &more)]))
            .await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    let moves: Vec<String> = fixture
        .ledger(stock_item)
        .await
        .into_iter()
        .map(|(_, direction, amount)| format!("{direction} {amount}"))
        .collect();
    assert_eq!(moves, ["in 10", "out 4", "in 4", "in 5", "out 12"]);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn unsigned_movements_still_refuse_zero_empty_and_negative_quantities(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 10).await;
    for quantity in [json!(0), json!(-1), Value::Null] {
        let mut values = vec![relationship("product", &bolt)];
        if !quantity.is_null() {
            values.push(scalar("quantity", quantity));
        }
        let body = expect_error(
            fixture.post("sg_receipt", Value::Array(values)).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "movement_quantity_invalid",
        )
        .await;
        assert_eq!(body["error"]["details"]["attribute"], "quantity", "{body}");
    }
    assert_eq!(fixture.stock(stock_item).await, "10");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn posting_a_document_applies_its_signed_lines_and_settles_a_zero_line(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 10).await;
    let document = fixture
        .create(
            "sg_document",
            json!([scalar("number", "C-1"), scalar("status", "draft")]),
        )
        .await;
    let up = expect_success(fixture.line(&document, &bolt, json!(2)).await).await;
    let down = expect_success(fixture.line(&document, &bolt, json!(-3)).await).await;
    let price_only = expect_success(fixture.line(&document, &bolt, json!(0)).await).await;

    expect_success(fixture.post_document(&document).await).await;
    assert_eq!(fixture.stock(stock_item).await, "9");
    assert_eq!(
        fixture.applications(&up).await,
        [applied("stock", "in", "2"), applied("tally", "in", "1")]
    );
    assert_eq!(
        fixture.applications(&down).await,
        [applied("stock", "out", "3"), applied("tally", "in", "1")]
    );
    assert_eq!(fixture.result(&down).await.as_deref(), Some("-3"));
    // The zero line moves nothing, and `tally`, which requires `stock`, is
    // skipped with it.
    assert!(fixture.applications(&price_only).await.is_empty());
    assert_eq!(fixture.result(&price_only).await, None);
    assert_eq!(
        fixture.number(stock_item, "corrections").await.as_deref(),
        Some("2")
    );

    // The document's lines are settled, the zero line among them.
    assert_eq!(
        fixture.form(&document).await["settled_lines"],
        json!([{"blueprint": "sg_line", "relationship": "document"}])
    );
    expect_error(
        fixture.delete(&price_only).await,
        StatusCode::CONFLICT,
        "movement_lines_locked",
    )
    .await;
    expect_error(
        fixture.line(&document, &bolt, json!(1)).await,
        StatusCode::CONFLICT,
        "movement_lines_locked",
    )
    .await;
    // Only applied movements guard their values: the zero line's quantity
    // stays editable, and the passed trigger does not apply it later.
    let current = fixture.form(&price_only).await;
    expect_success(
        fixture
            .client
            .put(fixture.record_url(&price_only))
            .json(&json!({
                "expected_updated_at": current["record"]["updated_at"],
                "values": [scalar("quantity", 4)],
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert!(fixture.applications(&price_only).await.is_empty());
    assert_eq!(fixture.stock(stock_item).await, "9");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_negative_line_respects_the_minimum_and_zero_lines_settle_nothing(pool: PgPool) {
    let (fixture, server) = Fixture::new(pool).await;
    let (bolt, stock_item) = fixture.stocked("Bolt", 10).await;

    // A line taking more than the stock fails the whole posting.
    let short = fixture
        .create(
            "sg_document",
            json!([scalar("number", "C-2"), scalar("status", "draft")]),
        )
        .await;
    expect_success(fixture.line(&short, &bolt, json!(-11)).await).await;
    expect_error(
        fixture.post_document(&short).await,
        StatusCode::CONFLICT,
        "balance_below_minimum",
    )
    .await;
    assert_eq!(fixture.stock(stock_item).await, "10");

    // A document whose lines all move nothing posts, and settles nothing.
    let prices = fixture
        .create(
            "sg_document",
            json!([scalar("number", "C-3"), scalar("status", "draft")]),
        )
        .await;
    let zero = expect_success(fixture.line(&prices, &bolt, json!(0)).await).await;
    let empty = expect_success(fixture.line(&prices, &bolt, Value::Null).await).await;
    expect_success(fixture.post_document(&prices).await).await;
    assert!(fixture.applications(&zero).await.is_empty());
    assert!(fixture.applications(&empty).await.is_empty());
    assert_eq!(fixture.form(&prices).await["settled_lines"], json!([]));
    assert_eq!(fixture.stock(stock_item).await, "10");
    expect_success(fixture.delete(&zero).await).await;
    server.abort();
}

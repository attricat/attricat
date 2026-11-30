//! Unit suffixes read through `suffix` paths: a document's quantity shows its
//! unit conversion's unit, or else its item's base unit, as the reader may
//! see them in the displayed context.

use crate::support;

use std::collections::HashMap;

use api::repository::{AttricatRepository, AuthorizationActor};
use api::telemetry::{LogFormat, init_tracing};
use support::*;

const UNIT: &str = r#"
format_version: 1
code: sx_unit
name: Unit
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [code]
attributes:
  - code: code
    value_type: string
"#;

const ITEM: &str = r#"
format_version: 1
code: sx_item
name: Item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: base_unit
    value_type: relationship
    target_blueprint: sx_unit
    cardinality: one
"#;

const CONVERSION: &str = r#"
format_version: 1
code: sx_conversion
name: Unit conversion
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: unit
    value_type: relationship
    target_blueprint: sx_unit
    cardinality: one
  - code: factor
    value_type: number
"#;

const LINE: &str = r#"
format_version: 1
code: sx_line
name: Stock line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
  detail:
    type: stack
    children:
      - {type: field, field: number}
      - {type: field, field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {type: field, field: base_quantity, suffix: [item.base_unit.code]}
  table:
    type: table
    columns:
      - {field: number}
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {field: base_quantity, suffix: [item.base_unit.code]}
attributes:
  - code: number
    value_type: string
  - code: quantity
    value_type: number
  - code: base_quantity
    value_type: number
  - code: item
    value_type: relationship
    target_blueprint: sx_item
    cardinality: one
  - code: conversion
    value_type: relationship
    target_blueprint: sx_conversion
    cardinality: one
"#;

const CONVERSION_PATH: &str = "conversion.unit.code";
const BASE_UNIT_PATH: &str = "item.base_unit.code";

/// The published blueprints, by code.
struct Catalog {
    blueprints: HashMap<&'static str, Value>,
}

impl Catalog {
    async fn create(client: &Client, base_url: &str) -> Self {
        let mut blueprints = HashMap::new();
        for (code, definition) in [
            ("sx_unit", UNIT),
            ("sx_item", ITEM),
            ("sx_conversion", CONVERSION),
            ("sx_line", LINE),
        ] {
            blueprints.insert(code, create_blueprint(client, base_url, definition).await);
        }
        Self { blueprints }
    }

    fn family(&self, code: &str) -> Uuid {
        Uuid::parse_str(self.blueprints[code]["blueprint"]["id"].as_str().unwrap()).unwrap()
    }
}

/// Saves `definition` as a draft, which checks its paths against the
/// published targets.
async fn draft_response(client: &Client, base_url: &str, definition: &str) -> reqwest::Response {
    client
        .post(format!("{base_url}/blueprints"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap()
}

async fn record(client: &Client, base_url: &str, blueprint: &str, values: Value) -> Value {
    create_record_with(client, base_url, blueprint, values).await
}

async fn set_values(client: &Client, base_url: &str, record: &Value, values: Value) {
    expect_success(
        client
            .post(format!(
                "{base_url}/records/{}/values",
                record["id"].as_str().unwrap()
            ))
            .json(&json!({ "values": values }))
            .send()
            .await
            .unwrap(),
    )
    .await;
}

/// A unit `pcs`, an item counted in it, and a conversion into `box`.
struct Stock {
    pieces: Value,
    item: Value,
    conversion: Value,
}

impl Stock {
    async fn create(client: &Client, base_url: &str) -> Self {
        let pieces = record(client, base_url, "sx_unit", json!([scalar("code", "pcs")])).await;
        let boxes = record(client, base_url, "sx_unit", json!([scalar("code", "box")])).await;
        let item = record(
            client,
            base_url,
            "sx_item",
            json!([scalar("name", "Bolt"), relationship("base_unit", &pieces)]),
        )
        .await;
        let conversion = record(
            client,
            base_url,
            "sx_conversion",
            json!([
                scalar("name", "Box of 50"),
                scalar("factor", 50),
                relationship("unit", &boxes)
            ]),
        )
        .await;
        Self {
            pieces,
            item,
            conversion,
        }
    }

    async fn line(&self, client: &Client, base_url: &str, number: &str, links: &[&str]) -> Value {
        let mut values = vec![scalar("number", number), scalar("quantity", 2)];
        for link in links {
            values.push(match *link {
                "item" => relationship("item", &self.item),
                "conversion" => relationship("conversion", &self.conversion),
                other => panic!("unknown link {other}"),
            });
        }
        record(client, base_url, "sx_line", Value::Array(values)).await
    }
}

async fn default_context_id(client: &Client, base_url: &str) -> String {
    get_json(client, format!("{base_url}/contexts/default")).await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The `suffix_values` of a record's resolved preview in `context_id`.
async fn record_suffixes(
    client: &Client,
    base_url: &str,
    record: &Value,
    context_id: &str,
) -> Value {
    let preview = get_json(
        client,
        format!(
            "{base_url}/records/{}/resolved-preview?context_id={context_id}",
            record["id"].as_str().unwrap()
        ),
    )
    .await;
    preview
        .get("suffix_values")
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// The search response for the lines, and its items' `suffix_values` keyed by number.
async fn search_lines(
    client: &Client,
    base_url: &str,
) -> (reqwest::header::HeaderMap, HashMap<String, Value>) {
    search(client, base_url, "sx_line").await
}

/// [`search_lines`] for the lines of blueprint `code`.
async fn search(
    client: &Client,
    base_url: &str,
    code: &str,
) -> (reqwest::header::HeaderMap, HashMap<String, Value>) {
    let response = client
        .post(format!("{base_url}/v1/records/search"))
        .json(&json!({"blueprint": {"code": code}, "page": {"size": 50}}))
        .send()
        .await
        .unwrap();
    let headers = response.headers().clone();
    let body = expect_success(response).await;
    let items = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["table_values"]["number"][0]
                    .as_str()
                    .unwrap()
                    .to_owned(),
                item.get("suffix_values")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
        })
        .collect();
    (headers, items)
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn suffixes_read_each_path_and_follow_renames(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    let converted = stock
        .line(&client, &base_url, "L-1", &["item", "conversion"])
        .await;
    let counted = stock.line(&client, &base_url, "L-2", &["item"]).await;
    let unlinked = stock.line(&client, &base_url, "L-3", &[]).await;
    let context = default_context_id(&client, &base_url).await;

    // Every path with a value is returned; the first listed one is shown.
    assert_eq!(
        record_suffixes(&client, &base_url, &converted, &context).await,
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "pcs"})
    );
    assert_eq!(
        record_suffixes(&client, &base_url, &counted, &context).await,
        json!({BASE_UNIT_PATH: "pcs"})
    );
    // No target: no suffix, and nothing fails.
    assert_eq!(
        record_suffixes(&client, &base_url, &unlinked, &context).await,
        json!({})
    );

    let (_, items) = search_lines(&client, &base_url).await;
    assert_eq!(
        items["L-1"],
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "pcs"})
    );
    assert_eq!(items["L-2"], json!({BASE_UNIT_PATH: "pcs"}));
    assert_eq!(items["L-3"], json!({}));

    // Suffixes are read, not stored: renaming the unit renames every suffix.
    set_values(
        &client,
        &base_url,
        &stock.pieces,
        json!([scalar("code", "pc")]),
    )
    .await;
    assert_eq!(
        record_suffixes(&client, &base_url, &counted, &context).await,
        json!({BASE_UNIT_PATH: "pc"})
    );
    let (_, items) = search_lines(&client, &base_url).await;
    assert_eq!(items["L-2"], json!({BASE_UNIT_PATH: "pc"}));

    server.abort();
}

/// The repository as a member who may read lines, items and units, but no
/// unit conversion. Searches need a workspace-wide read grant, so the
/// member's reads are made on the repository.
async fn reader_without_conversions(pool: &PgPool, catalog: &Catalog) -> AttricatRepository {
    let (reader, membership) = add_workspace_user(pool).await;
    for family in ["sx_line", "sx_item", "sx_unit"] {
        grant_role(
            pool,
            membership,
            VIEWER_ROLE_ID,
            GrantScope::BlueprintFamily(catalog.family(family)),
        )
        .await;
    }
    AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .with_authorization_actor(AuthorizationActor {
            user_id: reader,
            token_id: None,
        })
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_unreadable_hop_falls_through_to_the_next_path(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let catalog = Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    let converted = stock
        .line(&client, &base_url, "L-1", &["item", "conversion"])
        .await;
    let context = default_context_id(&client, &base_url).await;
    let reader = reader_without_conversions(&pool, &catalog).await;

    let preview = reader
        .resolved_preview(record_uuid(&converted), context.parse().unwrap(), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        Value::Object(preview.suffix_values),
        json!({BASE_UNIT_PATH: "pcs"})
    );
    // The owner sees both.
    assert_eq!(
        record_suffixes(&client, &base_url, &converted, &context).await,
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "pcs"})
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn suffixes_resolve_in_the_displayed_context_with_fallback(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    let converted = stock
        .line(&client, &base_url, "L-1", &["item", "conversion"])
        .await;
    let default = default_context_id(&client, &base_url).await;
    let localized = expect_success(
        client
            .post(format!("{base_url}/contexts"))
            .json(&json!({"code": "sx_local", "data": {}}))
            .send()
            .await
            .unwrap(),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Only the base unit has a localized code; the box falls back to the
    // default context's.
    set_values(
        &client,
        &base_url,
        &stock.pieces,
        json!([{"kind": "scalar", "attribute_code": "code", "value": "szt", "context_id": localized}]),
    )
    .await;

    assert_eq!(
        record_suffixes(&client, &base_url, &converted, &localized).await,
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "szt"})
    );
    assert_eq!(
        record_suffixes(&client, &base_url, &converted, &default).await,
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "pcs"})
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_form_reads_the_suffixes_of_a_chosen_relationship(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let catalog = Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    let line = &catalog.blueprints["sx_line"]["blueprint"];
    let request = |relationship: &str, target: &Value| {
        json!({
            "blueprint_id": line["id"],
            "blueprint_version": line["version"],
            "relationship": relationship,
            "target_record_id": target["id"],
        })
    };
    let preview = |client: Client, body: Value| {
        let base_url = base_url.clone();
        async move {
            expect_success(
                client
                    .post(format!("{base_url}/v1/records/default-values"))
                    .json(&body)
                    .send()
                    .await
                    .unwrap(),
            )
            .await
        }
    };

    let chosen = preview(client.clone(), request("conversion", &stock.conversion)).await;
    assert_eq!(chosen["suffix_values"], json!({CONVERSION_PATH: "box"}));
    let chosen = preview(client.clone(), request("item", &stock.item)).await;
    assert_eq!(chosen["suffix_values"], json!({BASE_UNIT_PATH: "pcs"}));

    // A reader who may not read the chosen conversion sees no suffix from it.
    let reader = reader_without_conversions(&pool, &catalog).await;
    let line_id = Uuid::parse_str(line["id"].as_str().unwrap()).unwrap();
    let version = line["version"].as_i64().unwrap();
    let hidden = reader
        .preview_suffixes_from(
            line_id,
            version,
            None,
            "conversion",
            record_uuid(&stock.conversion),
        )
        .await
        .unwrap();
    assert!(hidden.is_empty(), "{hidden:?}");
    let shown = reader
        .preview_suffixes_from(line_id, version, None, "item", record_uuid(&stock.item))
        .await
        .unwrap();
    assert_eq!(Value::Object(shown), json!({BASE_UNIT_PATH: "pcs"}));

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn publishing_checks_suffix_paths_against_published_targets(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    Catalog::create(&client, &base_url).await;
    for (suffix, message) in [
        (
            "item.base_unit",
            "suffix 'item.base_unit' must end on a scalar attribute",
        ),
        ("item.missing.code", "suffix 'item.missing.code'"),
    ] {
        let definition = LINE.replace(
            "suffix: [item.base_unit.code]}\n  table",
            &format!("suffix: [{suffix}]}}\n  table"),
        );
        assert_ne!(definition, LINE);
        let body = expect_error(
            draft_response(&client, &base_url, &definition).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_blueprint_definition",
        )
        .await;
        let error = body["error"]["message"].as_str().unwrap();
        assert!(error.contains(message), "{error}");
    }
    // A table path column's suffix needs a numeric leaf.
    let definition = LINE.replace(
        "      - {field: number}\n",
        "      - {field: number}\n      - {field: item.name, suffix: [item.base_unit.code]}\n",
    );
    let body = expect_error(
        draft_response(&client, &base_url, &definition).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_blueprint_definition",
    )
    .await;
    assert!(
        body["error"]["message"].as_str().unwrap().contains(
            "table column 'item.name' can have a suffix only on a number or integer value"
        ),
        "{body}"
    );

    server.abort();
}

/// The SQL statements the table hydration of a search ran, from its
/// development `Server-Timing` entry.
fn hydrate_queries(headers: &reqwest::header::HeaderMap) -> u64 {
    let timing = headers["server-timing"].to_str().unwrap();
    timing
        .split(',')
        .map(str::trim)
        .find(|entry| entry.starts_with("sql-table-values-hydrate;"))
        .and_then(|entry| entry.rsplit_once("desc=queries-"))
        .map(|(_, count)| count.parse().unwrap())
        .unwrap_or_else(|| panic!("no hydrate timing in {timing}"))
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn suffixes_cost_a_fixed_number_of_queries_per_page(pool: PgPool) {
    // Statement counts come from the SQL timing layer; logs stay off. Another
    // test may have installed it already.
    let _ = init_tracing("suffix-queries", Some("off"), LogFormat::Text, None);
    let (base_url, server) = start_server_with_devtools(pool).await;
    let client = authenticated_client();
    Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    stock
        .line(&client, &base_url, "L-0", &["item", "conversion"])
        .await;
    let (headers, _) = search_lines(&client, &base_url).await;
    let one = hydrate_queries(&headers);
    for number in 1..12 {
        let links: &[&str] = if number % 2 == 0 {
            &["item", "conversion"]
        } else {
            &["item"]
        };
        stock
            .line(&client, &base_url, &format!("L-{number}"), links)
            .await;
    }
    let (headers, items) = search_lines(&client, &base_url).await;
    assert_eq!(items.len(), 12);
    assert_eq!(items["L-1"], json!({BASE_UNIT_PATH: "pcs"}));
    assert_eq!(
        hydrate_queries(&headers),
        one,
        "one row and twelve rows cost the same"
    );

    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
#[ignore = "measurement; run explicitly with --ignored --nocapture"]
async fn measure_suffix_hydrate_queries(pool: PgPool) {
    let _ = init_tracing("suffix-queries", Some("off"), LogFormat::Text, None);
    let (base_url, server) = start_server_with_devtools(pool).await;
    let client = authenticated_client();
    Catalog::create(&client, &base_url).await;
    let stock = Stock::create(&client, &base_url).await;
    let without_suffixes = LINE
        .replace(
            ", suffix: [conversion.unit.code, item.base_unit.code]}",
            "}",
        )
        .replace(", suffix: [item.base_unit.code]}", "}");
    let path_column = |definition: &str| {
        definition.replace(
            "      - {field: number}\n",
            "      - {field: number}\n      - {field: item.base_unit.code}\n",
        )
    };
    let variants = [
        ("no suffixes", without_suffixes.clone()),
        ("suffixes", LINE.to_owned()),
        ("path column, no suffixes", path_column(&without_suffixes)),
        ("path column and suffixes", path_column(LINE)),
    ];
    for (index, (name, definition)) in variants.iter().enumerate() {
        let code = format!("sx_line_{index}");
        create_blueprint(
            &client,
            &base_url,
            &definition.replace("code: sx_line\n", &format!("code: {code}\n")),
        )
        .await;
        for number in 0..20 {
            record(
                &client,
                &base_url,
                &code,
                json!([
                    scalar("number", format!("L-{number}")),
                    scalar("quantity", 2),
                    relationship("item", &stock.item),
                    relationship("conversion", &stock.conversion)
                ]),
            )
            .await;
        }
        let mut counts = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let (headers, _) = search(&client, &base_url, &code).await;
            counts.push((hydrate_queries(&headers), started.elapsed().as_millis()));
        }
        println!("{name}: (queries, ms) {counts:?}");
    }
    server.abort();
}

/// A document whose page lists its lines in an incoming relationship table.
/// The lines' units come from their own table view, which lists the columns
/// in another order and declares no unit for `base_quantity`; that field's
/// layout suffix is not a table column's.
const DOCUMENT: &str = r#"
format_version: 1
code: sx_document
name: Document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
  detail:
    type: stack
    children:
      - {type: field, field: number}
      - type: incoming_relationship_list
        label: Lines
        display: table
        editable: true
        columns: [number, base_quantity, quantity, conversion]
        page_size: 50
        relationships:
          - {source_blueprint: sx_document_line, field: document}
attributes:
  - code: number
    value_type: string
"#;

const DOCUMENT_LINE: &str = r#"
format_version: 1
code: sx_document_line
name: Document line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
  detail:
    type: stack
    children:
      - {type: field, field: number}
      - {type: field, field: base_quantity, suffix: [item.name]}
  table:
    type: table
    columns:
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {field: number}
attributes:
  - code: number
    value_type: string
  - code: quantity
    value_type: number
  - code: base_quantity
    value_type: number
  - code: document
    value_type: relationship
    target_blueprint: sx_document
    cardinality: one
  - code: item
    value_type: relationship
    target_blueprint: sx_item
    cardinality: one
  - code: conversion
    value_type: relationship
    target_blueprint: sx_conversion
    cardinality: one
"#;

const ITEM_NAME_PATH: &str = "item.name";

/// The `suffix_values` of the lines an incoming table on `document` lists,
/// by line number, searched as the web app's table searches them.
async fn incoming_lines(
    client: &Client,
    base_url: &str,
    document: &Value,
) -> HashMap<String, Value> {
    let body = expect_success(
        client
            .post(format!("{base_url}/v1/records/search"))
            .json(&json!({
                "blueprint": {"code": "sx_document_line"},
                "relationship_filters": [{"field": "document", "selected_target_ids": [document["id"]]}],
                "page": {"size": 50},
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    suffixes_by_number(&body)
}

fn suffixes_by_number(body: &Value) -> HashMap<String, Value> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["table_values"]["number"][0]
                    .as_str()
                    .unwrap()
                    .to_owned(),
                item.get("suffix_values")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_incoming_table_reads_the_source_table_suffixes(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let mut catalog = Catalog::create(&client, &base_url).await;
    for (code, definition) in [
        ("sx_document", DOCUMENT),
        ("sx_document_line", DOCUMENT_LINE),
    ] {
        catalog
            .blueprints
            .insert(code, create_blueprint(&client, &base_url, definition).await);
    }
    let stock = Stock::create(&client, &base_url).await;
    let document = record(
        &client,
        &base_url,
        "sx_document",
        json!([scalar("number", "D-1")]),
    )
    .await;
    let other = record(
        &client,
        &base_url,
        "sx_document",
        json!([scalar("number", "D-2")]),
    )
    .await;
    let line = |number: &'static str, document: &Value, conversion: bool| {
        let mut values = vec![
            scalar("number", number),
            scalar("quantity", 2),
            scalar("base_quantity", 100),
            relationship("document", document),
            relationship("item", &stock.item),
        ];
        if conversion {
            values.push(relationship("conversion", &stock.conversion));
        }
        record(&client, &base_url, "sx_document_line", Value::Array(values))
    };
    line("L-1", &document, true).await;
    line("L-2", &document, false).await;
    line("L-3", &other, true).await;

    // The conversion's unit, falling back to the item's base unit; the
    // layout-only path of `base_quantity` is not read.
    let lines = incoming_lines(&client, &base_url, &document).await;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(
        lines["L-1"],
        json!({CONVERSION_PATH: "box", BASE_UNIT_PATH: "pcs"})
    );
    assert_eq!(lines["L-2"], json!({BASE_UNIT_PATH: "pcs"}));
    assert!(
        lines
            .values()
            .all(|values| values.get(ITEM_NAME_PATH).is_none())
    );

    // A reader who may not read the conversion falls through to the base unit.
    let (reader, membership) = add_workspace_user(&pool).await;
    for family in ["sx_document", "sx_document_line", "sx_item", "sx_unit"] {
        grant_role(
            &pool,
            membership,
            VIEWER_ROLE_ID,
            GrantScope::BlueprintFamily(catalog.family(family)),
        )
        .await;
    }
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .with_authorization_actor(AuthorizationActor {
            user_id: reader,
            token_id: None,
        });
    let blueprint = api::model::SearchBlueprint {
        code: "sx_document_line".to_owned(),
        version: None,
    };
    let relationship_filters: Vec<api::model::RelationshipFilter> = serde_json::from_value(
        json!([{"field": "document", "selected_target_ids": [document["id"]]}]),
    )
    .unwrap();
    let scope = repository
        .resolve_search_scope(api::repository::SearchScopeRequest {
            blueprint: &blueprint,
            query: None,
            filters: &[],
            relationship_filters: &relationship_filters,
            context_code: "default",
            actor: reader,
        })
        .await
        .unwrap();
    let page = repository
        .search_page(
            &scope,
            api::repository::SearchPageRequest {
                code: "sx_document_line",
                system_tags: &[],
                outdated: false,
                export_status: None,
                data_quality: None,
                sort: None,
                cursor: None,
                limit: 50,
                loaded_filter_matches: api::repository::MAX_LOADED_FILTER_MATCHES,
                include_total: false,
                include_previews: false,
            },
            &|_| {},
        )
        .await
        .unwrap();
    let hidden = suffixes_by_number(&serde_json::to_value(&page).unwrap());
    assert_eq!(hidden["L-1"], json!({BASE_UNIT_PATH: "pcs"}));

    // A row whose conversion changes reads the table-only path from the new
    // target before it saves.
    let line_blueprint = &catalog.blueprints["sx_document_line"]["blueprint"];
    let chosen = expect_success(
        client
            .post(format!("{base_url}/v1/records/default-values"))
            .json(&json!({
                "blueprint_id": line_blueprint["id"],
                "blueprint_version": line_blueprint["version"],
                "relationship": "conversion",
                "target_record_id": stock.conversion["id"],
            }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(chosen["suffix_values"], json!({CONVERSION_PATH: "box"}));

    server.abort();
}

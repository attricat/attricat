//! CSV imports with column mapping, and the CSV export that imports back.

use std::time::Duration;

use api::{
    record_import_worker::RecordImportTaskHandler,
    repository::AttricatRepository,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskOutcome},
};
use reqwest::header::{HeaderMap, HeaderValue};

use crate::support;
use support::*;

pub(crate) const CATEGORY: &str = r#"
format_version: 1
code: ci_category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - {field: code}
      - {field: title}
unique_keys:
  - code: code
    attributes: [code]
attributes:
  - code: code
    name: Code
    value_type: string
  - code: title
    name: Title
    value_type: string
"#;

pub(crate) const PRODUCT: &str = r#"
format_version: 1
code: ci_product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: sku}
      - {field: name}
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    name: SKU
    value_type: string
    context_editable: default
  - code: name
    name: Product name
    value_type: string
    value_schema: '{"type":"string","maxLength":40}'
  - code: price
    name: Price
    value_type: number
    context_editable: default
  - code: active
    name: Active
    value_type: boolean
    context_editable: default
  - code: released
    name: Released
    value_type: date
    context_editable: default
  - code: size
    name: Size
    value_type: string
    context_editable: default
    value_schema: '{"type":"string","enum":["s","l"],"x-attricat-enum-labels":{"s":"Small","l":"Large"}}'
  - code: notes
    name: Notes
    value_type: string
    context_editable: default
  - code: category
    name: Category
    value_type: relationship
    target_blueprint: ci_category
    cardinality: one
    context_editable: default
  - code: related
    name: Related categories
    value_type: relationship
    target_blueprint: ci_category
    cardinality: many
    context_editable: default
"#;

/// A client of the bootstrap owner in `workspace`.
pub(crate) fn owner_in(workspace: Uuid) -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-attricat-user-id",
        HeaderValue::from_static(BOOTSTRAP_OWNER_ID),
    );
    headers.insert(
        "x-attricat-workspace-id",
        workspace.to_string().parse().unwrap(),
    );
    Client::builder().default_headers(headers).build().unwrap()
}

/// A second, empty workspace owned by the bootstrap owner.
pub(crate) async fn empty_workspace(pool: &PgPool) -> Uuid {
    let workspace = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'csv-round-trip', 'Round trip', 'csv-round-trip.example')")
        .bind(workspace)
        .execute(pool)
        .await
        .unwrap();
    AttricatRepository::system(pool.clone())
        .initialize_workspace(workspace)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace)
        .bind(membership)
        .bind(OWNER_ROLE_ID)
        .execute(pool)
        .await
        .unwrap();
    workspace
}

async fn upload(
    client: &Client,
    base: &str,
    blueprint: &str,
    csv: impl Into<Vec<u8>>,
) -> reqwest::Response {
    client
        .post(format!("{base}/v1/record-imports"))
        .query(&[("blueprint", blueprint), ("file_name", "import.csv")])
        .body(csv.into())
        .send()
        .await
        .unwrap()
}

async fn uploaded(client: &Client, base: &str, blueprint: &str, csv: impl Into<Vec<u8>>) -> Value {
    expect_status(
        upload(client, base, blueprint, csv).await,
        StatusCode::CREATED,
    )
    .await
}

/// Runs every queued import task, as the worker would.
async fn run_import_tasks(pool: &PgPool) {
    let repository = AttricatRepository::system(pool.clone());
    let handler = RecordImportTaskHandler::new(repository.clone());
    for _ in 0..10 {
        let Some(task) = repository
            .claim_task_for_kinds(
                "record-import-test",
                Duration::from_secs(30),
                &[TaskKind::RecordImportV1],
            )
            .await
            .unwrap()
        else {
            return;
        };
        let outcome = handler.handle(task.clone()).await.unwrap();
        assert!(matches!(outcome, TaskOutcome::Complete));
        repository
            .complete_task(task.id, &task.lease_owner, task.lease_token)
            .await
            .unwrap();
    }
}

async fn import_state(client: &Client, base: &str, import: &Value) -> Value {
    get_json(
        client,
        format!(
            "{base}/v1/record-imports/{}",
            import["id"].as_str().unwrap()
        ),
    )
    .await
}

/// Previews `import` with `mapping`, then imports it, running both tasks.
async fn preview(
    client: &Client,
    pool: &PgPool,
    base: &str,
    import: &Value,
    mapping: Value,
) -> Value {
    let id = import["id"].as_str().unwrap();
    let started = expect_status(
        client
            .post(format!("{base}/v1/record-imports/{id}/preview"))
            .json(&json!({ "mapping": mapping }))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    assert_eq!(started["status"], "previewing");
    run_import_tasks(pool).await;
    import_state(client, base, import).await
}

async fn start(client: &Client, pool: &PgPool, base: &str, import: &Value) -> Value {
    let id = import["id"].as_str().unwrap();
    expect_status(
        client
            .post(format!("{base}/v1/record-imports/{id}/start"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    run_import_tasks(pool).await;
    import_state(client, base, import).await
}

/// Imports a whole file with its suggested mapping.
pub(crate) async fn import_file(
    client: &Client,
    pool: &PgPool,
    base: &str,
    blueprint: &str,
    csv: &str,
    update_key: Option<&str>,
) -> Value {
    let import = uploaded(client, base, blueprint, csv.to_owned()).await;
    let mut mapping = import["suggested_mapping"].clone();
    mapping["update_key"] = json!(update_key);
    let previewed = preview(client, pool, base, &import, mapping).await;
    assert_eq!(previewed["status"], "previewed", "{previewed}");
    let done = start(client, pool, base, &import).await;
    assert_eq!(done["status"], "completed", "{done}");
    done
}

pub(crate) async fn export(client: &Client, base: &str, blueprint: &str) -> String {
    let response = client
        .post(format!("{base}/v1/records/export"))
        .json(&json!({
            "blueprint": { "code": blueprint },
            "sort": { "field": "sku", "direction": "asc" },
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-type"],
        "text/csv; charset=utf-8"
    );
    response.text().await.unwrap()
}

pub(crate) async fn export_sorted_by(
    client: &Client,
    base: &str,
    blueprint: &str,
    field: &str,
) -> String {
    let response = client
        .post(format!("{base}/v1/records/export"))
        .json(&json!({
            "blueprint": { "code": blueprint },
            "sort": { "field": field, "direction": "asc" },
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.text().await.unwrap()
}

pub(crate) async fn category(client: &Client, base: &str, code: &str, title: &str) -> Value {
    create_record_with(
        client,
        base,
        "ci_category",
        json!([scalar("code", code), scalar("title", title)]),
    )
    .await
}

fn column_of(import: &Value, attribute: &str) -> Value {
    import["suggested_mapping"]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["attribute_code"] == attribute)
        .map(|column| column["column"].clone())
        .unwrap_or(Value::Null)
}

async fn sku_record(pool: &PgPool, sku: &str) -> Option<Uuid> {
    sqlx::query_scalar(
        "SELECT k.record_id FROM record_unique_key_values k JOIN records r ON r.id = k.record_id WHERE k.key_code = 'sku' AND r.deleted_at IS NULL AND lower(k.key_values->>0) = lower($1)",
    )
    .bind(sku)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_spreadsheet_file_previews_every_row_then_creates_and_updates_records(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    create_blueprint(&client, &base, PRODUCT).await;
    let shoes = category(&client, &base, "shoes", "Buty zimowe").await;
    category(&client, &base, "hats", "Czapki").await;
    let existing = create_record_with(
        &client,
        &base,
        "ci_product",
        json!([
            scalar("sku", "A-1"),
            scalar("name", "Old name"),
            scalar("price", 1)
        ]),
    )
    .await;

    // A Polish spreadsheet's CSV: BOM, semicolons, decimal commas, names in
    // the header, a quoted value with the separator and a line break.
    let csv = "\u{feff}SKU;Product name;Price;Active;Released;Size;Category;Unmapped\r\n\
               A-1;Nowa nazwa;\"12,50\";tak;2026-03-01;Large;shoes;x\r\n\
               B-2;\"Zażółć; gęślą\njaźń\";1 234,5;nie;01.02.2026;s;Czapki;y\r\n\
               \r\n\
               C-3;Bad price;dwanaście;tak;;;;\r\n\
               D-4;Lost;1;tak;;;nowhere;\r\n\
               B-2;Again;2;tak;;;;\r\n\
               E-5;Way too long a product name for the forty character limit;3;tak;;;;\r\n";
    let import = uploaded(&client, &base, "ci_product", csv).await;
    assert_eq!(import["status"], "uploaded");
    assert_eq!(import["separator"], ";");
    assert_eq!(import["row_count"], 6);
    assert_eq!(import["columns"][1]["header"], "Product name");
    // Columns map by attribute name; relationships match by key when the
    // target blueprint has one.
    for (attribute, column) in [
        ("sku", 0),
        ("name", 1),
        ("price", 2),
        ("active", 3),
        ("released", 4),
        ("size", 5),
        ("category", 6),
    ] {
        assert_eq!(column_of(&import, attribute), json!(column), "{attribute}");
    }
    let suggested = import["suggested_mapping"].clone();
    assert_eq!(
        suggested["columns"].as_array().unwrap().len(),
        7,
        "{suggested}"
    );
    assert_eq!(suggested["columns"][6]["relationship_match"], "key");

    // The categories column names one by code and one by title: match by label.
    let mut mapping = suggested.clone();
    mapping["columns"][6]["relationship_match"] = json!("label");
    mapping["update_key"] = json!("sku");
    let records_before = count(&pool, "SELECT count(*) FROM records").await;
    let previewed = preview(&client, &pool, &base, &import, mapping.clone()).await;
    assert_eq!(previewed["status"], "previewed", "{previewed}");
    assert_eq!(
        count(&pool, "SELECT count(*) FROM records").await,
        records_before,
        "a preview writes nothing"
    );
    // "shoes" is no category's title, so matching by label misses it too.
    let issues = previewed["issues"].as_array().unwrap();
    let codes: Vec<(i64, Option<i64>, &str)> = issues
        .iter()
        .map(|issue| {
            (
                issue["row"].as_i64().unwrap(),
                issue["column"].as_i64(),
                issue["code"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(
        codes.contains(&(2, Some(6), "csv_target_not_found")),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(5, Some(2), "csv_value_invalid")),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(6, Some(6), "csv_target_not_found")),
        "{codes:?}"
    );
    assert!(
        codes.contains(&(7, Some(0), "csv_duplicate_key")),
        "{codes:?}"
    );
    // The record path's own validation reports the schema violation on its column.
    assert!(
        issues
            .iter()
            .any(|issue| issue["row"] == 8 && issue["column"] == 1),
        "{issues:?}"
    );

    // Matched by key, both categories resolve and only bad rows remain.
    mapping["columns"][6]["relationship_match"] = json!("key");
    let csv_by_code = csv.replace(";Czapki;", ";hats;");
    let import = uploaded(&client, &base, "ci_product", csv_by_code).await;
    let previewed = preview(&client, &pool, &base, &import, mapping).await;
    assert_eq!(
        previewed["preview"],
        json!({ "create_count": 1, "update_count": 1, "invalid_count": 4 }),
        "{previewed}"
    );

    let done = start(&client, &pool, &base, &import).await;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["created_count"], 1);
    assert_eq!(done["updated_count"], 1);
    assert_eq!(done["failed_count"], 4);
    assert_eq!(done["processed_rows"], 6);

    // The existing record kept its id and took the row's values.
    assert_eq!(sku_record(&pool, "A-1").await, Some(record_uuid(&existing)));
    let updated = get_json(
        &client,
        format!("{base}/v1/records/{}", existing["id"].as_str().unwrap()),
    )
    .await;
    let value = |form: &Value, code: &str| {
        form["values"]
            .as_array()
            .unwrap()
            .iter()
            .find(|value| value["attribute_code"] == code)
            .map(|value| {
                if value["kind"] == "relationship" {
                    value["target_record_id"].clone()
                } else {
                    value["value"].clone()
                }
            })
            .unwrap_or(Value::Null)
    };
    assert_eq!(value(&updated, "name"), "Nowa nazwa");
    assert_eq!(value(&updated, "price"), json!(12.5));
    assert_eq!(value(&updated, "active"), true);
    assert_eq!(value(&updated, "released"), "2026-03-01");
    assert_eq!(value(&updated, "size"), "l");
    assert_eq!(value(&updated, "category"), shoes["id"]);

    let created = sku_record(&pool, "B-2").await.expect("row 3 creates B-2");
    let created = get_json(&client, format!("{base}/v1/records/{created}")).await;
    assert_eq!(value(&created, "name"), "Zażółć; gęślą\njaźń");
    assert_eq!(value(&created, "price"), json!(1234.5));
    assert_eq!(value(&created, "active"), false);
    assert_eq!(value(&created, "released"), "2026-02-01");
    assert!(sku_record(&pool, "C-3").await.is_none());

    // Writes go through the record path, audited as the uploader's import.
    assert!(
        count(
            &pool,
            "SELECT count(*) FROM audit_events WHERE action = 'attricat.record_import.apply'"
        )
        .await
            > 0
    );
    let listed = get_json(
        &client,
        format!("{base}/v1/record-imports?blueprint=ci_product"),
    )
    .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);
    // A finished import no longer keeps its file.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM record_imports WHERE status = 'completed' AND content IS NOT NULL"
        )
        .await,
        0
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn unreadable_files_are_refused_with_their_problem(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;

    // Windows-1250 "ż" is not UTF-8.
    let cp1250 = b"code,title\nx,\xbf\n".to_vec();
    for (csv, code) in [
        (cp1250, "csv_not_utf8"),
        (b"".to_vec(), "csv_empty"),
        (b"code,title\n\"x,y\n".to_vec(), "csv_malformed"),
        (b"code,title\nx,y,z\n".to_vec(), "csv_row_too_long"),
    ] {
        expect_error(
            upload(&client, &base, "ci_category", csv).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            code,
        )
        .await;
    }
    // Tabs separate too, and short rows and trailing empty fields are fine.
    let import = uploaded(
        &client,
        &base,
        "ci_category",
        "code\ttitle\na\n\"b\"\tB\t\n",
    )
    .await;
    assert_eq!(import["separator"], "\t");
    assert_eq!(import["row_count"], 2);
    expect_error(
        upload(&client, &base, "missing", "code\nx\n").await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    // A mapping naming an unknown attribute is refused before any work starts.
    expect_error(
        client
            .post(format!(
                "{base}/v1/record-imports/{}/preview",
                import["id"].as_str().unwrap()
            ))
            .json(&json!({ "mapping": { "columns": [{ "column": 0, "attribute_code": "nope" }] } }))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_input",
    )
    .await;
    // Importing needs a preview first.
    expect_error(
        client
            .post(format!(
                "{base}/v1/record-imports/{}/start",
                import["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "record_import_state_conflict",
    )
    .await;
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn imports_need_write_access_and_are_seen_only_by_their_uploader(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    let viewer = client_for(member_with_role(&pool, VIEWER_ROLE_ID).await);
    let editor = client_for(member_with_role(&pool, EDITOR_ROLE_ID).await);

    expect_status(
        upload(&viewer, &base, "ci_category", "code\nx\n").await,
        StatusCode::FORBIDDEN,
    )
    .await;
    // Reading may export, writing is needed to import.
    let exported = viewer
        .post(format!("{base}/v1/records/export"))
        .json(&json!({ "blueprint": { "code": "ci_category" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(exported.status(), StatusCode::OK);

    let import = uploaded(&editor, &base, "ci_category", "code,title\nx,X\n").await;
    let id = import["id"].as_str().unwrap();
    expect_error(
        client
            .get(format!("{base}/v1/record-imports/{id}"))
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let others = get_json(&client, format!("{base}/v1/record-imports")).await;
    assert_eq!(others["items"], json!([]));
    expect_error(
        client
            .post(format!("{base}/v1/record-imports/{id}/cancel"))
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let cancelled = expect_success(
        editor
            .post(format!("{base}/v1/record-imports/{id}/cancel"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(cancelled["status"], "cancelled");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_export_imports_back_into_an_empty_workspace_unchanged(pool: PgPool) {
    export_and_import_back(pool).await;
}

/// The same round trip with one database connection for the server, the
/// import tasks and the test: no step may hold a connection while it waits
/// for another, or concurrent requests can take the whole pool and each
/// wait for a connection that never comes.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn imports_and_exports_need_one_connection_at_a_time(pool: PgPool) {
    let single = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    export_and_import_back(single).await;
}

async fn export_and_import_back(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    expect_status(
        client
            .post(format!("{base}/contexts"))
            .json(&json!({ "code": "pl", "data": {} }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    create_blueprint(&client, &base, CATEGORY).await;
    create_blueprint(&client, &base, PRODUCT).await;
    let shoes = category(&client, &base, "shoes", "Buty").await;
    let hats = category(&client, &base, "hats", "Czapki, \"zimowe\"").await;
    let product = create_record_with(
        &client,
        &base,
        "ci_product",
        json!([
            scalar("sku", "A-1"),
            scalar("name", "Śnieżka; first"),
            scalar("price", 12.5),
            scalar("active", true),
            scalar("released", "2026-03-01"),
            scalar("size", "l"),
            scalar("notes", "=SUM(A1)\nsecond line"),
            relationship("category", &shoes),
            relationship("related", &shoes),
            relationship("related", &hats),
        ]),
    )
    .await;
    create_record_with(
        &client,
        &base,
        "ci_product",
        json!([
            scalar("sku", "B-2"),
            scalar("name", " padded "),
            scalar("price", 0.1)
        ]),
    )
    .await;
    // A value of its own in the Polish context.
    let contexts = get_json(&client, format!("{base}/contexts")).await;
    let polish = contexts
        .as_array()
        .unwrap()
        .iter()
        .find(|context| context["code"] == "pl")
        .unwrap()["id"]
        .clone();
    expect_success(
        client
            .post(format!("{base}/v1/records/batch"))
            .json(&json!({ "operations": [{
                "op": "update",
                "record_id": product["id"],
                "values": [{ "kind": "scalar", "attribute_code": "name", "context_id": polish, "value": "Polska nazwa" }],
            }] }))
            .send()
            .await
            .unwrap(),
    )
    .await;

    let categories = export_sorted_by(&client, &base, "ci_category", "code").await;
    let products = export(&client, &base, "ci_product").await;
    assert!(
        products.starts_with('\u{feff}'),
        "exports start with a BOM for spreadsheets"
    );
    assert!(products.contains("name@pl"), "{products}");
    assert!(
        products.contains("'=SUM(A1)"),
        "formulas are kept as text: {products}"
    );

    let other = empty_workspace(&pool).await;
    let owner = owner_in(other);
    expect_status(
        owner
            .post(format!("{base}/contexts"))
            .json(&json!({ "code": "pl", "data": {} }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    create_blueprint(&owner, &base, CATEGORY).await;
    create_blueprint(&owner, &base, PRODUCT).await;
    let imported = import_file(&owner, &pool, &base, "ci_category", &categories, None).await;
    assert_eq!(imported["created_count"], 2);
    let imported = import_file(&owner, &pool, &base, "ci_product", &products, None).await;
    assert_eq!(imported["created_count"], 2, "{imported}");
    assert_eq!(imported["issues"], json!([]));

    assert_eq!(
        export_sorted_by(&owner, &base, "ci_category", "code").await,
        categories
    );
    assert_eq!(export(&owner, &base, "ci_product").await, products);

    // Importing the same file again with its key changes nothing.
    let again = import_file(&owner, &pool, &base, "ci_product", &products, Some("sku")).await;
    assert_eq!(again["updated_count"], 2, "{again}");
    assert_eq!(again["created_count"], 0);
    assert_eq!(export(&owner, &base, "ci_product").await, products);
    assert!(
        products.contains("\"hats\nshoes\""),
        "a cell lists its targets by name, whatever their IDs: {products}"
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_export_uses_the_separator_asked_for(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    let response = client
        .post(format!("{base}/v1/records/export?separator=%3B"))
        .json(&json!({ "blueprint": { "code": "ci_category" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let text = response.text().await.unwrap();
    assert_eq!(text, "\u{feff}code;title\r\n");
    expect_error(
        client
            .post(format!("{base}/v1/records/export?separator=x"))
            .json(&json!({ "blueprint": { "code": "ci_category" } }))
            .send()
            .await
            .unwrap(),
        StatusCode::BAD_REQUEST,
        "bad_request",
    )
    .await;
}

/// A chunk's rows share one transaction and stage their audit, events and
/// usage until it commits: a row refused after its record was counted and
/// written must leave none of its own, and the rows after it must still
/// write theirs.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_refused_import_row_leaves_no_audit_events_or_usage(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    create_blueprint(&client, &base, PRODUCT).await;
    create_record_with(
        &client,
        &base,
        "ci_product",
        json!([scalar("sku", "A-1"), scalar("name", "Old name")]),
    )
    .await;
    // Room for exactly the two new rows: a refused row still counted would
    // refuse the last one.
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    repository
        .set_usage_limits(api::repository::UsageLimits {
            records: Some(3),
            file_bytes: None,
        })
        .await
        .unwrap();
    let created_events =
        "SELECT count(*) FROM domain_events WHERE event_type = 'record.created.v1'";
    let created_before = count(&pool, created_events).await;

    // Without an update key, the second row creates a second A-1, which its
    // unique key refuses only once its values are written.
    let done = import_file(
        &client,
        &pool,
        &base,
        "ci_product",
        "SKU;Product name\r\nB-2;Second\r\nA-1;Again\r\nC-3;Third\r\n",
        None,
    )
    .await;
    let rows: Vec<i64> = done["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| issue["row"].as_i64().unwrap())
        .collect();
    assert_eq!(rows, [3], "{done}");
    assert_eq!(done["created_count"], 2, "{done}");
    assert!(sku_record(&pool, "C-3").await.is_some());

    // One audit event and one change set per written row, none for the
    // refused one.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_events WHERE action = 'attricat.record_import.apply'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(DISTINCT c.record_id) FROM audit_event_changes c JOIN audit_events e ON e.id = c.audit_event_id WHERE e.action = 'attricat.record_import.apply'"
        )
        .await,
        2
    );
    assert_eq!(count(&pool, created_events).await - created_before, 2);
    assert_eq!(repository.workspace_usage().await.unwrap().records.used, 3);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn past_its_record_limit_an_import_updates_rows_but_creates_none(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    create_blueprint(&client, &base, PRODUCT).await;
    let existing = create_record_with(
        &client,
        &base,
        "ci_product",
        json!([scalar("sku", "A-1"), scalar("name", "Old name")]),
    )
    .await;
    AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .set_usage_limits(api::repository::UsageLimits {
            records: Some(1),
            file_bytes: None,
        })
        .await
        .unwrap();

    let done = import_file(
        &client,
        &pool,
        &base,
        "ci_product",
        "SKU;Product name\r\nA-1;New name\r\nB-2;Fresh\r\n",
        Some("sku"),
    )
    .await;
    let codes: Vec<(i64, &str)> = done["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| {
            (
                issue["row"].as_i64().unwrap(),
                issue["code"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(codes, [(3, "record_limit_reached")], "{done}");
    assert!(sku_record(&pool, "B-2").await.is_none());
    let updated = get_json(
        &client,
        format!("{base}/v1/records/{}", existing["id"].as_str().unwrap()),
    )
    .await;
    assert!(updated.to_string().contains("New name"), "{updated}");
    // Exporting is never refused.
    assert!(
        export(&client, &base, "ci_product")
            .await
            .contains("New name")
    );
}

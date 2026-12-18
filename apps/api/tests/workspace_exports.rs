//! Full workspace exports: what an archive holds, that it streams in bounded
//! parts and survives interruption, who may start and download one, that the
//! operator exports a suspended workspace, and that nothing of another
//! workspace gets in.

use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
    sync::Arc,
    time::Duration,
};

use api::{
    http::{AppState, OperatorToken},
    repository::{AttricatRepository, WorkspaceExportLimits},
    storage::FakeObjectStore,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskOutcome},
    workspace_export_worker::WorkspaceExportTaskHandler,
};
use chrono::Utc;
use reqwest::multipart::{Form, Part};

use crate::{
    record_imports::{
        CATEGORY, PRODUCT, category, empty_workspace, export, export_sorted_by, import_file,
        owner_in, targets_in_one_order,
    },
    support,
};
use support::*;

const OPERATOR_SECRET: &str = "operator-export-token-with-enough-bytes";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nexported contents";

const GALLERY: &str = r#"
format_version: 1
code: ex_gallery
name: Gallery
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    name: Title
    value_type: string
  - code: image
    name: Image
    value_type: file
    cardinality: one
    allowed_mime_groups: [image]
    allowed_extensions: [png]
    max_bytes: 1048576
"#;

fn with_operator_token(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

async fn start_server(pool: &PgPool, store: &Arc<FakeObjectStore>) -> String {
    let (base, _server) = start_configured_server_with_object_store(
        pool.clone(),
        true,
        store.clone(),
        with_operator_token,
    )
    .await;
    base
}

/// Small parts, so a test workspace spans several.
fn small_parts() -> WorkspaceExportLimits {
    WorkspaceExportLimits {
        part_bytes: api::storage::MIN_MULTIPART_PART_BYTES,
        ..WorkspaceExportLimits::default()
    }
}

/// Runs queued export tasks as the worker would, until none is left.
/// Returns how many runs it took.
async fn run_exports(
    pool: &PgPool,
    store: &Arc<FakeObjectStore>,
    limits: WorkspaceExportLimits,
) -> usize {
    let repository = AttricatRepository::system(pool.clone());
    let handler = WorkspaceExportTaskHandler::new(repository.clone(), store.clone(), limits);
    let mut runs = 0;
    while let Some(task) = repository
        .claim_task_for_kinds(
            "workspace-export-test",
            Duration::from_secs(60),
            &[TaskKind::WorkspaceExportV1],
        )
        .await
        .unwrap()
    {
        runs += 1;
        assert!(runs < 500, "the export never finished");
        match handler.handle(task.clone()).await {
            Ok(TaskOutcome::Complete) => repository
                .complete_task(task.id, &task.lease_owner, task.lease_token)
                .await
                .unwrap(),
            Ok(TaskOutcome::Reschedule { at }) => repository
                .reschedule_task_at(task.id, &task.lease_owner, task.lease_token, at)
                .await
                .unwrap(),
            Ok(other) => panic!("unexpected outcome {other:?}"),
            Err(error) => {
                repository
                    .retry_task_at(
                        task.id,
                        &task.lease_owner,
                        task.lease_token,
                        Utc::now(),
                        error.code,
                        &error.message,
                    )
                    .await
                    .unwrap();
                return runs;
            }
        };
    }
    runs
}

fn operator(method: reqwest::Method, url: String) -> reqwest::RequestBuilder {
    Client::new()
        .request(method, url)
        .bearer_auth(OPERATOR_SECRET)
}

/// Every entry of an archive by name.
fn entries(archive: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).expect("a valid ZIP archive");
    (0..zip.len())
        .map(|index| {
            let mut file = zip.by_index(index).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

fn json_lines(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn download(client: &Client, url: String) -> Vec<u8> {
    let response = client.get(url).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "application/zip");
    assert!(
        response.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"attricat-"),
    );
    response.bytes().await.unwrap().to_vec()
}

async fn upload_image(client: &Client, base: &str, record: &str, name: &str) -> Value {
    expect_success(
        client
            .post(format!(
                "{base}/records/{record}/file-attributes/image/uploads"
            ))
            .multipart(
                Form::new().part(
                    "file",
                    Part::bytes(PNG.to_vec())
                        .file_name(name.to_owned())
                        .mime_str("image/png")
                        .unwrap(),
                ),
            )
            .send()
            .await
            .unwrap(),
    )
    .await
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_archive_holds_the_workspace_and_its_csv_imports_back(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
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
    create_blueprint(&client, &base, GALLERY).await;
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
        json!([scalar("sku", "B-2"), scalar("price", 0.1)]),
    )
    .await;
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
    // A replaced value leaves history behind.
    expect_success(
        client
            .post(format!("{base}/v1/records/batch"))
            .json(&json!({ "operations": [{
                "op": "update",
                "record_id": product["id"],
                "values": [scalar("price", 13)],
            }] }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let product_id = product["id"].as_str().unwrap();
    expect_success(
        client
            .post(format!("{base}/v1/records/{product_id}/comments"))
            .json(&json!({ "body": "Check the **price**" }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let picture = create_record_with(
        &client,
        &base,
        "ex_gallery",
        json!([scalar("title", "Lamp")]),
    )
    .await;
    let uploaded = upload_image(
        &client,
        &base,
        picture["id"].as_str().unwrap(),
        "lamp: night.png",
    )
    .await;
    let file_id = uploaded["files"][0]["id"].as_str().unwrap().to_owned();

    let started = client
        .post(format!("{base}/workspace/exports"))
        .send()
        .await
        .unwrap();
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    let started: Value = started.json().await.unwrap();
    assert_eq!(started["status"], "queued");
    let export_id = started["id"].as_str().unwrap().to_owned();
    // Asking again while it runs returns the same export.
    let again = client
        .post(format!("{base}/workspace/exports"))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(
        again.json::<Value>().await.unwrap()["id"],
        export_id.as_str()
    );
    let early = client
        .get(format!("{base}/workspace/exports/{export_id}/download"))
        .send()
        .await
        .unwrap();
    let body = expect_error(early, StatusCode::CONFLICT, "workspace_export_not_ready").await;
    assert_eq!(body["error"]["details"]["status"], "queued");

    run_exports(&pool, &store, WorkspaceExportLimits::default()).await;
    let ready = get_json(&client, format!("{base}/workspace/exports/{export_id}")).await;
    assert_eq!(ready["status"], "ready", "{ready}");
    assert_eq!(ready["records_total"], 5);
    assert_eq!(ready["records_done"], 5);
    assert_eq!(ready["files_done"], 1);
    assert!(ready["expires_at"].is_string());
    let listed = get_json(&client, format!("{base}/workspace/exports")).await;
    assert_eq!(listed[0]["id"], export_id.as_str());

    let archive = download(
        &client,
        format!("{base}/workspace/exports/{export_id}/download"),
    )
    .await;
    assert_eq!(ready["byte_size"], archive.len());
    let entries = entries(&archive);
    let readme = String::from_utf8(entries["README.md"].clone()).unwrap();
    assert!(readme.contains(&export_id), "{readme}");
    assert!(!readme.contains("{{"), "{readme}");
    let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    assert_eq!(manifest["format"], "attricat-workspace-export");
    assert_eq!(manifest["format_version"], 1);
    assert_eq!(manifest["workspace"]["id"], BOOTSTRAP_WORKSPACE_ID);
    assert_eq!(manifest["counts"]["records"], 5);
    assert_eq!(manifest["counts"]["files"], 1);
    assert_eq!(manifest["counts"]["comments"], 1);
    assert_eq!(manifest["missing_file_count"], 0);
    assert_eq!(manifest["suspended_throughout"], false);

    let products = json_lines(&entries["records/ci_product.jsonl"]);
    assert_eq!(products.len(), 2);
    let first = products
        .iter()
        .find(|line| line["id"] == product["id"])
        .unwrap();
    assert_eq!(first["values"]["name"]["pl"], "Polska nazwa");
    assert_eq!(first["values"]["name"]["default"], "Śnieżka; first");
    assert_eq!(first["values"]["price"]["default"], "13");
    let related = first["values"]["related"]["default"].as_array().unwrap();
    assert_eq!(related.len(), 2);
    let pictures = json_lines(&entries["records/ex_gallery.jsonl"]);
    let image = &pictures[0]["values"]["image"]["default"][0];
    assert_eq!(image["id"], file_id.as_str());
    let path = image["path"].as_str().unwrap();
    assert_eq!(path, format!("files/{file_id}/lamp_ night.png"));
    assert_eq!(entries[path], PNG, "files are exported as uploaded");
    let files = json_lines(&entries["files.jsonl"]);
    assert_eq!(files[0]["path"], path);
    assert_eq!(files[0]["media_type"], "image/png");
    let comments = json_lines(&entries["records/comments.jsonl"]);
    assert_eq!(comments[0]["body"], "Check the **price**");
    let history = json_lines(&entries["history/values.jsonl"]);
    assert!(
        history
            .iter()
            .any(|line| line["attribute"] == "price" && line["value"] == "12.5"),
        "{history:?}"
    );
    let contexts = json_lines(&entries["workspace/contexts.jsonl"]);
    assert!(contexts.iter().any(|context| context["code"] == "pl"));
    let revisions = json_lines(&entries["blueprints/revisions.jsonl"]);
    for revision in &revisions {
        let path = revision["definition_path"].as_str().unwrap();
        assert!(entries.contains_key(path), "{path} is in the archive");
    }
    assert!(
        String::from_utf8_lossy(&entries["blueprints/ci_product/1.yaml"])
            .contains("code: ci_product")
    );
    let members = json_lines(&entries["workspace/members.jsonl"]);
    assert!(
        members
            .iter()
            .any(|member| member["user_id"] == BOOTSTRAP_OWNER_ID)
    );

    // The CSV files import into an empty workspace and give the same records.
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
    let categories =
        String::from_utf8(entries["csv/ci_category/ci_category-0001.csv"].clone()).unwrap();
    let product_csv =
        String::from_utf8(entries["csv/ci_product/ci_product-0001.csv"].clone()).unwrap();
    let imported = import_file(&owner, &pool, &base, "ci_category", &categories, None).await;
    assert_eq!(imported["created_count"], 2);
    let imported = import_file(&owner, &pool, &base, "ci_product", &product_csv, None).await;
    assert_eq!(imported["created_count"], 2, "{imported}");
    assert_eq!(imported["issues"], json!([]));
    assert_eq!(
        export_sorted_by(&owner, &base, "ci_category", "code").await,
        export_sorted_by(&client, &base, "ci_category", "code").await,
    );
    assert_eq!(
        targets_in_one_order(export(&owner, &base, "ci_product").await),
        targets_in_one_order(export(&client, &base, "ci_product").await),
    );

    // Starting and downloading are audited.
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE workspace_id = $1 AND action LIKE 'workspace.export.%' ORDER BY occurred_at",
    )
    .bind(bootstrap_workspace_id())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        actions,
        ["workspace.export.start", "workspace.export.download"]
    );
    // An export adds no records.
    let records: i64 = sqlx::query_scalar("SELECT count(*) FROM records WHERE workspace_id = $1")
        .bind(bootstrap_workspace_id())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(records, 5);
}

/// Bytes that do not compress, so the archive is as large as its files.
fn noise(seed: u64, len: usize) -> Vec<u8> {
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_large_export_streams_in_bounded_parts_and_resumes_after_failures(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
    let client = authenticated_client();
    create_blueprint(&client, &base, CATEGORY).await;
    create_blueprint(&client, &base, GALLERY).await;
    const RECORDS: usize = 1200;
    for chunk in 0..RECORDS / 50 {
        let operations: Vec<Value> = (0..50)
            .map(|index| {
                let number = chunk * 50 + index;
                json!({
                    "op": "create",
                    "blueprint": { "code": "ci_category" },
                    "values": [scalar("code", format!("c{number:05}")), scalar("title", hex::encode(noise(number as u64, 750)))],
                })
            })
            .collect();
        expect_success(
            client
                .post(format!("{base}/v1/records/batch"))
                .json(&json!({ "operations": operations }))
                .send()
                .await
                .unwrap(),
        )
        .await;
    }
    // One stored original larger than two parts.
    let picture = create_record_with(
        &client,
        &base,
        "ex_gallery",
        json!([scalar("title", "Big")]),
    )
    .await;
    let uploaded = upload_image(&client, &base, picture["id"].as_str().unwrap(), "big.png").await;
    let file_id: Uuid = uploaded["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let large = noise(0, 12 * 1024 * 1024 + 123);
    let key: String =
        sqlx::query_scalar("UPDATE files SET byte_size = $2 WHERE id = $1 RETURNING original_key")
            .bind(file_id)
            .bind(large.len() as i64)
            .fetch_one(&pool)
            .await
            .unwrap();
    use api::storage::{ObjectStore, StoredObject};
    store
        .put(
            &key,
            StoredObject {
                bytes: large.clone().into(),
                content_type: Some("image/png".to_owned()),
            },
        )
        .await
        .unwrap();

    let started = expect_status(
        client
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let export_id = started["id"].as_str().unwrap();
    let limits = WorkspaceExportLimits {
        run_slice: Duration::ZERO,
        ..small_parts()
    };
    // The store refuses the second part, so the second run fails after
    // writing into it; the retry rebuilds that part from the saved position.
    store.fail_parts_after(Some(1));
    let failing = run_exports(&pool, &store, limits).await;
    assert_eq!(failing, 2, "one run per part, then the failed one");
    let failed_once = get_json(&client, format!("{base}/workspace/exports/{export_id}")).await;
    assert_eq!(failed_once["status"], "running");
    assert!(
        failed_once["bytes_written"].as_u64().unwrap()
            >= api::storage::MIN_MULTIPART_PART_BYTES as u64
    );
    store.fail_parts_after(None);
    let runs = run_exports(&pool, &store, limits).await;
    // About 14 MiB in 5 MiB parts: three parts, each in a run of its own,
    // and the failed run.
    assert!(
        failing + runs >= 4,
        "every run stops after one part: {runs}"
    );

    let ready = get_json(&client, format!("{base}/workspace/exports/{export_id}")).await;
    assert_eq!(ready["status"], "ready", "{ready}");
    // A part is cut as soon as it holds the part size, so one never holds
    // much more than that plus one page or file chunk.
    assert!(
        store.largest_part() < 2 * api::storage::MIN_MULTIPART_PART_BYTES,
        "{}",
        store.largest_part()
    );
    assert_eq!(store.unfinished_upload_count().await, 0);
    let leftovers: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM workspace_export_parts) + (SELECT count(*) FROM workspace_export_entries)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leftovers, 0);

    let archive = download(
        &client,
        format!("{base}/workspace/exports/{export_id}/download"),
    )
    .await;
    assert!(archive.len() > large.len());
    let entries = entries(&archive);
    assert_eq!(entries[&format!("files/{file_id}/big.png")], large);
    let categories = json_lines(&entries["records/ci_category.jsonl"]);
    assert_eq!(categories.len(), RECORDS);
    let mut codes: Vec<&str> = categories
        .iter()
        .map(|line| line["values"]["code"]["default"].as_str().unwrap())
        .collect();
    codes.dedup();
    assert_eq!(codes.len(), RECORDS, "no record is written twice");

    // A broken download continues with a range.
    let tail = client
        .get(format!("{base}/workspace/exports/{export_id}/download"))
        .header("range", format!("bytes={}-", archive.len() - 10))
        .send()
        .await
        .unwrap();
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        tail.bytes().await.unwrap().as_ref(),
        &archive[archive.len() - 10..]
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn only_owners_start_and_download_exports(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
    let owner = authenticated_client();
    let started = expect_status(
        owner
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let export_id = started["id"].as_str().unwrap();
    run_exports(&pool, &store, WorkspaceExportLimits::default()).await;
    for role in [ADMIN_ROLE_ID, EDITOR_ROLE_ID, VIEWER_ROLE_ID] {
        let member = client_for(member_with_role(&pool, role).await);
        for request in [
            member.post(format!("{base}/workspace/exports")),
            member.get(format!("{base}/workspace/exports")),
            member.get(format!("{base}/workspace/exports/{export_id}")),
            member.get(format!("{base}/workspace/exports/{export_id}/download")),
        ] {
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
    }
    // A token holding the permission works without the owner role.
    let manager = client_for(
        member_with_role(
            &pool,
            create_role(&pool, "export_manager", &["workspace.manage"]).await,
        )
        .await,
    );
    download(
        &manager,
        format!("{base}/workspace/exports/{export_id}/download"),
    )
    .await;
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_operator_exports_a_suspended_workspace_that_members_cannot_reach(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
    let owner = authenticated_client();
    create_blueprint(&owner, &base, GALLERY).await;
    let picture = create_record_with(
        &owner,
        &base,
        "ex_gallery",
        json!([scalar("title", "Kept")]),
    )
    .await;
    upload_image(&owner, &base, picture["id"].as_str().unwrap(), "kept.png").await;
    let workspace = BOOTSTRAP_WORKSPACE_ID;
    // Limits the workspace is already past neither stop the export nor
    // count it.
    let limited = operator(
        reqwest::Method::PUT,
        format!("{base}/operator/workspaces/{workspace}/usage-limits"),
    )
    .json(&json!({ "record_limit": 0, "file_bytes_limit": 0 }))
    .send()
    .await
    .unwrap();
    assert!(limited.status().is_success(), "{}", limited.status());
    let usage_before = limited.json::<Value>().await.unwrap()["usage"].clone();
    let suspended = operator(
        reqwest::Method::POST,
        format!("{base}/operator/workspaces/{workspace}/suspend"),
    )
    .send()
    .await
    .unwrap();
    assert!(suspended.status().is_success(), "{}", suspended.status());

    for request in [
        owner.post(format!("{base}/workspace/exports")),
        owner.get(format!("{base}/workspace/exports")),
    ] {
        expect_error(
            request.send().await.unwrap(),
            StatusCode::FORBIDDEN,
            "workspace_suspended",
        )
        .await;
    }
    let unauthorized = Client::new()
        .post(format!("{base}/operator/workspaces/{workspace}/exports"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let started = operator(
        reqwest::Method::POST,
        format!("{base}/operator/workspaces/{workspace}/exports"),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(started.status(), StatusCode::ACCEPTED);
    let started: Value = started.json().await.unwrap();
    assert_eq!(started["requested_by"], "operator");
    let export_id = started["id"].as_str().unwrap();
    // Other work of the suspended workspace still waits.
    let repository = AttricatRepository::system(pool.clone());
    assert!(
        repository
            .claim_task_for_kinds(
                "suspended-test",
                Duration::from_secs(30),
                &[TaskKind::RecordImportV1]
            )
            .await
            .unwrap()
            .is_none()
    );
    run_exports(&pool, &store, WorkspaceExportLimits::default()).await;
    let ready: Value = operator(
        reqwest::Method::GET,
        format!("{base}/operator/workspaces/{workspace}/exports/{export_id}"),
    )
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(ready["status"], "ready", "{ready}");
    let listed: Value = operator(
        reqwest::Method::GET,
        format!("{base}/operator/workspaces/{workspace}/exports"),
    )
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    assert_eq!(listed[0]["id"], export_id);
    let archive = operator(
        reqwest::Method::GET,
        format!("{base}/operator/workspaces/{workspace}/exports/{export_id}/download"),
    )
    .send()
    .await
    .unwrap();
    assert_eq!(archive.status(), StatusCode::OK);
    let entries = entries(&archive.bytes().await.unwrap());
    let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    assert_eq!(manifest["suspended_throughout"], true);
    assert!(entries.keys().any(|name| name.ends_with("/kept.png")));
    let usage_after: Value = operator(
        reqwest::Method::GET,
        format!("{base}/operator/workspaces/{workspace}"),
    )
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
    for meter in ["records", "files"] {
        assert_eq!(
            usage_after["usage"][meter]["used"], usage_before[meter]["used"],
            "{meter}"
        );
    }
    // Members still cannot download it.
    expect_error(
        owner
            .get(format!("{base}/workspace/exports/{export_id}/download"))
            .send()
            .await
            .unwrap(),
        StatusCode::FORBIDDEN,
        "workspace_suspended",
    )
    .await;
    let audited: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events WHERE workspace_id = $1 AND action = 'workspace.export.download'",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited["actor"], "operator", "{audited}");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_archive_holds_nothing_of_another_workspace(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
    let owner = authenticated_client();
    create_blueprint(&owner, &base, GALLERY).await;
    let own = create_record_with(
        &owner,
        &base,
        "ex_gallery",
        json!([scalar("title", "own-marker")]),
    )
    .await;
    upload_image(&owner, &base, own["id"].as_str().unwrap(), "own.png").await;

    // The other workspace has the same blueprint, a record, a file, a
    // comment, a context and an export of its own.
    let other = empty_workspace(&pool).await;
    let neighbour = owner_in(other);
    expect_status(
        neighbour
            .post(format!("{base}/contexts"))
            .json(&json!({ "code": "foreign_context", "data": {} }))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    create_blueprint(&neighbour, &base, GALLERY).await;
    let foreign = create_record_with(
        &neighbour,
        &base,
        "ex_gallery",
        json!([scalar("title", "foreign-marker")]),
    )
    .await;
    let foreign_id = foreign["id"].as_str().unwrap();
    let foreign_file = upload_image(&neighbour, &base, foreign_id, "foreign.png").await;
    expect_success(
        neighbour
            .post(format!("{base}/v1/records/{foreign_id}/comments"))
            .json(&json!({ "body": "foreign-comment" }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let foreign_export = expect_status(
        neighbour
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let own_export = expect_status(
        owner
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    run_exports(&pool, &store, WorkspaceExportLimits::default()).await;

    // Neither workspace sees the other's export.
    let foreign_id_path = foreign_export["id"].as_str().unwrap();
    expect_error(
        owner
            .get(format!(
                "{base}/workspace/exports/{foreign_id_path}/download"
            ))
            .send()
            .await
            .unwrap(),
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let listed = get_json(&owner, format!("{base}/workspace/exports")).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);

    let archive = download(
        &owner,
        format!(
            "{base}/workspace/exports/{}/download",
            own_export["id"].as_str().unwrap()
        ),
    )
    .await;
    let entries = entries(&archive);
    let foreign_file_id = foreign_file["files"][0]["id"].as_str().unwrap();
    let other_id = other.to_string();
    for (name, bytes) in &entries {
        let text = String::from_utf8_lossy(bytes);
        for marker in [
            foreign_id,
            foreign_file_id,
            other_id.as_str(),
            "foreign-marker",
            "foreign-comment",
            "foreign_context",
            "foreign.png",
        ] {
            assert!(
                !name.contains(marker) && !text.contains(marker),
                "{name} holds {marker}"
            );
        }
    }
    assert!(
        entries
            .values()
            .any(|bytes| String::from_utf8_lossy(bytes).contains("own-marker"))
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn archives_are_deleted_when_their_retention_ends(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let base = start_server(&pool, &store).await;
    let owner = authenticated_client();
    let started = expect_status(
        owner
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
    let export_id: Uuid = started["id"].as_str().unwrap().parse().unwrap();
    run_exports(&pool, &store, WorkspaceExportLimits::default()).await;
    let key = format!("workspace-exports/{BOOTSTRAP_WORKSPACE_ID}/{export_id}.zip");
    assert!(store.keys().await.contains(&key));

    let repository = AttricatRepository::system(pool.clone());
    api::maintenance::expire_workspace_exports(&repository, store.as_ref()).await;
    assert!(store.keys().await.contains(&key), "a fresh archive stays");
    sqlx::query(
        "UPDATE workspace_exports SET expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(export_id)
    .execute(&pool)
    .await
    .unwrap();
    // Past its expiry it is no longer served, even before the sweep.
    let body = expect_error(
        owner
            .get(format!("{base}/workspace/exports/{export_id}/download"))
            .send()
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "workspace_export_not_ready",
    )
    .await;
    assert_eq!(body["error"]["details"]["status"], "expired");
    api::maintenance::expire_workspace_exports(&repository, store.as_ref()).await;
    assert!(!store.keys().await.contains(&key));
    let expired = get_json(&owner, format!("{base}/workspace/exports/{export_id}")).await;
    assert_eq!(expired["status"], "expired");
    // A new export can start once the last one finished.
    expect_status(
        owner
            .post(format!("{base}/workspace/exports"))
            .send()
            .await
            .unwrap(),
        StatusCode::ACCEPTED,
    )
    .await;
}

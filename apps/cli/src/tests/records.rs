//! Record, file, reusable attribute, publication, search and migration commands.

use super::*;

#[tokio::test]
async fn migrate_bulk_classifies_needs_input_without_submitting_a_migration() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let migrations = Arc::new(AtomicUsize::new(0));
    let server = tokio::spawn({
        let migrations = migrations.clone();
        async move {
            let app = axum::Router::new()
                .route(
                    "/v1/records/search",
                    axum::routing::post(|| async {
                        axum::Json(json!({
                            "items": [{ "id": "00000000-0000-0000-0000-000000000001" }],
                            "next_cursor": null,
                        }))
                    }),
                )
                .route(
                    "/v1/records/{record_id}/blueprint-migration/preview",
                    axum::routing::post(|| async {
                        axum::Json(
                            json!({ "status": "needs_input", "issues": [{ "code": "required" }] }),
                        )
                    }),
                )
                .route(
                    "/v1/records/{record_id}/blueprint-migration",
                    axum::routing::post(move || {
                        let migrations = migrations.clone();
                        async move {
                            migrations.fetch_add(1, Ordering::SeqCst);
                            axum::Json(json!({ "status": "migrated" }))
                        }
                    }),
                );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let client = Client::builder().build().unwrap();
    let api = Api::new(client, Url::parse(&format!("http://{address}")).unwrap());
    let error = migrate_records(&api, "product", 1, 25, false)
        .await
        .unwrap_err();
    assert_eq!(error.exit_code(), 6);
    assert_eq!(
        serde_json::from_str::<Value>(error.output().unwrap()).unwrap()["needs_input"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(migrations.load(Ordering::SeqCst), 0);
    // A dry run reports the same record as an answer, not a failure.
    let body = migrate_records(&api, "product", 1, 25, true).await.unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["needs_input"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    server.abort();
}

#[tokio::test]
async fn migrate_bulk_rejects_a_repeated_next_cursor() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let server = tokio::spawn({
        let requests = requests.clone();
        async move {
            let app = axum::Router::new().route(
                "/v1/records/search",
                axum::routing::post(move || {
                    let requests = requests.clone();
                    async move {
                        requests.fetch_add(1, Ordering::SeqCst);
                        axum::Json(json!({ "items": [], "next_cursor": "repeated" }))
                    }
                }),
            );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let result = migrate_records(
        &Api::new(
            Client::new(),
            Url::parse(&format!("http://{address}")).unwrap(),
        ),
        "product",
        1,
        25,
        false,
    )
    .await;
    assert!(matches!(result, Err(CliError::InvalidResponse)));
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn migrate_bulk_rejects_a_malformed_next_cursor() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/v1/records/search",
            axum::routing::post(|| async {
                axum::Json(json!({ "items": [], "next_cursor": true }))
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let client = Client::new();
    let result = migrate_records(
        &Api::new(client, Url::parse(&format!("http://{address}")).unwrap()),
        "product",
        1,
        25,
        false,
    )
    .await;
    assert!(matches!(result, Err(CliError::InvalidResponse)));
    server.abort();
}

#[tokio::test]
async fn record_status_comment_and_history_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let comment = "00000000-0000-4000-8000-000000000002";
    assert_eq!(
        echo(&[
            "record",
            "transition",
            id,
            "--attribute",
            "status",
            "--to",
            "approved"
        ])
        .await,
        json!({
            "method": "PUT",
            "path": format!("/v1/records/{id}"),
            "query": null,
            "body": {
                "expected_updated_at": null,
                "values": [{
                    "kind": "scalar",
                    "attribute_code": "status",
                    "context_id": null,
                    "value": "approved",
                }],
            },
        })
    );
    let unlock = echo(&[
        "record",
        "unlock",
        id,
        "--attribute",
        "status",
        "--to",
        "draft",
        "--expected-updated-at",
        "2026-10-01T00:00:00Z",
    ])
    .await;
    assert_eq!(unlock["path"], format!("/v1/records/{id}/status-unlock"));
    assert_eq!(
        unlock["body"]["expected_updated_at"],
        "2026-10-01T00:00:00Z"
    );
    let restore = echo(&[
        "record",
        "restore-value",
        id,
        comment,
        "--expected-updated-at",
        "2026-10-01T00:00:00Z",
    ])
    .await;
    assert_eq!(
        restore["query"],
        "expected_updated_at=2026-10-01T00%3A00%3A00Z"
    );
    let history = echo(&[
        "record",
        "value-history",
        id,
        "--limit",
        "10",
        "--offset",
        "20",
    ])
    .await;
    assert_eq!(history["query"], "limit=10&offset=20");
    let movements = echo(&["record", "movements", id, "--after", "4", "--limit", "50"]).await;
    assert_eq!(movements["path"], format!("/v1/records/{id}/movements"));
    assert_eq!(movements["query"], "after=4&limit=50");
    let edit = echo(&[
        "record",
        "comment",
        "edit",
        id,
        comment,
        "--body",
        "Fixed",
        "--revision",
        "2",
    ])
    .await;
    assert_eq!(edit["method"], "PATCH");
    assert_eq!(edit["path"], format!("/v1/records/{id}/comments/{comment}"));
    assert_eq!(edit["body"], json!({ "body": "Fixed", "revision": 2 }));
    let labels = echo(&[
        "record",
        "labels",
        "--record-id",
        id,
        "--record-id",
        comment,
    ])
    .await;
    assert_eq!(labels["body"], json!({ "record_ids": [id, comment] }));
    assert!(Cli::try_parse_from(["acli", "record", "labels"]).is_err());
    assert!(
        Cli::try_parse_from(["acli", "record", "approvals", id, "--before-time", "x"]).is_err()
    );
}

#[tokio::test]
async fn file_reference_and_hold_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let file = "00000000-0000-4000-8000-000000000002";
    let references = echo(&[
        "file",
        "set-references",
        id,
        "photos",
        "--file-id",
        file,
        "--expected-file-id",
        id,
    ])
    .await;
    assert_eq!(references["method"], "PUT");
    assert_eq!(
        references["path"],
        format!("/records/{id}/file-attributes/photos/references")
    );
    assert_eq!(
        references["body"],
        json!({ "context_id": null, "expected_file_ids": [id], "file_ids": [file] })
    );
    let cleared = echo(&["file", "set-references", id, "photos"]).await;
    assert_eq!(cleared["body"]["file_ids"], json!([]));
    let hold = echo(&[
        "file",
        "retention-hold",
        "create",
        file,
        "--days",
        "30",
        "--reason",
        "Legal review",
    ])
    .await;
    assert_eq!(hold["path"], format!("/files/{file}/retention-holds"));
    assert_eq!(
        hold["body"],
        json!({ "days": 30, "reason": "Legal review" })
    );
    let release = echo(&["file", "retention-hold", "release", file, id]).await;
    assert_eq!(
        release["path"],
        format!("/files/{file}/retention-holds/{id}/release")
    );
}

#[tokio::test]
async fn reusable_attribute_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "code: gtin").unwrap();
    let path = file.path().to_str().unwrap();
    let validate = echo(&[
        "reusable-attribute",
        "validate",
        "--definition-id",
        id,
        "--file",
        path,
    ])
    .await;
    assert_eq!(
        validate["path"],
        format!("/reusable-attributes/{id}/versions/validate")
    );
    assert_eq!(validate["body"], json!({ "definition": "code: gtin" }));
    let apply = echo(&["reusable-attribute", "apply", id, "--revision-id", id]).await;
    assert_eq!(
        apply["path"],
        format!("/v1/records/{id}/reusable-attributes")
    );
    assert_eq!(
        apply["body"],
        json!({ "reusable_attribute_revision_id": id })
    );
    let group = echo(&[
        "reusable-attribute",
        "group",
        "create",
        "--code",
        "ids",
        "--name",
        "IDs",
        "--attribute",
        "acme:weight",
    ])
    .await;
    assert_eq!(
        group["body"],
        json!({ "code": "ids", "name": "IDs", "position": 0, "reusable_attribute_codes": ["acme:weight"] })
    );
    let renamed = echo(&[
        "reusable-attribute",
        "group",
        "update",
        id,
        "--name",
        "Renamed",
    ])
    .await;
    assert_eq!(renamed["method"], "PATCH");
    assert_eq!(renamed["body"], json!({ "name": "Renamed" }));
    let members = echo(&[
        "reusable-attribute",
        "group",
        "update",
        id,
        "--attribute",
        "acme:height",
    ])
    .await;
    assert_eq!(
        members["body"],
        json!({ "reusable_attribute_codes": ["acme:height"] })
    );
    let deleted = echo(&["reusable-attribute", "group", "delete", id]).await;
    assert_eq!(deleted["method"], "DELETE");
}

#[tokio::test]
async fn record_create_attaches_staged_files() {
    let id = "00000000-0000-4000-8000-000000000001";
    let files = format!(r#"[{{"attribute_code":"manual","file_ids":["{id}"]}}]"#);
    let created = echo(&[
        "record",
        "create",
        "--blueprint",
        "product",
        "--files",
        &files,
    ])
    .await;
    assert_eq!(created["path"], "/v1/records");
    assert_eq!(
        created["body"],
        json!({
            "blueprint": { "code": "product", "version": null },
            "values": [],
            "files": [{ "attribute_code": "manual", "file_ids": [id] }],
        })
    );
}

#[tokio::test]
async fn publication_channel_set_sends_only_given_requirements() {
    let id = "00000000-0000-4000-8000-000000000001";
    let path = format!("/publication-channels/{id}");
    let set = |extra: &[&'static str]| {
        let mut args = vec![
            "workspace",
            "publication-channel",
            "set",
            id,
            "--enabled",
            "true",
        ];
        args.extend_from_slice(extra);
        args
    };
    let kept = echo(&set(&[])).await;
    assert_eq!(kept["method"], "PUT");
    assert_eq!(kept["path"], path);
    assert_eq!(
        kept["body"],
        json!({ "enabled": true, "required_rule_codes": null, "require_valid_record": null })
    );
    let changed = echo(&set(&[
        "--required-rule-code",
        "has_gtin",
        "--required-rule-code",
        "has_image",
        "--require-valid-record",
        "false",
    ]))
    .await;
    assert_eq!(
        changed["body"],
        json!({
            "enabled": true,
            "required_rule_codes": ["has_gtin", "has_image"],
            "require_valid_record": false,
        })
    );
    let cleared = echo(&set(&["--clear-required-rule-codes"])).await;
    assert_eq!(cleared["body"]["required_rule_codes"], json!([]));
}

#[tokio::test]
async fn record_search_sends_every_filter_and_option() {
    let id = "00000000-0000-4000-8000-000000000001";
    let relationship_filters =
        format!(r#"[{{"field":"model.brand","selected_target_ids":["{id}"]}}]"#);
    let search = echo(&[
        "record",
        "search",
        "--blueprint",
        "product",
        "--relationship-filters",
        &relationship_filters,
        "--export-extension-id",
        "acme.pim",
        "--export-status",
        "rejected",
        "--data-quality",
        "open",
        "--context-code",
        "eu",
        "--omit-blueprint",
        "--omit-previews",
        "--sort-field",
        "publication_status",
        "--sort-context-code",
        "web",
    ])
    .await;
    assert_eq!(search["path"], "/v1/records/search");
    let body = &search["body"];
    assert_eq!(
        body["relationship_filters"],
        json!([{ "field": "model.brand", "selected_target_ids": [id] }])
    );
    assert_eq!(
        body["export_status"],
        json!({ "extension_id": "acme.pim", "connection": null, "status": "rejected" })
    );
    assert_eq!(body["data_quality"], "open");
    assert_eq!(body["context_code"], "eu");
    assert_eq!(body["include_blueprint"], false);
    assert_eq!(body["include_previews"], false);
    assert_eq!(
        body["sort"],
        json!({ "field": "publication_status", "direction": "asc", "context_code": "web" })
    );
    let plain = echo(&["record", "search", "--blueprint", "product"]).await;
    assert_eq!(plain["body"]["include_blueprint"], true);
    assert_eq!(plain["body"]["include_previews"], true);
    assert!(plain["body"].get("export_status").is_none());
    for args in [
        ["--export-status", "synced"],
        ["--export-extension-id", "acme.pim"],
        ["--sort-context-code", "web"],
    ] {
        let mut command = vec!["acli", "record", "search", "--blueprint", "product"];
        command.extend(args);
        assert!(Cli::try_parse_from(command).is_err());
    }
}

#[tokio::test]
async fn value_append_sends_expected_updated_at() {
    let id = "00000000-0000-4000-8000-000000000001";
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("values.yaml");
    fs::write(
        &file,
        "values:\n  - kind: scalar\n    attribute_code: name\n    value: Linen shirt\n",
    )
    .unwrap();
    let file = file.to_str().unwrap();
    let appended = echo(&[
        "value",
        "append",
        id,
        "--file",
        file,
        "--expected-updated-at",
        "2026-10-29T10:00:00Z",
    ])
    .await;
    assert_eq!(appended["path"], format!("/records/{id}/values"));
    assert_eq!(
        appended["body"]["expected_updated_at"],
        "2026-10-29T10:00:00Z"
    );
    assert_eq!(appended["body"]["values"][0]["attribute_code"], "name");
    let unchecked = echo(&["value", "append", id, "--file", file]).await;
    assert!(unchecked["body"].get("expected_updated_at").is_none());
}

#[tokio::test]
async fn extension_runtime_scopes_to_a_blueprint_version() {
    let id = "00000000-0000-4000-8000-000000000001";
    let all = echo(&["extension", "runtime"]).await;
    assert_eq!(all["path"], "/extensions/runtime");
    assert_eq!(all["query"], Value::Null);
    let scoped = echo(&[
        "extension",
        "runtime",
        "--blueprint-id",
        id,
        "--blueprint-version",
        "3",
    ])
    .await;
    assert_eq!(
        scoped["query"],
        format!("blueprint_id={id}&blueprint_version=3")
    );
    for args in [
        vec!["acli", "extension", "runtime", "--blueprint-id", id],
        vec!["acli", "extension", "runtime", "--blueprint-version", "3"],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
}

#[tokio::test]
async fn operation_input_may_be_any_json_value() {
    for command in ["operation", "schedule"] {
        let mut args = vec![
            "extension",
            command,
            "start",
            "example",
            "--operation-id",
            "export",
            "--input",
            r#"["sku-1","sku-2"]"#,
        ];
        if command == "operation" {
            args.extend(["--idempotency-key", "once"]);
        } else {
            args[2] = "create";
            args.extend(["--interval-seconds", "3600"]);
        }
        let request = echo(&args).await;
        assert_eq!(request["body"]["input"], json!(["sku-1", "sku-2"]));
    }
}

#[tokio::test]
async fn record_facet_commands_build_requests() {
    let fields = echo(&[
        "reusable-attribute",
        "filter-fields",
        "--blueprint",
        "product",
    ])
    .await;
    assert_eq!(fields["path"], "/v1/records/reusable-attributes");
    assert_eq!(fields["query"], "blueprint=product");
    let tags = echo(&[
        "record",
        "system-tags",
        "--blueprint",
        "product",
        "--prefix",
        "eu",
        "--limit",
        "10",
    ])
    .await;
    assert_eq!(tags["path"], "/v1/records/facets/system-tags");
    assert_eq!(
        tags["body"],
        json!({
            "blueprint": { "code": "product", "version": null },
            "prefix": "eu",
            "limit": 10,
        })
    );
}

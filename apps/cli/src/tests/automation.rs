//! Rule, extension run, operation, schedule, webhook and connector commands.

use super::*;

#[test]
fn json_or_file_inputs_and_generated_help_cover_new_commands() {
    assert_eq!(
        json_array_input("[\"one\"]", "--filters").unwrap(),
        json!(["one"])
    );
    assert!(json_array_input("{\"field\":\"title\"}", "--filters").is_err());
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "{\"operation\":\"get\",\"key\":\"sync\"}").unwrap();
    assert_eq!(
        json_input(file.path().to_str().unwrap(), "--body").unwrap()["operation"],
        "get"
    );
    let help = Cli::try_parse_from(["acli", "--help"]);
    assert!(matches!(
        help,
        Err(error) if error.kind() == clap::error::ErrorKind::DisplayHelp
    ));
    assert!(Cli::try_parse_from(["acli", "workflow", "validate", "--stdin"]).is_ok());
    assert!(
        Cli::try_parse_from(["acli", "solution-pack", "inspect", "--file", "pack.tar.zst"]).is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "solution-pack", "inspect"]).is_err());
    assert!(Cli::try_parse_from(["acli", "--no-env", "health"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "file",
            "download-original",
            "00000000-0000-0000-0000-000000000001",
            "--output",
            "x.bin"
        ])
        .is_ok()
    );
}

#[test]
fn rule_commands_require_definition_metadata_and_sources() {
    let id = "00000000-0000-4000-8000-000000000001";
    assert!(
        Cli::try_parse_from(["acli", "rule", "validate", "--blueprint-id", id, "--stdin"]).is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "rule",
            "create",
            "--blueprint-id",
            id,
            "--file",
            "rule.yaml"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "rule", "update", id, "--file", "rule.yaml"]).is_ok());
    assert!(Cli::try_parse_from(["acli", "rule", "revisions", id]).is_ok());
    // Only a dry run checks an unsaved definition.
    assert!(
        Cli::try_parse_from([
            "acli",
            "rule",
            "run-now",
            id,
            "--idempotency-key",
            "check",
            "--definition-file",
            "rule.yaml"
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["acli", "rule", "validate", "--stdin"]).is_err());
    assert!(Cli::try_parse_from(["acli", "blueprint", "validate", "--file", "b.yaml"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "blueprint",
            "validate",
            "--blueprint-id",
            id,
            "--stdin"
        ])
        .is_ok()
    );
    assert!(
        read_source(SourceInput {
            file: None,
            stdin: false
        })
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "rule",
            "run-now",
            id,
            "--idempotency-key",
            "check",
            "--dry-run"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from(["acli", "rule", "enable", id, "--accept-existing-violations"]).is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "data-health", "background-processing"]).is_ok());
}

#[test]
fn rule_run_now_reads_one_unsaved_definition_for_a_dry_run() {
    let id = "00000000-0000-4000-8000-000000000001";
    let run_now = |extra: &[&'static str]| {
        let mut args = vec!["acli", "rule", "run-now", id, "--idempotency-key", "check"];
        args.extend_from_slice(extra);
        Cli::try_parse_from(args)
    };
    assert!(run_now(&["--dry-run", "--definition-stdin"]).is_ok());
    assert!(run_now(&["--definition-stdin"]).is_err());
    assert!(
        run_now(&[
            "--dry-run",
            "--definition-stdin",
            "--definition-file",
            "rule.yaml"
        ])
        .is_err()
    );
}

#[tokio::test]
async fn rule_routes_forward_definition_and_run_options() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/rules/validate",
            axum::routing::post(
                |axum::Json(body): axum::Json<Value>| async move { axum::Json(body) },
            ),
        )
        .route(
            "/rules/{rule_id}/run-now",
            axum::routing::post(
                |axum::Json(body): axum::Json<Value>| async move { axum::Json(body) },
            ),
        )
        .route(
            "/rules/{rule_id}/enable",
            axum::routing::post(
                |axum::Json(body): axum::Json<Value>| async move { axum::Json(body) },
            ),
        )
        .route(
            "/rule-findings",
            axum::routing::get(|uri: axum::http::Uri| async move {
                axum::Json(json!({"query":uri.query()}))
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    let id = Uuid::from_u128(1);
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "format_version: 1\n").unwrap();
    let result = rule_command(
        &api,
        RuleCommand::Validate {
            blueprint_id: id,
            context_id: None,
            source: SourceInput {
                file: Some(file.path().to_owned()),
                stdin: false,
            },
        },
    )
    .await
    .unwrap();
    let body: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(
        body,
        json!({"blueprint_id":id,"context_id":null,"definition":"format_version: 1\n"})
    );
    let result = rule_command(
        &api,
        RuleCommand::RunNow {
            rule_id: id,
            idempotency_key: "check".into(),
            record_id: Some(id),
            dry_run: true,
            definition_file: Some(file.path().to_owned()),
            definition_stdin: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&result).unwrap(),
        json!({"idempotency_key":"check","record_id":id,"dry_run":true,"definition":"format_version: 1\n"})
    );
    let result = rule_command(
        &api,
        RuleCommand::Enable {
            rule_id: id,
            accept_existing_violations: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&result).unwrap(),
        json!({"accept_existing_violations":true})
    );
    let result = rule_command(
        &api,
        RuleCommand::Findings {
            record_id: Some(id),
            rule_id: None,
            blueprint_id: None,
            context_id: None,
            severity: None,
            state: None,
            unresolved: false,
            page: PageArgs::default(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&result).unwrap()["query"],
        format!("record_id={id}")
    );
    server.abort();
}

#[test]
fn extension_run_and_annotation_commands_validate_arguments() {
    let id = "00000000-0000-4000-8000-000000000001";
    for args in [
        vec![
            "acli",
            "extension",
            "run",
            "list",
            "--extension-id",
            "acme.docs",
        ],
        vec!["acli", "extension", "run", "get", id],
        vec!["acli", "extension", "run", "cancel", id],
        vec![
            "acli",
            "extension",
            "run",
            "download",
            id,
            id,
            "--output",
            "out.pdf",
        ],
        vec!["acli", "extension", "annotations", "adopt", "acme.docs"],
        vec![
            "acli",
            "extension",
            "annotations",
            "repair",
            "acme.docs",
            id,
            "--patch",
            "{}",
        ],
    ] {
        assert!(Cli::try_parse_from(args.clone()).is_ok(), "{args:?}");
    }
    assert!(Cli::try_parse_from(["acli", "extension", "run", "get", "not-a-uuid"]).is_err());
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "annotations",
            "repair",
            "acme.docs",
            id
        ])
        .is_err()
    );
}

#[test]
fn operation_commands_validate_arguments() {
    let id = "00000000-0000-4000-8000-000000000001";
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "operation",
            "start",
            "example",
            "--operation-id",
            "export",
            "--input",
            "{}",
            "--idempotency-key",
            "once",
            "--input-file-id",
            id
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "operation",
            "download",
            id,
            id,
            "--output",
            "export.csv"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "operation",
            "start",
            "example",
            "--input",
            "{}"
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "schedule",
            "create",
            "example",
            "--operation-id",
            "export",
            "--input",
            "{}",
            "--interval-seconds",
            "59"
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "schedule",
            "update",
            id,
            "--enabled",
            "false",
            "--interval-seconds",
            "60"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "connector-job",
            "run",
            id,
            "--idempotency-key",
            "once"
        ])
        .is_ok()
    );
    assert!(json_object_input("[]", "--patch").is_err());
    assert_eq!(
        operation_source(Some(Uuid::from_u128(1))),
        json!({"input_file_id":Uuid::from_u128(1)})
    );
}

#[tokio::test]
async fn operation_commands_forward_bounded_requests() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/extensions/{extension_id}/operations",
            axum::routing::post(
                |axum::extract::Path(id): axum::extract::Path<String>,
                 axum::Json(body): axum::Json<Value>| async move {
                    axum::Json(json!({"id":id,"body":body}))
                },
            ),
        )
        .route(
            "/extensions/{extension_id}/operation-schedules",
            axum::routing::post(
                |axum::extract::Path(id): axum::extract::Path<String>,
                 axum::Json(body): axum::Json<Value>| async move {
                    axum::Json(json!({"id":id,"body":body}))
                },
            ),
        )
        .route(
            "/extension-operation-schedules/{id}",
            axum::routing::patch(
                |axum::Json(body): axum::Json<Value>| async move { axum::Json(body) },
            ),
        )
        .route(
            "/blueprint-connector-jobs/{id}/run",
            axum::routing::post(
                |axum::Json(body): axum::Json<Value>| async move { axum::Json(body) },
            ),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    let id = Uuid::from_u128(1);
    let start: Value = serde_json::from_str(
        &extension_operation_command(
            &api,
            ExtensionOperationCommand::Start {
                extension_id: "example".into(),
                operation_id: "export".into(),
                input: "{\"limit\":1}".into(),
                idempotency_key: "once".into(),
                input_file_id: Some(id),
                destination: None,
            },
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        start["body"],
        json!({"operation_id":"export","input":{"limit":1},"idempotency_key":"once","source_reference":{"input_file_id":id},"destination_reference":{}})
    );
    let schedule: Value = serde_json::from_str(
        &extension_schedule_command(
            &api,
            ExtensionScheduleCommand::Create {
                extension_id: "example".into(),
                operation_id: "export".into(),
                input: "{}".into(),
                input_file_id: None,
                destination: None,
                interval_seconds: 60,
            },
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(schedule["body"]["interval_seconds"], 60);
    let updated: Value = serde_json::from_str(
        &extension_schedule_command(
            &api,
            ExtensionScheduleCommand::Update {
                schedule_id: id,
                enabled: false,
                interval_seconds: 120,
            },
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(updated, json!({"enabled":false,"interval_seconds":120}));
    let run: Value = serde_json::from_str(
        &connector_job_command(
            &api,
            ConnectorJobCommand::Run {
                job_id: id,
                idempotency_key: "once".into(),
            },
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(run, json!({"idempotency_key":"once"}));
    server.abort();
}

#[test]
fn data_health_and_audit_query_paths_are_encoded() {
    assert_eq!(
        data_health_path("summary", Some(7)),
        "/data-health/summary?stale_after_days=7"
    );
    assert_eq!(data_health_path("storage", None), "/data-health/storage");
    assert_eq!(segment("owner/repository"), "owner%2Frepository");
}

#[tokio::test]
async fn rule_finding_and_connector_job_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let findings = echo(&[
        "rule",
        "findings",
        "--rule-id",
        id,
        "--severity",
        "critical",
        "--state",
        "open",
        "--unresolved",
        "--limit",
        "50",
    ])
    .await;
    assert_eq!(
        findings["query"],
        format!("rule_id={id}&severity=critical&state=open&unresolved=true&limit=50")
    );
    let runs = echo(&[
        "rule",
        "run-list",
        "--rule-id",
        id,
        "--scope",
        "all-records",
    ])
    .await;
    assert_eq!(runs["path"], "/rule-runs");
    assert_eq!(runs["query"], format!("rule_id={id}&scope=all_records"));
    let count = echo(&[
        "rule",
        "finding-count",
        "--blueprint-id",
        id,
        "--severity",
        "error",
        "--include-resolved",
    ])
    .await;
    assert_eq!(count["path"], "/rule-findings/count");
    assert_eq!(
        count["query"],
        format!("blueprint_id={id}&severity=error&unresolved=false")
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "rule",
            "finding-count",
            "--state",
            "open",
            "--include-resolved",
        ])
        .is_err()
    );
    let listed = echo(&["rule", "acknowledge-many", "--finding-id", id, id]).await;
    assert_eq!(listed["path"], "/rule-findings/acknowledge");
    assert_eq!(listed["body"], json!({ "finding_ids": [id, id] }));
    let matched = echo(&[
        "rule",
        "acknowledge-many",
        "--matching",
        "--rule-id",
        id,
        "--severity",
        "warning",
    ])
    .await;
    assert_eq!(
        matched["body"],
        json!({ "matching": {
            "record_id": null,
            "rule_id": id,
            "blueprint_id": null,
            "context_id": null,
            "severity": "warning",
        }})
    );
    for args in [
        vec!["acli", "rule", "acknowledge-many"],
        vec!["acli", "rule", "acknowledge-many", "--rule-id", id],
        vec![
            "acli",
            "rule",
            "acknowledge-many",
            "--finding-id",
            id,
            "--matching",
        ],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
    for (args, path, query) in [
        (vec!["record", "rule", "list", id], "rules", None),
        (
            vec!["record", "rule", "findings", id, "--limit", "5"],
            "rule-findings",
            Some("limit=5"),
        ),
        (
            vec!["record", "rule", "finding-count", id],
            "rule-findings/count",
            None,
        ),
        (
            vec!["record", "rule", "runs", id, "--offset", "10"],
            "rule-runs",
            Some("offset=10"),
        ),
    ] {
        let request = echo(&args).await;
        assert_eq!(request["path"], format!("/v1/records/{id}/{path}"));
        assert_eq!(request["query"], json!(query));
    }
    let run = echo(&["rule", "run-get", id]).await;
    assert_eq!(run["path"], format!("/rule-runs/{id}"));
    let recheck = echo(&[
        "rule",
        "recheck",
        "--record-id",
        id,
        "--idempotency-key",
        "k",
    ])
    .await;
    assert_eq!(recheck["path"], "/rule-findings/recheck");
    assert_eq!(
        recheck["body"],
        json!({ "record_id": id, "idempotency_key": "k" })
    );
    let resync = echo(&[
        "extension",
        "connector-job",
        "resync",
        id,
        "--idempotency-key",
        "k",
        "--status",
        "rejected",
    ])
    .await;
    assert_eq!(
        resync["path"],
        format!("/blueprint-connector-jobs/{id}/resync")
    );
    assert_eq!(
        resync["body"],
        json!({ "idempotency_key": "k", "status": "rejected" })
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "extension",
            "connector-job",
            "resync",
            id,
            "--idempotency-key",
            "k",
            "--status",
            "rejected",
            "--record-id",
            id,
        ])
        .is_err()
    );
    let impact = echo(&["blueprint", "migration-impact", id, "2"]).await;
    assert_eq!(
        impact["path"],
        format!("/blueprints/{id}/versions/2/safe-migration-impact")
    );
    let batch = echo(&[
        "blueprint",
        "safe-migration-batch",
        id,
        "2",
        "--archive-removed-values",
    ])
    .await;
    assert_eq!(
        batch["path"],
        format!("/blueprints/{id}/versions/2/safe-migration-batches")
    );
    assert_eq!(batch["body"], json!({ "removal_disposition": "archive" }));
    let batch = echo(&["blueprint", "safe-migration-batch", id, "2"]).await;
    assert_eq!(batch["body"], json!({ "removal_disposition": null }));
    let sequences = echo(&["blueprint", "sequences", id]).await;
    assert_eq!(sequences["path"], format!("/blueprints/{id}/sequences"));
    let advanced = echo(&[
        "blueprint",
        "advance-sequence",
        id,
        "invoice_number",
        "10000",
        "--period",
        "2026",
    ])
    .await;
    assert_eq!(
        advanced["path"],
        format!("/blueprints/{id}/sequences/invoice_number/advance")
    );
    assert_eq!(
        advanced["body"],
        json!({ "next_value": 10000, "period": "2026" })
    );
}

#[tokio::test]
async fn extension_webhook_commands_build_requests() {
    let created = echo(&[
        "extension",
        "webhook",
        "create",
        "acme.shop",
        "--webhook",
        "orders",
        "--endpoint",
        "eu",
    ])
    .await;
    assert_eq!(created["method"], "POST");
    assert_eq!(created["path"], "/extensions/acme.shop/webhook-endpoints");
    assert_eq!(
        created["body"],
        json!({ "webhook": "orders", "endpoint": "eu" })
    );
    let rotated = echo(&["extension", "webhook", "rotate", "acme.shop", "eu"]).await;
    assert_eq!(rotated["method"], "POST");
    assert_eq!(
        rotated["path"],
        "/extensions/acme.shop/webhook-endpoints/eu/rotate"
    );
    let deleted = echo(&["extension", "webhook", "delete", "acme.shop", "eu"]).await;
    assert_eq!(deleted["method"], "DELETE");
    assert_eq!(
        deleted["path"],
        "/extensions/acme.shop/webhook-endpoints/eu"
    );
}

#[tokio::test]
async fn extension_connection_export_and_run_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let created = echo(&[
        "extension",
        "connection",
        "create",
        "acme.erp",
        "--connection",
        "erp",
        "--kind",
        "erp",
        "--display-name",
        "ERP",
        "--grant-type",
        "device-code",
        "--token-url",
        "https://erp.test/token",
        "--client-id",
        "attricat",
        "--scope",
        "read",
    ])
    .await;
    assert_eq!(created["path"], "/extensions/acme.erp/connections");
    assert_eq!(
        created["body"],
        json!({
            "connection": "erp", "kind": "erp", "display_name": "ERP",
            "grant_type": "device_code", "token_url": "https://erp.test/token",
            "client_id": "attricat", "scope": "read",
        })
    );
    let cleared = echo(&[
        "extension",
        "connection",
        "update",
        "acme.erp",
        "erp",
        "--scope",
        "",
    ])
    .await;
    assert_eq!(cleared["method"], "PATCH");
    assert_eq!(cleared["body"], json!({ "scope": "" }));
    let retry = echo(&[
        "extension",
        "export",
        "retry",
        "acme.erp",
        "--status",
        "rejected",
        "--run",
        "--idempotency-key",
        "k",
    ])
    .await;
    assert_eq!(retry["path"], "/extensions/acme.erp/export-status/retry");
    assert_eq!(
        retry["body"],
        json!({ "run": true, "status": "rejected", "idempotency_key": "k" })
    );
    let started = echo(&[
        "extension",
        "run",
        "start",
        "acme.erp",
        "send",
        "--release-id",
        id,
        "--operation-id",
        "send",
        "--input",
        "{}",
        "--idempotency-key",
        "k",
        "--blueprint-id",
        id,
        "--blueprint-version",
        "3",
        "--record-id",
        id,
    ])
    .await;
    assert_eq!(started["path"], "/extensions/acme.erp/send/operations");
    assert_eq!(started["body"]["selection"]["record_ids"], json!([id]));
    let own = echo(&["extension", "run", "get", id, "--own"]).await;
    assert_eq!(own["query"], "scope=own");
    let budget = echo(&[
        "extension",
        "budget",
        "set",
        "acme.erp",
        "erp-api",
        "--requests",
        "10",
        "--per-seconds",
        "60",
    ])
    .await;
    assert_eq!(
        budget["path"],
        "/extensions/acme.erp/host-permission-budgets/erp-api"
    );
    let secrets = echo(&["extension", "secret", "list", "acme.erp"]).await;
    assert_eq!(secrets["path"], "/extensions/acme.erp/secrets");
    let deleted = echo(&["extension", "secret", "delete", "acme.erp", "api-key"]).await;
    assert_eq!(deleted["path"], "/extensions/acme.erp/secrets/api-key");
    assert!(
        Cli::try_parse_from(["acli", "extension", "secret", "set", "acme.erp", "token"]).is_err()
    );
}

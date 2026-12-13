//! Solution pack inspect, plan, apply and presentation asset commands.

use super::*;

#[test]
fn blueprint_mapping_accepts_planner_generated_stable_codes() {
    for code in [
        "seed_environmental-declaration",
        "material_specification",
        "a-",
        "a_",
    ] {
        let requested = vec![format!("blueprints/environmental-declaration={code}")];
        let parts = parse_pack_mappings(
            &requested,
            "--map",
            "blueprints/",
            "EXISTING_CODE",
            blueprint_mapping_value,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&parts[0]).unwrap(),
            json!({"key":"blueprints/environmental-declaration","code":code})
        );
    }
    assert!(blueprint_mapping_value(&"a".repeat(128)).is_some());
}

#[test]
fn blueprint_mapping_rejects_non_stable_codes_and_duplicate_keys() {
    for code in [
        "",
        "Uppercase",
        "1code",
        "-code",
        "has space",
        "a/b",
        "é",
        "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
    ] {
        assert!(blueprint_mapping_value(code).is_none(), "{code}");
    }
    assert!(blueprint_mapping_value(&"a".repeat(129)).is_none());
    let requested = vec!["blueprints/item=one".into(), "blueprints/item=two".into()];
    assert!(
        parse_pack_mappings(
            &requested,
            "--map",
            "blueprints/",
            "EXISTING_CODE",
            blueprint_mapping_value
        )
        .is_err()
    );
    assert!(
        parse_pack_mappings(
            &["contexts/item=one".into()],
            "--map",
            "blueprints/",
            "EXISTING_CODE",
            blueprint_mapping_value
        )
        .is_err()
    );
}

#[tokio::test]
async fn solution_pack_inspect_streams_the_archive_to_the_server() {
    use std::sync::{Arc, Mutex};

    let received = Arc::new(Mutex::new(None));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let received = received.clone();
        async move {
            let app = axum::Router::new().route(
                "/solution-packs/inspect",
                axum::routing::post(
                    move |headers: axum::http::HeaderMap, body: axum::body::Bytes| {
                        let received = received.clone();
                        async move {
                            *received.lock().unwrap() = Some((
                                headers
                                    .get(axum::http::header::CONTENT_TYPE)
                                    .unwrap()
                                    .to_str()
                                    .unwrap()
                                    .to_owned(),
                                body.to_vec(),
                            ));
                            axum::Json(json!({"archive_sha256": "server-validated"}))
                        }
                    },
                ),
            );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let archive = tempfile::NamedTempFile::new().unwrap();
    fs::write(archive.path(), b"opaque archive bytes").unwrap();

    let body = run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: None,
        token_stdin: false,
        session_file: None,
        credentials_file: Some(no_saved_login()),
        no_env: false,
        command: Command::SolutionPack {
            command: SolutionPackCommand::Inspect {
                file: archive.path().to_path_buf(),
            },
        },
    })
    .await
    .unwrap();

    assert_eq!(body, r#"{"archive_sha256":"server-validated"}"#);
    assert_eq!(
        received.lock().unwrap().take().unwrap(),
        (
            "application/zstd".to_owned(),
            b"opaque archive bytes".to_vec()
        )
    );
    server.abort();
}

#[test]
fn presentation_asset_parser_supports_bounded_discovery_and_download() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "presentation-asset",
            "list",
            "--limit",
            "100",
            "--offset",
            "10000"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "presentation-asset", "list", "--limit", "0"]).is_err());
    assert!(
        Cli::try_parse_from(["acli", "presentation-asset", "list", "--offset", "10001"]).is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "presentation-asset",
            "get",
            "00000000-0000-4000-8000-000000000001",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "presentation-asset",
            "download",
            "00000000-0000-4000-8000-000000000001",
            "--output",
            "asset.svg",
        ])
        .is_ok()
    );
}

#[test]
fn solution_pack_plan_parser_supports_create_and_show_shapes() {
    let create = Cli::try_parse_from([
        "acli",
        "solution-pack",
        "plan",
        "create",
        "--file",
        "pack.tar.zst",
        "--prefix",
        "ecom",
        "--blueprint-publication",
        "publish",
        "--include-sample-data",
    ]);
    assert!(create.is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "plan",
            "create",
            "--file",
            "pack.tar.zst",
            "--prefix",
            "ecom",
            "--blueprint-publication",
            "publish",
            "--from-application",
            "00000000-0000-4000-8000-000000000001",
        ])
        .is_err()
    );
    let show = Cli::try_parse_from([
        "acli",
        "solution-pack",
        "plan",
        "get",
        "00000000-0000-4000-8000-000000000001",
    ]);
    assert!(show.is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "apply",
            "00000000-0000-4000-8000-000000000001",
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "solution-pack", "apply", "not-a-uuid"]).is_err());
    assert!(Cli::try_parse_from(["acli", "solution-pack", "applications", "list"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "applications",
            "get",
            "00000000-0000-4000-8000-000000000002",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "checks",
            "rerun",
            "00000000-0000-4000-8000-000000000002"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "checks",
            "list",
            "00000000-0000-4000-8000-000000000002",
            "--limit",
            "100",
            "--offset",
            "10000"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "checks",
            "get",
            "00000000-0000-4000-8000-000000000002",
            "00000000-0000-4000-8000-000000000003"
        ])
        .is_ok()
    );
}

#[tokio::test]
async fn solution_pack_apply_and_history_use_uuid_only_json_routes() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let application_id = Uuid::from_u128(2);
    let app =
        axum::Router::new()
            .route(
                "/solution-packs/plans/{plan_id}/apply",
                axum::routing::post(
                    move |axum::extract::Path(plan_id): axum::extract::Path<Uuid>| async move {
                        axum::Json(json!({"plan_id": plan_id}))
                    },
                ),
            )
            .route(
                "/solution-packs/applications",
                axum::routing::get(|uri: axum::http::Uri| async move {
                    axum::Json(json!({"query": uri.query()}))
                }),
            )
            .route(
                "/solution-packs/applications/{application_id}",
                axum::routing::get(
                    move |axum::extract::Path(id): axum::extract::Path<Uuid>| async move {
                        axum::Json(json!({"id": id}))
                    },
                ),
            )
            .route(
                "/solution-packs/applications/{application_id}/abandon",
                axum::routing::post(
                    |axum::extract::Path(id): axum::extract::Path<Uuid>| async move {
                        axum::Json(json!({"abandoned": id}))
                    },
                ),
            )
            .route(
                "/solution-packs/applications/{application_id}/checks",
                axum::routing::get(
                    |axum::extract::Path(id): axum::extract::Path<Uuid>,
                     uri: axum::http::Uri| async move {
                        axum::Json(json!({"id":id,"query":uri.query()}))
                    },
                )
                .post(
                    |axum::extract::Path(id): axum::extract::Path<Uuid>| async move {
                        axum::Json(json!({"rerun":id}))
                    },
                ),
            )
            .route(
                "/solution-packs/applications/{application_id}/checks/{run_id}",
                axum::routing::get(
                    |axum::extract::Path((application_id, run_id)): axum::extract::Path<(
                        Uuid,
                        Uuid,
                    )>| async move {
                        axum::Json(json!({"application_id":application_id,"run_id":run_id}))
                    },
                ),
            );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    let plan_id = Uuid::from_u128(1);
    assert_eq!(
        solution_pack_command(&api, SolutionPackCommand::Apply { plan_id })
            .await
            .unwrap(),
        format!(r#"{{"plan_id":"{plan_id}"}}"#)
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Applications {
                command: SolutionPackApplicationsCommand::List {
                    page: PageArgs {
                        limit: Some(25),
                        offset: Some(0),
                    },
                },
            }
        )
        .await
        .unwrap(),
        r#"{"query":"limit=25&offset=0"}"#
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Applications {
                command: SolutionPackApplicationsCommand::List {
                    page: PageArgs {
                        limit: Some(100),
                        offset: Some(10_000),
                    },
                },
            }
        )
        .await
        .unwrap(),
        r#"{"query":"limit=100&offset=10000"}"#
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Applications {
                command: SolutionPackApplicationsCommand::Get { application_id },
            }
        )
        .await
        .unwrap(),
        format!(r#"{{"id":"{application_id}"}}"#)
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Applications {
                command: SolutionPackApplicationsCommand::Abandon { application_id },
            }
        )
        .await
        .unwrap(),
        format!(r#"{{"abandoned":"{application_id}"}}"#)
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Checks {
                command: SolutionPackChecksCommand::Rerun { application_id },
            }
        )
        .await
        .unwrap(),
        format!(r#"{{"rerun":"{application_id}"}}"#)
    );
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Checks {
                command: SolutionPackChecksCommand::List {
                    application_id,
                    page: PageArgs {
                        limit: Some(25),
                        offset: Some(0),
                    },
                },
            }
        )
        .await
        .unwrap(),
        format!(r#"{{"id":"{application_id}","query":"limit=25&offset=0"}}"#)
    );
    let run_id = Uuid::from_u128(3);
    assert_eq!(
        solution_pack_command(
            &api,
            SolutionPackCommand::Checks {
                command: SolutionPackChecksCommand::Get {
                    application_id,
                    run_id
                },
            }
        )
        .await
        .unwrap(),
        format!(r#"{{"application_id":"{application_id}","run_id":"{run_id}"}}"#)
    );
    server.abort();
}

#[tokio::test]
async fn solution_pack_plan_rejects_incomplete_and_invalid_forms() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "plan",
            "create",
            "--file",
            "pack.tar.zst",
            "--prefix",
            "ecom",
            "--blueprint-publication",
            "invalid",
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["acli", "solution-pack", "plan", "get", "not-a-uuid",]).is_err());

    let api = Api::new(Client::new(), Url::parse("http://127.0.0.1:1").unwrap());
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "plan",
            "create",
            "--file",
            "pack.tar.zst",
            "--prefix",
            "ecom",
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "solution-pack",
            "plan",
            "get",
            "00000000-0000-4000-8000-000000000001",
            "--file",
            "pack.tar.zst",
        ])
        .is_err()
    );

    let mut command = <Cli as clap::CommandFactory>::command();
    let help = command
        .find_subcommand_mut("solution-pack")
        .unwrap()
        .find_subcommand_mut("plan")
        .unwrap()
        .find_subcommand_mut("create")
        .unwrap()
        .render_long_help()
        .to_string();
    assert!(help.contains("--map <LOGICAL_KEY=EXISTING_CODE>"));

    for mapping in [
        "missing_equals",
        "=missing_key",
        "blueprints/product=Unsafe-code",
        "contexts/default=valid_code",
    ] {
        let invalid_mapping = solution_pack_command(
            &api,
            SolutionPackCommand::Plan {
                command: SolutionPackPlanCommand::Create {
                    file: PathBuf::from("pack.tar.zst"),
                    prefix: "ecom".to_owned(),
                    blueprint_publication: BlueprintPublicationArgument::Draft,
                    blueprint_maps: vec![mapping.to_owned()],
                    asset_maps: Vec::new(),
                    context_maps: Vec::new(),
                    include_sample_data: false,
                },
            },
        )
        .await;
        assert!(matches!(invalid_mapping, Err(CliError::Input(_))));
    }
}

#[tokio::test]
async fn solution_pack_plan_streams_parameters_and_show_fetches_by_id() {
    use std::sync::{Arc, Mutex};

    let received = Arc::new(Mutex::new(None));
    let plan_id = Uuid::from_u128(0x00000000000040008000000000000166);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let received = received.clone();
        async move {
            let app = axum::Router::new()
                .route(
                    "/solution-packs/plans",
                    axum::routing::post(
                        move |uri: axum::http::Uri,
                              headers: axum::http::HeaderMap,
                              body: axum::body::Bytes| {
                            let received = received.clone();
                            async move {
                                *received.lock().unwrap() = Some((
                                    uri.query().unwrap().to_owned(),
                                    headers
                                        .get(axum::http::header::CONTENT_TYPE)
                                        .unwrap()
                                        .to_str()
                                        .unwrap()
                                        .to_owned(),
                                    body.to_vec(),
                                ));
                                axum::Json(json!({
                                    "id":"created",
                                    "actions":[{
                                        "resource_kind":"workspace_setting",
                                        "logical_key":"workspace/explore-navigation",
                                        "action":"append"
                                    }]
                                }))
                            }
                        },
                    ),
                )
                .route(
                    "/solution-packs/plans/{plan_id}",
                    axum::routing::get(
                        |axum::extract::Path(plan_id): axum::extract::Path<Uuid>| async move {
                            axum::Json(json!({"id": plan_id}))
                        },
                    ),
                );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let archive = tempfile::NamedTempFile::new().unwrap();
    fs::write(archive.path(), b"opaque archive bytes").unwrap();
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );

    let created = solution_pack_command(
        &api,
        SolutionPackCommand::Plan {
            command: SolutionPackPlanCommand::Create {
                file: archive.path().to_path_buf(),
                prefix: "shop prefix".to_owned(),
                blueprint_publication: BlueprintPublicationArgument::Publish,
                blueprint_maps: Vec::new(),
                asset_maps: Vec::new(),
                context_maps: Vec::new(),
                include_sample_data: false,
            },
        },
    )
    .await
    .unwrap();
    assert!(created.contains(r#""resource_kind":"workspace_setting""#));
    assert!(created.contains(r#""logical_key":"workspace/explore-navigation""#));
    assert_eq!(
        received.lock().unwrap().take().unwrap(),
        (
            "prefix=shop+prefix&blueprint_publication=publish".to_owned(),
            "application/zstd".to_owned(),
            b"opaque archive bytes".to_vec()
        )
    );

    solution_pack_command(
        &api,
        SolutionPackCommand::Plan {
            command: SolutionPackPlanCommand::Create {
                file: archive.path().to_path_buf(),
                prefix: "shop".to_owned(),
                blueprint_publication: BlueprintPublicationArgument::Publish,
                blueprint_maps: vec![
                    "blueprints/product=shared_product".to_owned(),
                    "blueprints/category=shared_category".to_owned(),
                ],
                asset_maps: vec![
                    "assets/brand-logo=00000000-0000-4000-8000-000000000999".to_owned(),
                ],
                context_maps: vec!["contexts/poland=PL".to_owned()],
                include_sample_data: false,
            },
        },
    )
    .await
    .unwrap();
    let (query, content_type, body) = received.lock().unwrap().take().unwrap();
    assert_eq!(query, "prefix=shop&blueprint_publication=publish");
    assert!(content_type.starts_with("multipart/form-data; boundary="));
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains("name=\"archive\""));
    assert!(body.contains("application/zstd"));
    assert!(body.contains("opaque archive bytes"));
    assert_eq!(body.matches("name=\"blueprint_map\"").count(), 2);
    assert_eq!(body.matches("name=\"asset_map\"").count(), 1);
    assert!(body.contains("assets/brand-logo"));
    assert!(body.contains("00000000-0000-4000-8000-000000000999"));
    assert!(body.contains("blueprints/product"));
    assert!(body.contains("shared_product"));
    assert_eq!(body.matches("name=\"context_map\"").count(), 1);
    assert!(body.contains(r#"{"code":"PL","key":"contexts/poland"}"#));

    let duplicate = solution_pack_command(
        &api,
        SolutionPackCommand::Plan {
            command: SolutionPackPlanCommand::Create {
                file: archive.path().to_path_buf(),
                prefix: "shop".to_owned(),
                blueprint_publication: BlueprintPublicationArgument::Publish,
                blueprint_maps: vec![
                    "blueprints/product=shared_product".to_owned(),
                    "blueprints/product=other_product".to_owned(),
                ],
                asset_maps: Vec::new(),
                context_maps: Vec::new(),
                include_sample_data: false,
            },
        },
    )
    .await;
    assert!(matches!(duplicate, Err(CliError::Input(_))));

    let shown = solution_pack_command(
        &api,
        SolutionPackCommand::Plan {
            command: SolutionPackPlanCommand::Get { plan_id },
        },
    )
    .await
    .unwrap();
    assert!(shown.contains(&plan_id.to_string()));
    server.abort();
}

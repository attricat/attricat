//! Workspace, team, notification, lexicon, saved view, token and auth preference commands.

use super::*;

#[test]
fn auth_preferences_require_a_preference_and_one_choice_for_each() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "preferences",
            "--time-zone",
            "Europe/Warsaw"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "auth", "preferences", "--clear-time-zone"]).is_ok());
    assert!(Cli::try_parse_from(["acli", "auth", "preferences"]).is_err());
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "preferences",
            "--time-zone",
            "UTC",
            "--clear-time-zone"
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "preferences",
            "--language",
            "pl",
            "--clear-color-mode",
            "--format-locale",
            "pl-PL"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "preferences",
            "--color-mode",
            "dark",
            "--clear-color-mode"
        ])
        .is_err()
    );
}

#[test]
fn operator_workspace_commands_parse() {
    let id = Uuid::nil().to_string();
    assert!(
        Cli::try_parse_from([
            "acli",
            "operator",
            "workspace",
            "create",
            "--id",
            &id,
            "--name",
            "Acme",
            "--login-identifier",
            "acme.example",
            "--owner-email",
            "owner@acme.example",
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "operator", "workspace", "get", &id]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "operator",
            "account",
            "erase",
            "someone@acme.example"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "operator", "account", "erase"]).is_err());
    assert!(Cli::try_parse_from(["acli", "operator", "workspace", "list", "--limit", "5"]).is_ok());
    assert!(Cli::try_parse_from(["acli", "operator", "workspace", "invite-owner", &id]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "operator",
            "workspace",
            "identity-provider",
            &id,
            "update",
            "--enabled",
            "true",
            "--password-sign-in",
            "owners",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "workspace",
            "identity-provider",
            "set",
            "--issuer",
            "https://idp.example.com",
            "--client-id",
            "attricat",
            "--display-name",
            "Acme",
            "--client-secret-stdin",
        ])
        .is_ok()
    );
    // The caller supplies the ID, because a retry depends on it.
    assert!(
        Cli::try_parse_from([
            "acli",
            "operator",
            "workspace",
            "create",
            "--name",
            "Acme",
            "--login-identifier",
            "acme.example",
            "--owner-email",
            "owner@acme.example",
        ])
        .is_err()
    );
}

#[test]
fn notification_commands_build_requests() {
    let parse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
        Command::Notification { command } => notification_request(command),
        _ => unreachable!(),
    };
    let id = "6a1f9a54-2d0c-4f3a-9a7e-1c2b3d4e5f60";
    assert_eq!(
        parse(&["acli", "notification", "list"]),
        (Method::GET, "/notifications".to_owned(), None)
    );
    assert_eq!(
        parse(&[
            "acli",
            "notification",
            "list",
            "--unread",
            "--before-time",
            "2026-10-08T10:00:00Z",
            "--before-id",
            id
        ])
        .1,
        format!(
            "/notifications?unread_only=true&before_time=2026-10-08T10%3A00%3A00Z&before_id={id}"
        )
    );
    assert!(Cli::try_parse_from(["acli", "notification", "list", "--before-id", id]).is_err());
    assert_eq!(
        parse(&["acli", "notification", "read", id]),
        (
            Method::PATCH,
            format!("/notifications/{id}"),
            Some(json!({"read": true}))
        )
    );
    assert_eq!(
        parse(&["acli", "notification", "unread", id]).2,
        Some(json!({"read": false}))
    );
    assert_eq!(
        parse(&["acli", "notification", "read-all"]),
        (
            Method::POST,
            "/notifications/read-all".to_owned(),
            Some(json!({ "up_to": null }))
        )
    );
    assert_eq!(
        parse(&[
            "acli",
            "notification",
            "read-all",
            "--up-to",
            "2026-10-29T10:00:00Z"
        ])
        .2,
        Some(json!({ "up_to": "2026-10-29T10:00:00Z" }))
    );
    assert_eq!(
        parse(&["acli", "notification", "delete", id]),
        (Method::DELETE, format!("/notifications/{id}"), None)
    );
    assert_eq!(
        parse(&["acli", "notification", "count"]).1,
        "/notifications/unread-count"
    );
}

#[test]
fn tag_color_commands_send_one_change() {
    let patch = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
        Command::Workspace {
            command: WorkspaceCommand::TagColor { command },
        } => tag_color_patch(command),
        _ => unreachable!(),
    };
    assert_eq!(patch(&["acli", "workspace", "tag-color", "list"]), None);
    assert_eq!(
        patch(&["acli", "workspace", "tag-color", "set", "reviewed", "green"]),
        Some(json!({"set": {"reviewed": "green"}}))
    );
    assert_eq!(
        patch(&[
            "acli",
            "workspace",
            "tag-color",
            "reset",
            "attricat.needs_attention"
        ]),
        Some(json!({"reset": ["attricat.needs_attention"]}))
    );
}

#[test]
fn reset_catalog_needs_a_dry_run_or_a_confirmation() {
    let request = |args: &[&str]| match Cli::try_parse_from(args).map(|cli| cli.command) {
        Ok(Command::Workspace {
            command: WorkspaceCommand::ResetCatalog { dry_run, confirm },
        }) => Some(catalog_reset_request(dry_run, confirm)),
        Ok(_) => unreachable!(),
        Err(_) => None,
    };
    assert_eq!(
        request(&["acli", "workspace", "reset-catalog", "--dry-run"]),
        Some(json!({"dry_run": true, "confirm": null}))
    );
    assert_eq!(
        request(&[
            "acli",
            "workspace",
            "reset-catalog",
            "--confirm",
            "acme.example"
        ]),
        Some(json!({"dry_run": false, "confirm": "acme.example"}))
    );
    assert_eq!(request(&["acli", "workspace", "reset-catalog"]), None);
    assert_eq!(
        request(&[
            "acli",
            "workspace",
            "reset-catalog",
            "--dry-run",
            "--confirm",
            "acme.example"
        ]),
        None
    );
}

#[test]
fn agent_settings_changes_keep_unchanged_settings() {
    let parse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
        Command::Workspace {
            command:
                WorkspaceCommand::Agent {
                    command:
                        AgentSettingsCommand::Set {
                            bulk_edits,
                            bulk_edit_max_records,
                        },
                },
        } => changed_agent_settings(
            json!({"bulk_edits": "per_proposal", "bulk_edit_max_records": 500}),
            bulk_edits,
            bulk_edit_max_records,
        )
        .unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(
        parse(&[
            "acli",
            "workspace",
            "agent",
            "set",
            "--bulk-edits",
            "per-record"
        ]),
        json!({"bulk_edits": "per_record", "bulk_edit_max_records": 500})
    );
    assert_eq!(
        parse(&[
            "acli",
            "workspace",
            "agent",
            "set",
            "--bulk-edit-max-records",
            "50"
        ]),
        json!({"bulk_edits": "per_proposal", "bulk_edit_max_records": 50})
    );
    for invalid in [
        &["acli", "workspace", "agent", "set"][..],
        &[
            "acli",
            "workspace",
            "agent",
            "set",
            "--bulk-edit-max-records",
            "0",
        ],
        &[
            "acli",
            "workspace",
            "agent",
            "set",
            "--bulk-edit-max-records",
            "5001",
        ],
        &[
            "acli",
            "workspace",
            "agent",
            "set",
            "--bulk-edits",
            "sometimes",
        ],
    ] {
        assert!(Cli::try_parse_from(invalid).is_err(), "{invalid:?}");
    }
    assert!(Cli::try_parse_from(["acli", "workspace", "agent", "get"]).is_ok());
}

#[test]
fn team_commands_build_requests() {
    let parse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
        Command::Team { command } => team_request(command),
        _ => unreachable!(),
    };
    let member = "6a1f9a54-2d0c-4f3a-9a7e-1c2b3d4e5f60";
    let team = "8c3f9a54-2d0c-4f3a-9a7e-1c2b3d4e5f62";
    assert_eq!(
        parse(&[
            "acli", "team", "create", "--code", "qa", "--name", "QA", "--member", member
        ]),
        (
            Method::POST,
            "/workspace/teams".to_owned(),
            Some(json!({"code": "qa", "name": "QA", "member_user_ids": [member]}))
        )
    );
    assert_eq!(
        parse(&["acli", "team", "update", team, "--name", "Quality"]),
        (
            Method::PATCH,
            format!("/workspace/teams/{}", segment(team)),
            Some(json!({"name": "Quality"}))
        )
    );
    assert_eq!(
        parse(&["acli", "team", "update", team, "--clear-members"]).2,
        Some(json!({"member_user_ids": []}))
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "team",
            "update",
            team,
            "--clear-members",
            "--member",
            member
        ])
        .is_err()
    );
}

#[test]
fn lexicon_commands_build_requests_and_read_yaml_files() {
    let parse = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
        Command::Lexicon { command } => lexicon_request(command).unwrap(),
        _ => unreachable!(),
    };
    let (method, path, _) = parse(&[
        "acli",
        "lexicon",
        "delete",
        "--key",
        "Order",
        "--context",
        "sorting & paging",
        "--language",
        "pl",
    ]);
    assert_eq!(method, Method::DELETE);
    assert_eq!(
        path,
        "/lexicon/entries?key=Order&context=sorting+%26+paging&language=pl&plural_category=other"
    );
    let (_, path, _) = parse(&[
        "acli",
        "lexicon",
        "report",
        "--language",
        "pl",
        "--language",
        "de",
    ]);
    assert_eq!(path, "/lexicon/report?languages=pl%2Cde");
    let (_, _, body) = parse(&[
        "acli",
        "lexicon",
        "set",
        "--key",
        "Product",
        "--language",
        "pl",
        "--plural-category",
        "few",
        "--text",
        "Produkty",
    ]);
    assert_eq!(body.unwrap()["plural_category"], "few");

    let file = tempfile::Builder::new().suffix(".yaml").tempfile().unwrap();
    fs::write(
        file.path(),
        "format_version: 1\nlanguage: pl\nentries:\n  - key: Product\n    text: Produkt\n",
    )
    .unwrap();
    let path = file.path().to_str().unwrap();
    let (_, request_path, body) =
        parse(&["acli", "lexicon", "import", "--file", path, "--replace"]);
    assert_eq!(request_path, "/lexicon/import?mode=replace");
    assert_eq!(
        body.unwrap(),
        json!({"format_version": 1, "language": "pl", "entries": [{"key": "Product", "text": "Produkt"}]})
    );
}

#[test]
fn saved_view_commands_accept_json_state_and_reject_bad_identifiers() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "saved-view",
            "create",
            "--name",
            "Assets",
            "--state",
            "{\"blueprint\":\"asset\"}"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "saved-view", "link", "--state", "state.json"]).is_ok());
    assert!(Cli::try_parse_from(["acli", "saved-view", "get", "not-a-uuid"]).is_err());
    assert_eq!(
        json_object_input("{\"blueprint\":\"asset\"}", "--state").unwrap(),
        json!({"blueprint":"asset"})
    );
}

#[test]
fn saved_view_update_keeps_unchanged_fields() {
    let current = json!({
        "id": Uuid::from_u128(1), "kind": "explorer_search", "name": "Assets",
        "description": "Shared", "visibility": "workspace", "state": {"blueprint": "asset"},
    });
    assert_eq!(
        changed_saved_view(&current, Some("Renamed".into()), None, None, None).unwrap(),
        json!({
            "kind": "explorer_search", "name": "Renamed", "description": "Shared",
            "visibility": "workspace", "state": {"blueprint": "asset"},
        })
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "saved-view",
            "update",
            &Uuid::from_u128(1).to_string()
        ])
        .is_err()
    );
}

#[test]
fn generator_token_preset_requires_no_manual_fields_and_uses_least_privilege_permissions() {
    assert!(Cli::try_parse_from(["acli", "token", "create", "--generator"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "acli",
            "token",
            "create",
            "--label",
            "manual",
            "--permissions",
            "[\"records.read\"]"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["acli", "token", "create", "--label", "manual"]).is_err());
    assert!(
        Cli::try_parse_from([
            "acli",
            "token",
            "create",
            "--permissions",
            "[\"records.read\"]"
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "token",
            "create",
            "--generator",
            "--label",
            "manual"
        ])
        .is_err()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "token",
            "create",
            "--generator",
            "--permissions",
            "[\"records.read\"]"
        ])
        .is_err()
    );
    assert_eq!(GENERATOR_TOKEN_LABEL, "catalog-generator");
    assert_eq!(
        GENERATOR_TOKEN_PERMISSIONS,
        [
            "blueprints.read",
            "blueprints.write",
            "blueprints.publish",
            "contexts.read",
            "contexts.write",
            "records.read",
            "records.write",
            "records.publish",
        ]
    );
}

#[test]
fn context_creation_defaults_the_parent_and_role_duplication_requires_a_code() {
    assert!(
        Cli::try_parse_from([
            "acli", "context", "create", "--code", "en-GB", "--data", "{}",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "workspace",
            "role",
            "duplicate",
            "00000000-0000-0000-0000-000000000001",
        ])
        .is_err()
    );
}

#[test]
fn context_file_can_omit_parent_id() {
    let input: ContextFile =
        attricat_yaml::from_str("code: en-GB\ndata:\n  language: en-GB").unwrap();
    let body = json!({ "code": input.code, "data": input.data, "parent_id": input.parent_id });
    assert_eq!(body["parent_id"], Value::Null);
}

#[tokio::test]
async fn auth_health_and_link_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let access = echo(&[
        "auth",
        "access",
        "--permission",
        "records.write",
        "--kind",
        "record",
        "--id",
        id,
    ])
    .await;
    assert_eq!(access["path"], "/auth/access");
    assert_eq!(
        access["body"],
        json!({ "permission": "records.write", "kind": "record", "ids": [id] })
    );
    let avatar = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    fs::write(avatar.path(), b"png bytes").unwrap();
    let uploaded = echo(&[
        "auth",
        "avatar",
        "set",
        "--file",
        avatar.path().to_str().unwrap(),
    ])
    .await;
    assert_eq!(uploaded["method"], "PUT");
    let body = uploaded["body"].as_str().unwrap();
    assert!(body.contains("name=\"file\""));
    assert!(body.contains("image/png"));
    assert_eq!(echo(&["health", "ready"]).await["path"], "/health/ready");
    assert_eq!(echo(&["health"]).await["path"], "/health");
    assert_eq!(
        echo(&["saved-view", "get-link", id]).await["path"],
        format!("/view-state-links/{id}")
    );
}

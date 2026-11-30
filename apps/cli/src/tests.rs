use std::{fs, path::PathBuf};

use clap::Parser;
use reqwest::{Client, Method};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::cli::{Cli, Command, PageArgs, SourceInput, reject_shared_stdin};
use crate::commands::agent::follow_run;
use crate::commands::data_health::data_health_path;
use crate::commands::extension::connector_job::{ConnectorJobCommand, connector_job_command};
use crate::commands::extension::operation::{
    ExtensionOperationCommand, extension_operation_command, operation_source,
};
use crate::commands::extension::schedule::{ExtensionScheduleCommand, extension_schedule_command};
use crate::commands::lexicon::lexicon_request;
use crate::commands::notification::notification_request;
use crate::commands::record::migrate_records;
use crate::commands::rule::{RuleCommand, rule_command};
use crate::commands::saved_view::{changed_saved_view, explorer_link};
use crate::commands::solution_pack::{
    BlueprintPublicationArgument, SolutionPackApplicationsCommand, SolutionPackChecksCommand,
    SolutionPackCommand, SolutionPackPlanCommand, blueprint_mapping_value, parse_pack_mappings,
    solution_pack_command,
};
use crate::commands::team::team_request;
use crate::commands::token::{GENERATOR_TOKEN_LABEL, GENERATOR_TOKEN_PERMISSIONS};
use crate::commands::workspace::{
    AgentSettingsCommand, WorkspaceCommand, catalog_reset_request, changed_agent_settings,
    tag_color_patch,
};
use crate::error::CliError;
use crate::events::{EventParser, ServerEvent};
use crate::input::{
    ContextFile, RelationshipFile, ValueFile, form_update_body, json_array_input, json_input,
    json_object_input, json_string_array_input, parse_stdin_lines, read_source, relationships_body,
    values_body,
};
use crate::output::{Output, write_line};
use crate::run;
use crate::session::SessionFile;
use crate::transport::{
    Api, MAX_RESPONSE_BYTES, endpoint, is_secure_credential_transport, raw_response, segment,
};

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

#[test]
fn auth_preferences_require_exactly_one_time_zone_choice() {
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
fn only_allows_plaintext_credential_transport_to_loopback() {
    for url in [
        "https://attricat.example.test",
        "http://localhost:3000",
        "http://127.0.0.1:3000",
        "http://[::1]:3000",
    ] {
        assert!(
            is_secure_credential_transport(&Url::parse(url).unwrap()),
            "{url}"
        );
    }
    assert!(!is_secure_credential_transport(
        &Url::parse("http://attricat.example.test").unwrap()
    ));
}

#[test]
fn converts_value_file_to_api_shape() {
    let source = r#"
values:
  - kind: scalar
    attribute_id: '00000000-0000-0000-0000-000000000001'
    value: Blue shirt
"#;
    let input: ValueFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        values_body(input, None).unwrap(),
        json!({
            "values": [{
                "kind": "scalar",
                "attribute_id": "00000000-0000-0000-0000-000000000001",
                "context_id": null,
                "value": "Blue shirt"
            }]
        })
    );
}

#[test]
fn converts_attribute_code_to_api_shape() {
    let source = r#"
values:
  - kind: relationship
    attribute_code: related_products
    target_record_id: '00000000-0000-0000-0000-000000000002'
"#;
    let input: ValueFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        values_body(input, None).unwrap(),
        json!({
            "values": [{
                "kind": "relationship",
                "attribute_code": "related_products",
                "context_id": null,
                "target_record_id": "00000000-0000-0000-0000-000000000002"
            }]
        })
    );
}

#[test]
fn keeps_unquoted_yaml_temporal_values_as_iso_strings() {
    let input: ValueFile = attricat_yaml::from_str(
        r#"
values:
  - kind: scalar
    attribute_code: available_on
    value: 2026-08-12
  - kind: scalar
    attribute_code: released_at
    value: 2026-08-12T14:30:00Z
"#,
    )
    .unwrap();
    assert_eq!(
        values_body(input, None).unwrap()["values"],
        json!([
            { "kind": "scalar", "attribute_code": "available_on", "context_id": null, "value": "2026-08-12" },
            { "kind": "scalar", "attribute_code": "released_at", "context_id": null, "value": "2026-08-12T14:30:00Z" }
        ])
    );
}

#[test]
fn converts_relationship_replacement_file_to_api_shape() {
    let source = r#"
relationships:
  - attribute_code: categories
    target_record_ids:
      - '00000000-0000-0000-0000-000000000002'
      - '00000000-0000-0000-0000-000000000003'
"#;
    let input: RelationshipFile = attricat_yaml::from_str(source).unwrap();
    assert_eq!(
        relationships_body(input, None).unwrap(),
        json!({
            "relationships": [{
                "attribute_code": "categories",
                "context_id": null,
                "target_record_ids": [
                    "00000000-0000-0000-0000-000000000002",
                    "00000000-0000-0000-0000-000000000003"
                ]
            }]
        })
    );
}

#[test]
fn combines_record_update_files_into_the_form_contract() {
    let values = tempfile::NamedTempFile::new().unwrap();
    fs::write(
        values.path(),
        "values:\n  - kind: scalar\n    attribute_code: title\n    value: Updated shirt\n",
    )
    .unwrap();
    let removals = tempfile::NamedTempFile::new().unwrap();
    fs::write(
        removals.path(),
        "remove_values:\n  - attribute_code: subtitle\n",
    )
    .unwrap();
    let context_id = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();

    assert_eq!(
        form_update_body(
            Some(&values.path().to_path_buf()),
            None,
            Some(&removals.path().to_path_buf()),
            Some(context_id),
        )
        .unwrap(),
        json!({
            "values": [{
                "kind": "scalar",
                "attribute_code": "title",
                "context_id": context_id,
                "value": "Updated shirt"
            }],
            "relationships": [],
            "remove_values": [{ "attribute_code": "subtitle", "context_id": context_id }]
        })
    );
}

#[test]
fn rejects_incompatible_value_fields_and_unknown_yaml_keys() {
    let relationship_with_value = r#"
values:
  - kind: relationship
    attribute_id: '00000000-0000-0000-0000-000000000001'
    target_record_id: '00000000-0000-0000-0000-000000000002'
    value: ignored before this validation
"#;
    let input: ValueFile = attricat_yaml::from_str(relationship_with_value).unwrap();
    assert!(matches!(values_body(input, None), Err(CliError::Input(_))));

    let conflicting_selectors = r#"
values:
  - kind: scalar
    attribute_id: '00000000-0000-0000-0000-000000000001'
    attribute_code: title
    value: Blue shirt
"#;
    let input: ValueFile = attricat_yaml::from_str(conflicting_selectors).unwrap();
    assert!(matches!(values_body(input, None), Err(CliError::Input(_))));
}

#[test]
fn preserves_base_path_and_encodes_dynamic_segments() {
    let server = Url::parse("https://example.test/attricat-api/").unwrap();
    let url = endpoint(&server, &format!("/contexts/{}", segment("en/GB?#"))).unwrap();
    assert_eq!(
        url.as_str(),
        "https://example.test/attricat-api/contexts/en%2FGB%3F%23"
    );
    // A path segment keeps `+` literal, so spaces must not become `+`.
    assert_eq!(segment("a b+c~d"), "a%20b%2Bc~d");
}

#[test]
fn explorer_links_need_the_web_apps_origin() {
    for web in ["https://app.example.test", "https://app.example.test/"] {
        assert_eq!(
            explorer_link(web, "view", "v1").unwrap().as_str(),
            "https://app.example.test/?view=v1"
        );
    }
    for web in [
        "https://example.test/attricat",
        "https://example.test/attricat/",
        "https://example.test/?tab=1",
        "https://example.test/#top",
    ] {
        assert!(
            matches!(explorer_link(web, "view", "v1"), Err(CliError::Input(_))),
            "{web}"
        );
    }
}

#[test]
fn rejects_dot_path_arguments_instead_of_resolving_them() {
    let server = Url::parse("https://example.test/api/").unwrap();
    for value in [".", ".."] {
        let path = format!("/workspace/secrets/{}", segment(value));
        assert!(
            matches!(endpoint(&server, &path), Err(CliError::Input(_))),
            "{value}"
        );
    }
    for value in ["...", ".hidden", "a..b"] {
        let path = format!("/workspace/secrets/{}?q=..", segment(value));
        assert!(endpoint(&server, &path).is_ok(), "{value}");
    }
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
fn json_input_errors_name_the_flag() {
    let error = json_object_input("[]", "--state").unwrap_err().to_string();
    assert_eq!(error, "--state must be a JSON object");
    let error = json_string_array_input("[1]", "--system-tags")
        .unwrap_err()
        .to_string();
    assert_eq!(error, "--system-tags must be a JSON array of strings");
}

#[test]
fn accepts_only_a_json_string_array_or_file_for_permissions() {
    assert_eq!(
        json_string_array_input("[\"records.read\"]", "--permissions").unwrap(),
        json!(["records.read"])
    );
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "[\"members.manage\"]").unwrap();
    assert_eq!(
        json_string_array_input(file.path().to_str().unwrap(), "--permissions").unwrap(),
        json!(["members.manage"])
    );
    assert!(json_string_array_input("not-json", "--permissions").is_err());
    assert!(
        json_string_array_input("{\"permission\": \"records.read\"}", "--permissions").is_err()
    );
    assert!(json_string_array_input("[\"records.read\", 1]", "--permissions").is_err());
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

#[test]
fn maps_api_errors_to_exit_code_four() {
    let error = CliError::Api {
        status: reqwest::StatusCode::UNPROCESSABLE_ENTITY.as_u16(),
        code: "invalid_input".to_owned(),
        message: "bad value".to_owned(),
        details: None,
    };
    assert_eq!(error.exit_code(), 4);
    assert_eq!(error.json()["error"]["status"], 422);
    assert!(error.json()["error"].get("details").is_none());
    let conflict = CliError::Api {
        status: reqwest::StatusCode::CONFLICT.as_u16(),
        code: "unique_key_conflict".to_owned(),
        message: "taken".to_owned(),
        details: Some(json!({ "conflicting_record_id": "e" })),
    };
    assert_eq!(
        conflict.json()["error"]["details"]["conflicting_record_id"],
        "e"
    );
}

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

#[test]
fn auth_commands_require_stdin_secrets_and_support_a_session_file() {
    assert!(
        Cli::try_parse_from([
            "acli",
            "--session-file",
            "session.json",
            "auth",
            "login",
            "workspace",
            "--email",
            "user@example.test",
            "--password-stdin",
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "auth",
            "password-reset-confirm",
            "--reset-token-stdin",
            "--password-stdin",
        ])
        .is_ok()
    );

    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_path_buf();
    SessionFile::save(&path, "session-secret".to_owned(), "csrf-secret".to_owned()).unwrap();
    let loaded = SessionFile::load(Some(&path)).unwrap().unwrap();
    assert_eq!(loaded.session, "session-secret");
    assert_eq!(loaded.csrf, "csrf-secret");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[tokio::test]
async fn raw_responses_are_bounded_before_buffering() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/large",
            axum::routing::get(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    "x".repeat(MAX_RESPONSE_BYTES + 1),
                )
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let response = Client::new()
        .get(format!("http://{address}/large"))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        raw_response(response).await,
        Err(CliError::ResponseTooLarge)
    ));
    server.abort();
}

#[tokio::test]
async fn failed_download_leaves_the_existing_output_unchanged() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/download",
            axum::routing::get(|| async {
                axum::response::Response::new(axum::body::Body::from_stream(
                    futures_util::stream::iter(vec![
                        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"partial")),
                        Err(std::io::Error::other("interrupted transfer")),
                    ]),
                ))
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("artifact.bin");
    fs::write(&output, "previous").unwrap();
    let result = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    )
    .download("/download", &output, None)
    .await;
    assert!(matches!(result, Err(CliError::Transport(_))));
    assert_eq!(fs::read_to_string(output).unwrap(), "previous");
    server.abort();
}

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

#[tokio::test]
async fn bearer_token_skips_a_saved_browser_session() {
    let session_file = tempfile::NamedTempFile::new().unwrap();
    fs::write(session_file.path(), "not JSON").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route(
                "/health",
                axum::routing::get(|| async { axum::Json(json!({ "status": "ok" })) }),
            ),
        )
        .await
        .unwrap()
    });

    let body = run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: Some("personal-token".to_owned()),
        token_stdin: false,
        session_file: Some(session_file.path().to_path_buf()),
        no_env: false,
        command: Command::Health { command: None },
    })
    .await
    .unwrap();
    assert_eq!(body, r#"{"status":"ok"}"#);
    server.abort();
}

#[tokio::test]
async fn forwards_http_json_without_reformatting() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            axum::Router::new().route(
                "/health",
                axum::routing::get(|| async { axum::Json(json!({ "status": "ok" })) }),
            ),
        )
        .await
        .unwrap()
    });

    let body = run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: None,
        token_stdin: false,
        session_file: None,
        no_env: false,
        command: Command::Health { command: None },
    })
    .await
    .unwrap();
    assert_eq!(body, r#"{"status":"ok"}"#);

    server.abort();
}

#[test]
fn stdin_secrets_need_exactly_one_non_empty_line_each() {
    assert_eq!(
        parse_stdin_lines("token\nsecret\n", ["reset token", "password"]).unwrap(),
        ["token".to_owned(), "secret".to_owned()]
    );
    let error = parse_stdin_lines("token\n\n", ["reset token", "password"]).unwrap_err();
    assert_eq!(error.to_string(), "password must be stdin line 2");
    assert!(parse_stdin_lines("a\nb\nc\n", ["reset token", "password"]).is_err());
}

/// Runs an `acli` command line against a server that answers every request
/// with `{method, path, query, body}` and returns that echo.
async fn echo(args: &[&str]) -> Value {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new().fallback(
        |method: axum::http::Method, uri: axum::http::Uri, body: axum::body::Bytes| async move {
            let body = serde_json::from_slice::<Value>(&body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
            axum::Json(json!({
                "method": method.as_str(),
                "path": uri.path(),
                "query": uri.query(),
                "body": body,
            }))
        },
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let url = format!("http://{address}");
    let mut command = vec!["acli", "--server", &url];
    command.extend_from_slice(args);
    let output = run(Cli::try_parse_from(command).unwrap()).await.unwrap();
    server.abort();
    serde_json::from_str(&output).unwrap()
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

#[test]
fn token_stdin_rejects_commands_that_also_read_stdin() {
    use clap::CommandFactory;

    let check = |args: &[&str]| {
        let matches = Cli::command().try_get_matches_from(args).unwrap();
        reject_shared_stdin(&matches)
    };
    let error = check(&[
        "acli",
        "--token-stdin",
        "extension",
        "secret",
        "set",
        "acme.erp",
        "token",
        "--value-stdin",
    ])
    .unwrap_err();
    assert!(matches!(&error, CliError::Input(_)));
    assert!(error.to_string().contains("--token-stdin"), "{error}");
    assert!(error.to_string().contains("--value-stdin"), "{error}");
    let error = check(&[
        "acli",
        "--token-stdin",
        "rule",
        "run-now",
        "00000000-0000-4000-8000-000000000001",
        "--idempotency-key",
        "check",
        "--dry-run",
        "--definition-stdin",
    ])
    .unwrap_err();
    assert!(error.to_string().contains("--definition-stdin"), "{error}");
    let error = check(&[
        "acli",
        "auth",
        "login",
        "acme",
        "--email",
        "a@example.com",
        "--password-stdin",
        "--token-stdin",
    ])
    .unwrap_err();
    assert!(error.to_string().contains("--password-stdin"), "{error}");
    let error = check(&[
        "acli",
        "--token-stdin",
        "rule",
        "validate",
        "--blueprint-id",
        "00000000-0000-4000-8000-000000000001",
        "--stdin",
    ]);
    assert!(error.is_err());
    check(&["acli", "--token-stdin", "extension", "list"]).unwrap();
    check(&[
        "acli",
        "auth",
        "login",
        "acme",
        "--email",
        "a@example.com",
        "--password-stdin",
    ])
    .unwrap();
}

#[test]
fn event_parser_frames_server_sent_events_across_chunks() {
    let mut parser = EventParser::default();
    assert!(parser.push(b": keep-alive\n\nid: 1\nevent: sta").is_empty());
    let events = parser.push(b"tus\ndata: {\"a\":\r\ndata: 1}\n\nevent: terminal\ndata: {}\n\n");
    assert_eq!(
        events,
        vec![
            ServerEvent {
                id: Some("1".to_owned()),
                event: Some("status".to_owned()),
                data: "{\"a\":\n1}".to_owned(),
            },
            ServerEvent {
                id: None,
                event: Some("terminal".to_owned()),
                data: "{}".to_owned()
            },
        ]
    );
}

#[tokio::test]
async fn agent_run_events_resume_after_the_last_event_until_terminal() {
    use std::sync::{Arc, Mutex};

    let resumed_after = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/agent/runs/{run_id}/events",
            axum::routing::get({
                let resumed_after = resumed_after.clone();
                move |headers: axum::http::HeaderMap| {
                    let resumed_after = resumed_after.clone();
                    async move {
                        let last = headers
                            .get("last-event-id")
                            .map(|value| value.to_str().unwrap().to_owned());
                        resumed_after.lock().unwrap().push(last.clone());
                        let body = match last {
                            None => "id: 7\nevent: status\ndata: {\"status\":\"running\"}\n\n",
                            Some(_) => {
                                "id: 8\nevent: terminal\ndata: {\"status\":\"completed\"}\n\n"
                            }
                        };
                        (
                            [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                            body,
                        )
                    }
                }
            }),
        )
        .route(
            "/agent/runs/{run_id}",
            axum::routing::get(|| async { axum::Json(json!({"status": "running"})) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    assert_eq!(
        follow_run(&api, Uuid::from_u128(1), None).await.unwrap(),
        ""
    );
    assert_eq!(
        *resumed_after.lock().unwrap(),
        vec![None, Some("7".to_owned())]
    );
    server.abort();
}

/// Serves fixed SSE bodies for one run's events, one per connection, and the
/// run itself with `run_status`, and returns the API pointed at it.
async fn sse_server(
    bodies: Vec<&'static str>,
    run_status: &'static str,
) -> (Api, tokio::task::JoinHandle<()>) {
    use std::sync::{Arc, Mutex};

    let bodies = Arc::new(Mutex::new(bodies.into_iter()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/agent/runs/{run_id}/events",
            axum::routing::get(move || {
                let body = bodies.lock().unwrap().next().expect("no further stream");
                async move {
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        body,
                    )
                }
            }),
        )
        .route(
            "/agent/runs/{run_id}",
            axum::routing::get(move || async move { axum::Json(json!({"status": run_status})) }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    (api, server)
}

#[tokio::test]
async fn agent_run_events_stop_when_a_finished_runs_stream_ends_without_terminal() {
    // The run's events were purged, or the stream resumed after its terminal
    // event: the server closes cleanly with nothing to send.
    let (api, server) = sse_server(vec![": keep-alive\n\n", ""], "completed").await;
    let followed = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        follow_run(&api, Uuid::from_u128(1), Some("8".to_owned())),
    )
    .await
    .expect("follow_run kept reconnecting");
    assert_eq!(followed.unwrap(), "");
    server.abort();
}

#[tokio::test]
async fn agent_run_events_print_a_failed_runs_error_event_and_continue_to_terminal() {
    let (api, server) = sse_server(vec![
        "id: 7\nevent: error\ndata: {\"type\":\"error\"}\n\nid: 8\nevent: terminal\ndata: {\"status\":\"failed\"}\n\n",
    ], "failed")
    .await;
    assert_eq!(
        follow_run(&api, Uuid::from_u128(1), None).await.unwrap(),
        ""
    );
    let (api2, server2) = sse_server(
        vec!["event: error\ndata: agent run event stream failed\n\n"],
        "running",
    )
    .await;
    assert!(matches!(
        follow_run(&api2, Uuid::from_u128(1), None).await,
        Err(CliError::Transport(message)) if message == "agent run event stream failed"
    ));
    server.abort();
    server2.abort();
}

#[test]
fn a_closed_stdout_ends_streamed_output_cleanly() {
    struct ClosedPipe;
    impl std::io::Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert_eq!(write_line(&mut ClosedPipe, "{}").unwrap(), Output::Closed);
    let mut open = Vec::new();
    assert_eq!(write_line(&mut open, "{}").unwrap(), Output::Open);
    assert_eq!(open, b"{}\n");
}

#[tokio::test]
async fn agent_commands_build_requests() {
    let id = "00000000-0000-4000-8000-000000000001";
    let sent = echo(&[
        "agent",
        "message",
        "send",
        id,
        "--content",
        "Fix titles",
        "--attachment-id",
        id,
    ])
    .await;
    assert_eq!(sent["path"], format!("/agent/conversations/{id}/messages"));
    assert_eq!(
        sent["body"],
        json!({ "content": "Fix titles", "attachment_ids": [id] })
    );
    let search = echo(&["agent", "conversation", "search", "--query", "linen shirts"]).await;
    assert_eq!(search["query"], "q=linen+shirts");
    let record = echo(&["agent", "conversation", "list", "--record-id", id]).await;
    assert_eq!(record["path"], "/agent/conversations/search");
    assert_eq!(record["query"], format!("record_id={id}"));
    let every = echo(&["agent", "conversation", "list", "--all"]).await;
    assert_eq!(every["query"], "scope=all");
    let approve = echo(&["agent", "approval", "approve", id]).await;
    assert_eq!(approve["path"], format!("/agent/tool-calls/{id}/approve"));
    let fill = echo(&[
        "agent",
        "smart-fill",
        "--record-id",
        id,
        "--default-context",
        "--content",
        "100% linen",
    ])
    .await;
    assert_eq!(
        fill["body"],
        json!({
            "record_id": id, "context_id": null, "is_default_context": true,
            "content": "100% linen", "conversation_id": null, "attachment_ids": [],
        })
    );
    assert!(
        Cli::try_parse_from([
            "acli",
            "agent",
            "conversation",
            "create",
            "--context-id",
            id
        ])
        .is_err()
    );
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

#[test]
fn new_extensions_have_a_valid_native_manifest() {
    use attricat_extension_manifest::extensions::{Manifest, RenderingMode, SUPPORTED_HOST_API};

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("native");
    crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
        .unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(target.join("manifest.json")).unwrap()).unwrap();
    manifest.validate(SUPPORTED_HOST_API).unwrap();
    assert!(
        manifest.ui.iter().all(
            |contribution| manifest.rendering_mode(contribution) == Some(RenderingMode::Native)
        )
    );
    for file in [
        "package.json",
        "pnpm-workspace.yaml",
        "vite.config.ts",
        "src/main.tsx",
        "src/Summary.test.tsx",
    ] {
        assert!(target.join(file).is_file(), "{file}");
    }
    // A local SDK checkout is linked, never published versions.
    let linked = directory.path().join("linked");
    crate::commands::extension::scaffold::scaffold(
        &linked,
        "acme.native",
        "Acme",
        Some(std::path::Path::new("/sdk")),
        false,
    )
    .unwrap();
    let package: Value =
        serde_json::from_slice(&fs::read(linked.join("package.json")).unwrap()).unwrap();
    assert_eq!(
        package["dependencies"]["@attricat/extension"],
        "link:/sdk/packages/extension"
    );
    // Never into a directory that already holds files.
    assert!(
        crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
            .is_err()
    );
    assert!(
        crate::commands::extension::scaffold::scaffold(
            &directory.path().join("bad"),
            "a b",
            "Acme",
            None,
            false
        )
        .is_err()
    );
    // The npm registry has no SDK, so new extensions pin its release tarballs.
    let package: Value =
        serde_json::from_slice(&fs::read(target.join("package.json")).unwrap()).unwrap();
    assert!(
        package["dependencies"]["@attricat/extension"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/attricat/attricat-extension-sdk/releases/download/")
    );
}

#[test]
fn the_command_line_definition_is_consistent() {
    // Clap reports a subcommand argument that clashes with a global one only
    // at run time, when the command is used.
    use clap::CommandFactory;
    crate::cli::Cli::command().debug_assert();
}

#[test]
fn new_extensions_with_a_server_have_a_valid_manifest() {
    use attricat_extension_manifest::extensions::{
        ActionInvocation, ArtifactKind, Manifest, SUPPORTED_HOST_API,
    };

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("full");
    crate::commands::extension::scaffold::scaffold(&target, "acme.full", "Acme", None, true)
        .unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(target.join("manifest.json")).unwrap()).unwrap();
    manifest.validate(SUPPORTED_HOST_API).unwrap();
    assert!(
        manifest
            .artifacts
            .iter()
            .any(|artifact| artifact.kind == ArtifactKind::ServerWasm)
    );
    // Panels cannot call commands, so an action must reach the template's own.
    assert!(manifest.ui.iter().any(|contribution| {
        contribution.invoke == Some(ActionInvocation::Command("ping".into()))
    }));
    for file in [
        "server/Cargo.toml",
        "server/src/lib.rs",
        "server/wit/attricat-host-1.1.0.wit",
    ] {
        assert!(target.join(file).is_file(), "{file}");
    }
}

#[test]
fn validate_reports_manifest_and_missing_file_problems() {
    use crate::commands::extension::validate::validate;

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("native");
    crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
        .unwrap();
    // Declared build outputs do not exist yet.
    assert!(
        validate(&target)
            .unwrap_err()
            .to_string()
            .contains("dist/ui.js")
    );
    fs::create_dir_all(target.join("dist")).unwrap();
    fs::write(target.join("dist/ui.js"), "// built").unwrap();
    fs::write(
        target.join("dist/ui.js.build.json"),
        r#"{"ui_kit":"1.0.0"}"#,
    )
    .unwrap();
    let report: Value = serde_json::from_str(&validate(&target).unwrap()).unwrap();
    assert_eq!(report["extension_id"], "acme.native");
    // The manifest goes through the host's own parser, so a typo is caught.
    let manifest = fs::read_to_string(target.join("manifest.json")).unwrap();
    fs::write(
        target.join("manifest.json"),
        manifest.replace("\"permissions\"", "\"permission\""),
    )
    .unwrap();
    assert!(validate(&target).is_err());
    assert!(validate(&directory.path().join("notes.txt")).is_err());
}

#[tokio::test]
async fn extension_dev_swaps_the_built_bundle() {
    use std::sync::{Arc, Mutex};

    let received = Arc::new(Mutex::new(None));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let received = received.clone();
        async move {
            let app = axum::Router::new().route(
                "/extensions/{extension_id}/dev-artifact",
                axum::routing::put(
                    move |axum::extract::Path(extension_id): axum::extract::Path<String>,
                          headers: axum::http::HeaderMap,
                          body: axum::body::Bytes| {
                        let received = received.clone();
                        async move {
                            *received.lock().unwrap() = Some((
                                extension_id,
                                headers[axum::http::header::CONTENT_TYPE]
                                    .to_str()
                                    .unwrap()
                                    .to_owned(),
                                body.to_vec(),
                            ));
                            axum::http::StatusCode::NO_CONTENT
                        }
                    },
                ),
            );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let directory = tempfile::tempdir().unwrap();
    let bundle = directory.path().join("ui.js");
    run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: None,
        token_stdin: false,
        session_file: None,
        no_env: false,
        command: Command::Extension {
            command: crate::commands::extension::ExtensionCommand::Dev {
                extension_id: "acme.native".into(),
                bundle: Some(bundle.clone()),
                component: None,
                build: Some(format!(
                    "printf 'export const built = 1;' > '{}'",
                    bundle.display()
                )),
                watch: vec![],
                once: true,
            },
        },
    })
    .await
    .unwrap();
    assert_eq!(
        received.lock().unwrap().take().unwrap(),
        (
            "acme.native".to_owned(),
            "text/javascript".to_owned(),
            b"export const built = 1;".to_vec()
        )
    );
    server.abort();
}

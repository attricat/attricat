//! Pulling blueprint definitions into files.

use super::*;
use crate::commands::blueprint::{ListedBlueprint, PullChange, plan_pull, pull_summary};

fn listed(code: &str, definition: &str) -> ListedBlueprint {
    ListedBlueprint {
        code: code.to_owned(),
        version: 2,
        status: "published".to_owned(),
        definition: definition.to_owned(),
    }
}

#[test]
fn pull_plans_created_updated_and_unchanged_files() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("same.yaml"), "code: same\n").unwrap();
    fs::write(directory.path().join("edited.yaml"), "code: old\n").unwrap();
    let blueprints = [
        listed("same", "code: same\n"),
        listed("new", "code: new\n# kept\n"),
        listed("edited", "code: edited\n"),
    ];

    let entries = plan_pull(&blueprints, &[], directory.path()).unwrap();
    let changes: Vec<_> = entries
        .iter()
        .map(|entry| (entry.blueprint.code.as_str(), entry.change))
        .collect();
    assert_eq!(
        changes,
        [
            ("edited", PullChange::Updated),
            ("new", PullChange::Created),
            ("same", PullChange::Unchanged),
        ]
    );
    assert_eq!(entries[1].path, directory.path().join("new.yaml"));

    let summary: Value =
        serde_json::from_str(&pull_summary(&entries, directory.path(), true)).unwrap();
    assert_eq!(summary["changed"], json!(2));
    assert_eq!(summary["blueprints"][0]["change"], json!("updated"));
    assert_eq!(summary["blueprints"][0]["version"], json!(2));
}

#[test]
fn pull_selects_codes_and_rejects_unknown_ones() {
    let directory = tempfile::tempdir().unwrap();
    let blueprints = [listed("product", "a"), listed("category", "b")];
    let entries = plan_pull(&blueprints, &["category".to_owned()], directory.path()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].blueprint.code, "category");

    let error = plan_pull(&blueprints, &["missing".to_owned()], directory.path()).unwrap_err();
    assert!(matches!(error, CliError::Input(message) if message.contains("missing")));
}

#[test]
fn pull_refuses_codes_that_would_leave_the_directory() {
    let directory = tempfile::tempdir().unwrap();
    for code in ["../escape", "a/b", ""] {
        let blueprints = [listed(code, "x")];
        assert!(matches!(
            plan_pull(&blueprints, &[], directory.path()),
            Err(CliError::InvalidResponse)
        ));
    }
}

#[test]
fn pull_check_failures_keep_their_summary_on_standard_output() {
    let error = CliError::Differs {
        summary: "{}".to_owned(),
    };
    assert_eq!(error.exit_code(), 7);
    assert_eq!(error.output(), Some("{}"));
    assert_eq!(error.json()["error"]["code"], json!("files_differ"));
}

#[test]
fn parses_blueprint_pull_options() {
    let cli = Cli::try_parse_from([
        "acli",
        "blueprint",
        "pull",
        "--dir",
        "catalog/blueprints",
        "--code",
        "product",
        "--code",
        "category",
        "--include-drafts",
        "--check",
    ])
    .unwrap();
    let Command::Blueprint {
        command:
            crate::commands::blueprint::BlueprintCommand::Pull {
                dir,
                codes,
                include_drafts,
                check,
            },
    } = cli.command
    else {
        panic!("expected blueprint pull");
    };
    assert_eq!(dir, PathBuf::from("catalog/blueprints"));
    assert_eq!(codes, ["product", "category"]);
    assert!(include_drafts && check);
}

#[tokio::test]
async fn archives_restores_and_lists_archived_blueprints() {
    let id = "00000000-0000-4000-8000-000000000001";
    let archived = echo(&["blueprint", "archive", id]).await;
    assert_eq!(archived["method"], "POST");
    assert_eq!(archived["path"], format!("/blueprints/{id}/archive"));
    let restored = echo(&["blueprint", "restore", id]).await;
    assert_eq!(restored["method"], "POST");
    assert_eq!(restored["path"], format!("/blueprints/{id}/restore"));
    let listed = echo(&["blueprint", "list", "--include-archived"]).await;
    assert_eq!(listed["path"], "/blueprints");
    assert_eq!(listed["query"], "include_archived=true");
    assert_eq!(echo(&["blueprint", "list"]).await["query"], Value::Null);
}

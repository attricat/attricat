//! Every SQL statement on a workspace table constrains `workspace_id`.
//!
//! Workspaces are the tenant boundary, and only repository code enforces it:
//! there is no row-level security behind it. The gate test reads the tables
//! that have a `workspace_id` column from the migrated database, so a new
//! table is covered as soon as its migration exists, and then reads every SQL
//! statement in the Rust sources. A statement that may not carry the filter
//! names its reason in a `// no-workspace-filter: <reason>` comment directly
//! above its SQL text. See `docs/database.md#workspace-filters`.

mod scanner;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use scanner::{EXEMPTION_MARKER, HOW_TO_FIX, Problem, Report, scan, scan_source};
use sqlx::PgPool;

/// The source trees that issue SQL, relative to the repository root.
const SOURCE_ROOTS: &[&str] = &["crates", "apps/api/src"];

/// Fewer statements than this means the scanner stopped recognising SQL, not
/// that the code base shrank.
const MIN_EXPECTED_STATEMENTS: usize = 1_000;

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

async fn workspace_tables(pool: &PgPool) -> BTreeSet<String> {
    sqlx::query_scalar(
        "SELECT DISTINCT table_name::text FROM information_schema.columns \
         WHERE table_schema = current_schema() AND column_name = 'workspace_id'",
    )
    .fetch_all(pool)
    .await
    .expect("workspace tables")
    .into_iter()
    .collect()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn every_statement_on_a_workspace_table_filters_by_workspace(pool: PgPool) {
    let tables = workspace_tables(&pool).await;
    for expected in ["records", "attribute_values", "tasks", "files"] {
        assert!(
            tables.contains(expected),
            "`{expected}` should have a workspace_id column; found {tables:?}"
        );
    }
    let Report {
        findings,
        statements,
        workspace_statements,
        exempt_statements,
    } = scan(&repository_root(), SOURCE_ROOTS, &tables);
    assert!(
        statements >= MIN_EXPECTED_STATEMENTS,
        "read only {statements} SQL statements in {SOURCE_ROOTS:?}; the scanner no longer \
         recognises how this code base writes SQL"
    );
    eprintln!(
        "{workspace_statements} of {statements} SQL statements use a workspace table; \
         {exempt_statements} of them are exempt"
    );
    if !findings.is_empty() {
        let list = findings
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "{} SQL statement(s) need attention:\n\n{list}\n\n{HOW_TO_FIX}",
            findings.len()
        );
    }
}

// The scanner's own behavior, on small sources.

fn tables() -> BTreeSet<String> {
    ["records", "attribute_values", "tasks"]
        .into_iter()
        .map(String::from)
        .collect()
}

fn problems(source: &str) -> Vec<Problem> {
    let mut report = Report::default();
    scan_source(Path::new("example.rs"), source, &tables(), &mut report);
    report
        .findings
        .into_iter()
        .map(|finding| finding.problem)
        .collect()
}

fn unfiltered(tables: &[&str]) -> Problem {
    Problem::Unfiltered {
        tables: tables.iter().map(|table| table.to_string()).collect(),
    }
}

#[test]
fn a_statement_without_the_workspace_is_reported() {
    assert_eq!(
        problems(r#"sqlx::query("SELECT id FROM records WHERE id = $1")"#),
        [unfiltered(&["records"])]
    );
    assert_eq!(
        problems(r#"sqlx::query("DELETE FROM attribute_values WHERE record_id = $1")"#),
        [unfiltered(&["attribute_values"])]
    );
}

#[test]
fn a_workspace_filter_satisfies_the_check() {
    for sql in [
        "SELECT id FROM records WHERE id = $1 AND workspace_id = $2",
        "SELECT r.id FROM records r WHERE r.workspace_id = $1",
        "UPDATE records SET updated_at = now() WHERE workspace_id = $1 AND id = $2",
        "SELECT v.id FROM attribute_values v JOIN records r ON r.id = v.record_id AND r.workspace_id = $1",
        "SELECT id FROM records WHERE id IN (SELECT record_id FROM attribute_values WHERE workspace_id = $1)",
        "SELECT id FROM records WHERE context_id IS NOT DISTINCT FROM $2 AND workspace_id = $1",
    ] {
        assert_eq!(problems(&format!("sqlx::query({sql:?})")), [], "{sql}");
    }
}

#[test]
fn an_insert_that_sets_the_workspace_satisfies_the_check() {
    assert_eq!(
        problems(r#"sqlx::query("INSERT INTO records (id, workspace_id) VALUES ($1, $2)")"#),
        []
    );
    assert_eq!(
        problems(r#"sqlx::query("INSERT INTO tasks AS t (id, workspace_id) VALUES ($1, $2)")"#),
        []
    );
    assert_eq!(
        problems(r#"sqlx::query("INSERT INTO records (id) VALUES ($1)")"#),
        [unfiltered(&["records"])]
    );
}

#[test]
fn reading_or_equating_the_workspace_is_not_a_filter() {
    // Selecting the column, setting it, or matching two rows' workspaces does
    // not say which workspace the statement may touch.
    for sql in [
        "SELECT workspace_id FROM records WHERE id = $1",
        "UPDATE records SET workspace_id = $2 WHERE id = $1",
        "SELECT r.id FROM records r JOIN tasks t ON t.workspace_id = r.workspace_id WHERE r.id = $1",
        "SELECT r.id FROM records r JOIN tasks t USING (workspace_id) WHERE r.id = $1",
        "SELECT r.id FROM records r JOIN workspaces w ON w.id = r.workspace_id WHERE r.id = $1",
        "SELECT id FROM records WHERE id = $1 ORDER BY workspace_id",
    ] {
        assert_eq!(
            problems(&format!("sqlx::query({sql:?})")).len(),
            1,
            "{sql} should be reported"
        );
    }
}

#[test]
fn tables_without_a_workspace_and_prose_are_ignored() {
    assert_eq!(
        problems(r#"sqlx::query("SELECT id FROM users WHERE id = $1")"#),
        []
    );
    assert_eq!(
        problems(r#"let message = "Select a record from the records list";"#),
        []
    );
}

#[test]
fn an_exemption_with_a_reason_accepts_the_statement_below_it() {
    let source = r#"
        // no-workspace-filter: maintenance purges rows of every workspace
        let rows = sqlx::query_as(
            "DELETE FROM tasks WHERE status = 'succeeded'",
        );
        let other = sqlx::query(
            // no-workspace-filter: fenced by the lease token of a claimed task
            "UPDATE tasks SET lease_until = now() WHERE id = $1 AND lease_token = $2",
        );
    "#;
    assert_eq!(problems(source), []);
}

#[test]
fn an_exemption_covers_only_the_next_statement() {
    let source = r#"
        // no-workspace-filter: maintenance purges rows of every workspace
        sqlx::query("DELETE FROM tasks WHERE status = 'succeeded'");
        sqlx::query("DELETE FROM records WHERE id = $1");
    "#;
    assert_eq!(problems(source), [unfiltered(&["records"])]);
}

#[test]
fn exemptions_must_be_needed_placed_and_explained() {
    assert_eq!(
        problems(
            r#"
            // no-workspace-filter: maintenance purges rows of every workspace
            sqlx::query("DELETE FROM records WHERE workspace_id = $1");
            "#
        ),
        [Problem::NeedlessExemption]
    );
    assert_eq!(
        problems(
            r#"
            // no-workspace-filter: maintenance purges rows of every workspace
            let limit = 10;
            "#
        ),
        [Problem::StrayExemption]
    );
    assert_eq!(
        problems(
            r#"
            // no-workspace-filter: safe
            sqlx::query("DELETE FROM records WHERE id = $1");
            "#
        ),
        [Problem::MissingReason]
    );
}

#[test]
fn interpolated_fragments_count_where_they_are_used() {
    let filtered = r#"
        const FILTER: &str = "r.workspace_id = $1 AND r.deleted_at IS NULL";
        fn page() {
            sqlx::query(&format!("SELECT r.id FROM records r WHERE {FILTER} LIMIT $2"));
        }
    "#;
    assert_eq!(problems(filtered), []);
    let unfiltered_fragment = r#"
        const FILTER: &str = "r.deleted_at IS NULL";
        fn page() {
            sqlx::query(&format!("SELECT r.id FROM records r WHERE {FILTER} LIMIT $2"));
        }
    "#;
    assert_eq!(problems(unfiltered_fragment), [unfiltered(&["records"])]);
    // A statement constant the code also runs directly is checked on its own.
    let base = r#"
        const BASE: &str = "SELECT r.id FROM records r";
        fn page() {
            sqlx::query(BASE);
            sqlx::query(&format!("{BASE} WHERE r.workspace_id = $1"));
        }
    "#;
    assert_eq!(problems(base), [unfiltered(&["records"])]);
}

#[test]
fn test_modules_are_not_scanned() {
    let source = r#"
        fn real() {}

        #[cfg(test)]
        mod tests {
            fn setup() {
                sqlx::query("DELETE FROM records");
            }
        }

        fn after() {
            sqlx::query("DELETE FROM tasks WHERE id = $1");
        }
    "#;
    assert_eq!(problems(source), [unfiltered(&["tasks"])]);
}

#[test]
fn the_failure_message_says_what_to_do() {
    let mut report = Report::default();
    scan_source(
        Path::new("crates/example.rs"),
        "\n\nsqlx::query(\"SELECT id FROM records WHERE id = $1\")",
        &tables(),
        &mut report,
    );
    let message = report.findings[0].to_string();
    assert!(message.starts_with("crates/example.rs:3: "), "{message}");
    assert!(message.contains("`records`"), "{message}");
    assert!(HOW_TO_FIX.contains(EXEMPTION_MARKER));
    assert!(HOW_TO_FIX.contains("docs/database.md#workspace-filters"));
}

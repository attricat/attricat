//! The operator installs a pack with every kind of step, including saved
//! searches, which need a person to own them although no person installs.

use crate::{
    operator_solution_packs::{
        CatalogDir, OPERATOR_SECRET, finished, install, operator, start_with,
    },
    operator_workspaces::{
        complete_onboarding, get_json, put_workspace, replace_invitation, workspace_body,
    },
    solution_pack_seeds::{
        CATEGORY_BLUEPRINT, DOCUMENT_BLUEPRINT, EU_CONTEXT, NAME_RULE, PDF_BYTES, PL_CONTEXT,
        PRODUCT_BLUEPRINT, REVIEW_WORKFLOW, UNNAMED_SEARCH, archive, dependent_archive, digest,
        manifest, resource,
    },
    support::*,
    workspace_isolation::second_workspace,
};
use std::sync::Arc;

use api::http::{AppState, OperatorToken};
use reqwest::Method;

const FULL_PACK: &str = "attricat.full";
const DEPENDENT_PACK: &str = "attricat.shop";
const FIRST_OWNER: &str = "first-owner@example.test";
const SECOND_OWNER: &str = "second-owner@example.test";
const CHECK_RUN_POLLS: usize = 100;
const CHECK_RUN_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);
const LOGO: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8"/></svg>"#;

/// A pack with every kind of step: blueprints, a presentation asset, Explore
/// navigation and a lexicon, contexts with a publication channel, a rule, a
/// workflow, a saved search, sample records with a file, and checks.
fn full_archive() -> Vec<u8> {
    let navigation = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "explore_navigation",
        "entries": [{"blueprint": "blueprints/product"}],
    }))
    .unwrap();
    let lexicon = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "lexicon",
        "languages": [{"language": "pl", "entries": [{"key": "Product", "text": "Produkt"}]}],
    }))
    .unwrap();
    let sample = serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "solution_pack_sample_data",
        "classification": "synthetic",
        "records": [{
            "key": "sample-records/spec",
            "blueprint": "blueprints/document",
            "facts": [
                {"attribute": "blueprints/document/attributes/title", "value": "Sample specification"},
                {"attribute": "blueprints/document/attributes/summary", "value": "EU summary", "context": "contexts/eu"}
            ],
            "relationships": [],
            "files": [{
                "attribute": "blueprints/document/attributes/evidence",
                "files": [{"path": "sample-data/files/spec.pdf", "filename": "Specification.pdf", "media_type": "application/pdf"}]
            }]
        }]
    }))
    .unwrap();
    let checks = serde_json::to_vec(&json!({
        "format_version": 1,
        "checks": [
            {"key": "checks/published", "title": "Published", "predicate": {"type": "blueprint_published", "blueprint": "blueprints/product"}},
            {"key": "checks/navigation", "title": "Navigation", "predicate": {"type": "explore_navigation_entry_present", "blueprint": "blueprints/product"}}
        ]
    }))
    .unwrap();
    let mut manifest = manifest(FULL_PACK, "1.0.0");
    manifest["resources"] = json!({
        "blueprints": [
            resource("blueprints/product", "blueprints/product.yaml", PRODUCT_BLUEPRINT),
            resource("blueprints/category", "blueprints/category.yaml", CATEGORY_BLUEPRINT),
            resource("blueprints/document", "blueprints/document.yaml", DOCUMENT_BLUEPRINT),
        ],
        "presentation_assets": [{
            "key": "assets/logo", "path": "assets/logo.svg", "required": true,
            "purpose": "logo", "media_type": "image/svg+xml", "sha256": digest(LOGO),
        }],
        "workspace_settings": [
            resource("workspace/explore-navigation", "workspace/explore-navigation.json", &navigation),
            resource("workspace/lexicon", "workspace/lexicon.json", &lexicon),
        ],
        "contexts": [
            resource("contexts/eu", "contexts/eu.json", EU_CONTEXT),
            resource("contexts/pl", "contexts/pl.json", PL_CONTEXT),
        ],
        "rules": [resource("rules/name-required", "rules/name-required.yaml", NAME_RULE)],
        "workflows": [resource("workflows/mark-reviewed", "workflows/mark-reviewed.yaml", REVIEW_WORKFLOW)],
        "saved_searches": [resource("saved-searches/unnamed", "saved-searches/unnamed.json", UNNAMED_SEARCH)],
        "sample_data": {
            "key": "sample-data/default",
            "path": "sample-data/sample-data.json",
            "sha256": digest(&sample),
            "files": [{"path": "sample-data/files/spec.pdf", "sha256": digest(PDF_BYTES)}]
        },
    });
    manifest["checks"] = json!({"path": "checks/checks.json", "sha256": digest(&checks)});
    archive(
        &manifest,
        &[
            ("blueprints/product.yaml", PRODUCT_BLUEPRINT),
            ("blueprints/category.yaml", CATEGORY_BLUEPRINT),
            ("blueprints/document.yaml", DOCUMENT_BLUEPRINT),
            ("assets/logo.svg", LOGO),
            ("workspace/explore-navigation.json", &navigation),
            ("workspace/lexicon.json", &lexicon),
            ("contexts/eu.json", EU_CONTEXT),
            ("contexts/pl.json", PL_CONTEXT),
            ("rules/name-required.yaml", NAME_RULE),
            ("workflows/mark-reviewed.yaml", REVIEW_WORKFLOW),
            ("saved-searches/unnamed.json", UNNAMED_SEARCH),
            ("sample-data/sample-data.json", &sample),
            ("sample-data/files/spec.pdf", PDF_BYTES),
            ("checks/checks.json", &checks),
        ],
    )
}

fn catalog_dir() -> CatalogDir {
    CatalogDir::with_archives(&[
        ("full.tar.zst", "full", ["Full", "Pełny"], full_archive()),
        (
            "shop.tar.zst",
            "shop",
            ["Shop", "Sklep"],
            dependent_archive(">=1.0.0, <2.0.0"),
        ),
    ])
}

/// Installs the full pack with its sample data and waits for the result.
async fn install_full_pack(base: &str, workspace: Uuid) -> Value {
    let started = install(base, workspace, FULL_PACK, true).await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started: Value = started.json().await.unwrap();
    finished(base, workspace, started["id"].as_str().unwrap()).await
}

/// Every step kind of the full pack, and how many of each it applied.
async fn applied_step_kinds(pool: &PgPool, workspace: Uuid) -> Vec<(String, i64)> {
    sqlx::query_as(
        "SELECT resource_kind, count(*) FROM solution_pack_application_steps WHERE workspace_id = $1 AND state = 'completed' GROUP BY resource_kind ORDER BY resource_kind",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The workspace's saved searches as `(owner, visibility, name)`.
async fn saved_searches(pool: &PgPool, workspace: Uuid) -> Vec<(Uuid, String, Option<String>)> {
    sqlx::query_as(
        "SELECT owner_user_id, visibility, name FROM saved_views WHERE workspace_id = $1 AND deleted_at IS NULL",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn user_id(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn assert_completed(done: &Value) {
    assert_eq!(done["state"], "completed", "{done}");
    assert_eq!(done["errors"], json!([]), "{done}");
    assert_eq!(done["steps"]["failed"], 0);
    assert_eq!(done["steps"]["completed"], done["steps"]["total"]);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_install_before_the_owner_joins_applies_every_step_kind(pool: PgPool) {
    let mail = Arc::new(TestMailDelivery::default());
    let catalog = catalog_dir();
    let offered = catalog.catalog();
    let (base, server) =
        start_configured_session_server(pool.clone(), mail.clone(), move |state: &mut AppState| {
            state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
            state.solution_pack_catalog = offered;
        })
        .await;
    let workspace = Uuid::new_v4();
    let created = put_workspace(
        &base,
        workspace,
        &workspace_body("full.example", FIRST_OWNER),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let done = install_full_pack(&base, workspace).await;
    assert_completed(&done);
    let kinds = applied_step_kinds(&pool, workspace).await;
    let kinds: Vec<&str> = kinds.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "blueprint",
            "context",
            "presentation_asset",
            "publication_channel",
            "rule",
            "sample_record",
            "saved_search",
            "workflow",
            "workspace_setting",
        ]
    );

    // No one has joined yet: the search belongs to the person invited to
    // become the owner, and is shared with the workspace as when a member
    // installs the pack.
    let first_owner = user_id(&pool, FIRST_OWNER).await;
    assert_eq!(
        saved_searches(&pool, workspace).await,
        [(
            first_owner,
            "workspace".to_owned(),
            Some("Unnamed products".to_owned())
        )]
    );
    // Every write, the saved search included, is the operator's.
    let member_actions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND actor_user_id IS NOT NULL",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(member_actions, 0);
    // The informational check run follows the completed application.
    let mut check_run_actor = None;
    for _ in 0..CHECK_RUN_POLLS {
        check_run_actor = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT actor_user_id FROM solution_pack_check_runs WHERE workspace_id = $1",
        )
        .bind(workspace)
        .fetch_optional(&pool)
        .await
        .unwrap();
        if check_run_actor.is_some() {
            break;
        }
        tokio::time::sleep(CHECK_RUN_POLL_INTERVAL).await;
    }
    assert_eq!(check_run_actor, Some(None), "no check run was recorded");

    // The invitation goes to someone else: the search follows it.
    let replaced =
        replace_invitation(&base, workspace, &json!({ "owner_email": SECOND_OWNER })).await;
    assert_eq!(replaced.status(), StatusCode::OK);
    let second_owner = user_id(&pool, SECOND_OWNER).await;
    assert_eq!(saved_searches(&pool, workspace).await[0].0, second_owner);
    let handed_over: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events WHERE workspace_id = $1 AND action = 'workspace.owner_invitation.create' ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(handed_over["saved_searches_handed_over"], 1);
    assert_eq!(handed_over["actor"], "operator");

    // The owner finds it among the workspace's searches and, as its owner,
    // can delete it.
    let (cookie, csrf) = complete_onboarding(&base, &mail, SECOND_OWNER).await;
    let listed = get_json(&base, "/saved-views", &cookie).await;
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["owner_user_id"], second_owner.to_string());
    assert_eq!(listed[0]["visibility"], "workspace");
    let deleted = Client::new()
        .delete(format!(
            "{base}/saved-views/{}",
            listed[0]["id"].as_str().unwrap()
        ))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", &csrf)
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    // With an owner in place, a new invitation hands nothing over.
    assert_eq!(
        replace_invitation(&base, workspace, &json!({ "owner_email": FIRST_OWNER }))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_install_gives_saved_searches_to_the_active_owner(pool: PgPool) {
    let (base, server, _directory) = start_with(&pool, catalog_dir()).await;
    let workspace = second_workspace(&pool).await;
    let before = saved_searches(&pool, bootstrap_workspace_id()).await;

    assert_completed(&install_full_pack(&base, workspace).await);
    assert_eq!(
        saved_searches(&pool, workspace).await,
        [(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            "workspace".to_owned(),
            Some("Unnamed products".to_owned())
        )]
    );
    // The owner's other workspace is untouched.
    assert_eq!(
        saved_searches(&pool, bootstrap_workspace_id()).await,
        before
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_catalog_names_the_packs_a_pack_needs_first(pool: PgPool) {
    let (base, server, _directory) = start_with(&pool, catalog_dir()).await;
    let catalog: Value = operator(&base, Method::GET, "solution-packs/catalog", None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(catalog[0]["id"], FULL_PACK);
    assert_eq!(catalog[0]["prerequisites"], json!([]));
    assert_eq!(catalog[1]["id"], DEPENDENT_PACK);
    assert_eq!(
        catalog[1]["prerequisites"],
        json!([{"id": "attricat.base", "version": ">=1.0.0, <2.0.0"}])
    );

    // Such a pack cannot be installed into a new workspace on its own.
    let workspace = second_workspace(&pool).await;
    let blocked = install(&base, workspace, DEPENDENT_PACK, false).await;
    assert_eq!(blocked.status(), StatusCode::CONFLICT);
    let blocked: Value = blocked.json().await.unwrap();
    assert_eq!(blocked["error"]["code"], "solution_pack_install_blocked");
    assert_eq!(
        blocked["error"]["details"]["findings"]["conflicts"][0]["reason_code"],
        "prerequisite_missing"
    );
    server.abort();
}

/// Built pack archives, from `ATTRICAT_SOLUTION_PACK_ARCHIVES` and the
/// directories below it, by file name.
fn pack_archives() -> Vec<(String, Vec<u8>)> {
    fn collect(directory: &std::path::Path, found: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, found);
            } else if let Some(name) = path.file_name().and_then(|name| name.to_str())
                && name.ends_with(".tar.zst")
            {
                found.push((name.to_owned(), std::fs::read(&path).unwrap()));
            }
        }
    }
    let directory = std::env::var("ATTRICAT_SOLUTION_PACK_ARCHIVES")
        .expect("set ATTRICAT_SOLUTION_PACK_ARCHIVES to a directory of built pack archives");
    let mut found = Vec::new();
    collect(std::path::Path::new(&directory), &mut found);
    found.sort();
    assert!(!found.is_empty(), "no .tar.zst archives below {directory}");
    found
}

/// Installs each built pack that needs no other pack and no extension into
/// a new workspace, as a control plane would at signup, with its sample data.
/// Opt-in, because the packs are published outside this repository:
/// `ATTRICAT_SOLUTION_PACK_ARCHIVES=<dir> cargo test -p api --test integration
/// operator_installs_built_packs -- --ignored`.
#[ignore = "needs ATTRICAT_SOLUTION_PACK_ARCHIVES"]
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operator_installs_built_packs(pool: PgPool) {
    let archives = pack_archives()
        .into_iter()
        .enumerate()
        .map(|(index, (file, archive))| (file, format!("pack{index}"), archive))
        .collect::<Vec<_>>();
    let directory = CatalogDir::with_archives(
        &archives
            .iter()
            .map(|(file, prefix, archive)| {
                (
                    file.as_str(),
                    prefix.as_str(),
                    ["Pack", "Pakiet"],
                    archive.clone(),
                )
            })
            .collect::<Vec<_>>(),
    );
    let offered = directory.catalog();
    let mail = Arc::new(TestMailDelivery::default());
    let (base, server) =
        start_configured_session_server(pool.clone(), mail, move |state: &mut AppState| {
            state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
            state.solution_pack_catalog = offered;
        })
        .await;
    let catalog: Value = operator(&base, Method::GET, "solution-packs/catalog", None)
        .await
        .json()
        .await
        .unwrap();
    let mut installed = Vec::new();
    for (index, pack) in catalog.as_array().unwrap().iter().enumerate() {
        let pack_id = pack["id"].as_str().unwrap();
        if !pack["prerequisites"].as_array().unwrap().is_empty() {
            eprintln!("{pack_id}: skipped, needs {}", pack["prerequisites"]);
            continue;
        }
        let workspace = Uuid::new_v4();
        let owner = format!("owner{index}@example.test");
        let created = put_workspace(
            &base,
            workspace,
            &workspace_body(&format!("pack{index}.example"), &owner),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let started = install(&base, workspace, pack_id, pack["sample_data"] == true).await;
        if started.status() != StatusCode::CREATED {
            let refusal: Value = started.json().await.unwrap();
            let blocked_by_extension =
                refusal["error"]["details"]["findings"]["extension_requirements"]
                    .as_array()
                    .is_some_and(|blocked| !blocked.is_empty());
            assert!(blocked_by_extension, "{pack_id}: {refusal}");
            eprintln!("{pack_id}: skipped, needs an extension this test has no registry for");
            continue;
        }
        let started: Value = started.json().await.unwrap();
        let done = finished(&base, workspace, started["id"].as_str().unwrap()).await;
        assert_eq!(done["state"], "completed", "{pack_id}: {done}");
        assert_eq!(done["errors"], json!([]), "{pack_id}: {done}");
        let owner = user_id(&pool, &owner).await;
        let searches = saved_searches(&pool, workspace).await;
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM solution_pack_application_steps WHERE workspace_id = $1 AND resource_kind = 'saved_search'",
        )
        .bind(workspace)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(searches.len() as i64, seeded, "{pack_id}");
        for (search_owner, visibility, _) in &searches {
            assert_eq!(*search_owner, owner, "{pack_id}");
            assert_eq!(visibility, "workspace", "{pack_id}");
        }
        eprintln!("{pack_id}: completed with {seeded} saved searches");
        installed.push(pack_id.to_owned());
    }
    assert!(!installed.is_empty());
    server.abort();
}

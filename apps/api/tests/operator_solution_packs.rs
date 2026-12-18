//! The operator installs solution packs from the deployment's catalog.

use crate::{
    solution_packs::{PRODUCT_BLUEPRINT, archive_with_pack_id, archive_with_sample_data},
    support::*,
    workspace_isolation::{client, fingerprint, second_workspace},
};
use std::{path::PathBuf, time::Duration};

use api::http::{AppState, OperatorToken, SOLUTION_PACK_CATALOG_FILE, SolutionPackCatalog};
use reqwest::{Method, Response};

pub(crate) const OPERATOR_SECRET: &str = "operator-test-token-with-enough-bytes";
pub(crate) const SHOP_PACK: &str = "attricat.ecommerce";
pub(crate) const SAMPLE_PACK: &str = "attricat.samples";
const POLL_ATTEMPTS: usize = 200;
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A catalog directory that is removed when dropped.
pub(crate) struct CatalogDir(PathBuf);

impl CatalogDir {
    fn new() -> Self {
        Self::with_archives(&[
            (
                "shop.tar.zst",
                "shop",
                ["Shop", "Sklep"],
                archive_with_pack_id(PRODUCT_BLUEPRINT, SHOP_PACK),
            ),
            (
                "samples.tar.zst",
                "demo",
                ["Demo", "Pokaz"],
                archive_with_sample_data(),
            ),
        ])
    }

    /// A catalog of `(file name, prefix, [English, Polish] names, archive)`.
    pub(crate) fn with_archives(archives: &[(&str, &str, [&str; 2], Vec<u8>)]) -> Self {
        let directory = std::env::temp_dir().join(format!("attricat-catalog-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let mut entries = Vec::new();
        for (file, prefix, [en, pl], archive) in archives {
            std::fs::write(directory.join(file), archive).unwrap();
            entries.push(json!({"archive": file, "prefix": prefix, "names": {"en": en, "pl": pl}}));
        }
        let index = json!({ "format_version": 1, "solution_packs": entries });
        std::fs::write(
            directory.join(SOLUTION_PACK_CATALOG_FILE),
            serde_json::to_vec(&index).unwrap(),
        )
        .unwrap();
        Self(directory)
    }

    pub(crate) fn catalog(&self) -> SolutionPackCatalog {
        SolutionPackCatalog::load(&self.0).unwrap()
    }
}

impl Drop for CatalogDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) async fn start(pool: &PgPool) -> (String, JoinHandle<()>, CatalogDir) {
    start_with(pool, CatalogDir::new()).await
}

pub(crate) async fn start_with(
    pool: &PgPool,
    directory: CatalogDir,
) -> (String, JoinHandle<()>, CatalogDir) {
    let catalog = directory.catalog();
    let (base, server) =
        start_configured_trusted_server(pool.clone(), move |state: &mut AppState| {
            state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
            state.solution_pack_catalog = catalog;
        })
        .await;
    (base, server, directory)
}

pub(crate) async fn operator(
    base: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Response {
    let request = Client::new()
        .request(method, format!("{base}/operator/{path}"))
        .bearer_auth(OPERATOR_SECRET);
    match body {
        Some(body) => request.json(&body),
        None => request,
    }
    .send()
    .await
    .unwrap()
}

pub(crate) async fn install(base: &str, workspace: Uuid, pack_id: &str, samples: bool) -> Response {
    operator(
        base,
        Method::POST,
        &format!("workspaces/{workspace}/solution-pack-installs"),
        Some(json!({ "pack_id": pack_id, "include_sample_data": samples })),
    )
    .await
}

pub(crate) async fn read_install(base: &str, workspace: Uuid, install: &str) -> Response {
    operator(
        base,
        Method::GET,
        &format!("workspaces/{workspace}/solution-pack-installs/{install}"),
        None,
    )
    .await
}

/// Polls the install, as a control plane does, until it stops running.
pub(crate) async fn finished(base: &str, workspace: Uuid, install: &str) -> Value {
    for _ in 0..POLL_ATTEMPTS {
        let response = read_install(base, workspace, install).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        if body["state"] != "running" {
            return body;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("install {install} did not finish");
}

async fn refusal(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    (status, body["error"].clone())
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_catalog_lists_the_offered_packs(pool: PgPool) {
    let (base, server, _directory) = start(&pool).await;
    let response = operator(&base, Method::GET, "solution-packs/catalog", None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let catalog: Value = response.json().await.unwrap();
    let packs = catalog.as_array().unwrap();
    assert_eq!(packs.len(), 2);
    assert_eq!(packs[0]["id"], SHOP_PACK);
    assert_eq!(packs[0]["version"], "1.2.0");
    assert_eq!(packs[0]["names"], json!({"en": "Shop", "pl": "Sklep"}));
    assert_eq!(packs[0]["sample_data"], false);
    assert_eq!(packs[0]["archive_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(packs[0]["prerequisites"], json!([]));
    assert_eq!(packs[1]["id"], SAMPLE_PACK);
    assert_eq!(packs[1]["sample_data"], true);

    // Only the operator token reads it.
    let anonymous = Client::new()
        .get(format!("{base}/operator/solution-packs/catalog"))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_deployment_without_a_catalog_offers_nothing(pool: PgPool) {
    let (base, server) = start_configured_trusted_server(pool.clone(), |state: &mut AppState| {
        state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
    })
    .await;
    let catalog: Value = operator(&base, Method::GET, "solution-packs/catalog", None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(catalog, json!([]));
    let (status, error) =
        refusal(install(&base, bootstrap_workspace_id(), SHOP_PACK, false).await).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "solution_pack_not_in_catalog");
    assert_eq!(error["details"]["pack_id"], SHOP_PACK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_install_applies_the_pack_once_and_as_the_operator(pool: PgPool) {
    let (base, server, _directory) = start(&pool).await;
    let workspace = second_workspace(&pool).await;
    // A workspace allowed no records still takes the pack's sample data,
    // which does not count toward the limit.
    let limited = operator(
        &base,
        Method::PUT,
        &format!("workspaces/{workspace}/usage-limits"),
        Some(json!({ "record_limit": 0, "file_bytes_limit": null })),
    )
    .await;
    assert_eq!(limited.status(), StatusCode::OK);

    let started = install(&base, workspace, SAMPLE_PACK, true).await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started: Value = started.json().await.unwrap();
    assert_eq!(started["pack_id"], SAMPLE_PACK);
    assert_eq!(started["include_sample_data"], true);
    let install_id = started["id"].as_str().unwrap().to_owned();

    let done = finished(&base, workspace, &install_id).await;
    assert_eq!(done["state"], "completed", "{done}");
    assert_eq!(done["steps"]["failed"], 0);
    assert_eq!(done["steps"]["pending"], 0);
    assert_eq!(done["steps"]["completed"], done["steps"]["total"]);
    assert_eq!(done["errors"], json!([]));

    // The pack's blueprint is published under the catalog's prefix, and its
    // sample record carries the sample marker, which keeps it out of
    // record counts.
    let published: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blueprints WHERE workspace_id = $1 AND code = 'demo_product' AND status = 'published')",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(published);
    let samples: Vec<Vec<String>> =
        sqlx::query_scalar("SELECT system_tags FROM records WHERE workspace_id = $1")
            .bind(workspace)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(samples.len(), 1);
    assert!(samples[0].iter().any(|tag| tag == "attricat.sample"));
    let usage: Value = operator(&base, Method::GET, &format!("workspaces/{workspace}"), None)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(usage["usage"]["records"]["used"], 0, "{usage}");
    assert_eq!(usage["usage"]["records"]["limit"], 0);

    // A repeated request returns the same install and changes nothing.
    let before = fingerprint(&pool, workspace).await;
    let repeated = install(&base, workspace, SAMPLE_PACK, true).await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated: Value = repeated.json().await.unwrap();
    assert_eq!(repeated["id"], started["id"]);
    assert_eq!(repeated["state"], "completed");
    assert_eq!(fingerprint(&pool, workspace).await, before);

    // Every write is the operator's: no member did it.
    let actors: Vec<(Option<Uuid>, Value)> = sqlx::query_as(
        "SELECT actor_user_id, metadata FROM audit_events WHERE workspace_id = $1 AND action = 'solution_pack.operator_install'",
    )
    .bind(workspace)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!actors.is_empty());
    for (actor, metadata) in actors {
        assert_eq!(actor, None);
        assert_eq!(metadata["actor"], "operator");
        assert_eq!(metadata["pack_id"], SAMPLE_PACK);
    }
    let member_actions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND actor_user_id IS NOT NULL",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(member_actions, 0);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_install_is_refused_when_it_cannot_proceed(pool: PgPool) {
    let (base, server, _directory) = start(&pool).await;
    let workspace = second_workspace(&pool).await;

    let (status, error) = refusal(install(&base, workspace, "acme.unknown", false).await).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(error["code"], "solution_pack_not_in_catalog");

    let (status, error) = refusal(install(&base, Uuid::new_v4(), SHOP_PACK, false).await).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{error}");

    // A code the pack would create is taken: the plan has a conflict.
    create_blueprint(
        &client(workspace),
        &base,
        &std::str::from_utf8(PRODUCT_BLUEPRINT)
            .unwrap()
            .replace("code: product", "code: shop_product")
            .replace("name: Product", "name: Taken"),
    )
    .await;
    let (status, error) = refusal(install(&base, workspace, SHOP_PACK, false).await).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "solution_pack_install_blocked");
    assert!(error["details"]["plan_id"].is_string());
    let conflicts = error["details"]["findings"]["conflicts"]
        .as_array()
        .unwrap();
    assert_eq!(conflicts[0]["logical_key"], "blueprints/product");

    // Another pack is installed: the workspace takes no second one, and no
    // other sample-data choice.
    let started = install(&base, workspace, SAMPLE_PACK, false).await;
    assert_eq!(started.status(), StatusCode::CREATED);
    let started: Value = started.json().await.unwrap();
    let install_id = started["id"].as_str().unwrap();
    assert_eq!(
        finished(&base, workspace, install_id).await["state"],
        "completed"
    );
    for (pack, samples) in [(SHOP_PACK, false), (SAMPLE_PACK, true)] {
        let (status, error) = refusal(install(&base, workspace, pack, samples).await).await;
        assert_eq!(status, StatusCode::CONFLICT, "{pack}");
        assert_eq!(error["code"], "solution_pack_install_conflict");
        assert_eq!(error["details"]["install_id"], started["id"]);
        assert_eq!(error["details"]["pack_id"], SAMPLE_PACK);
        assert_eq!(error["details"]["include_sample_data"], false);
    }

    // A suspended workspace takes no install.
    let suspended = operator(
        &base,
        Method::POST,
        &format!("workspaces/{workspace}/suspend"),
        None,
    )
    .await;
    assert_eq!(suspended.status(), StatusCode::OK);
    let (status, error) = refusal(install(&base, workspace, SAMPLE_PACK, false).await).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(error["code"], "workspace_suspended");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_abandoned_install_makes_way_for_another(pool: PgPool) {
    let (base, server, _directory) = start(&pool).await;
    let workspace = second_workspace(&pool).await;
    let started: Value = install(&base, workspace, SHOP_PACK, false)
        .await
        .json()
        .await
        .unwrap();
    let install_id = started["id"].as_str().unwrap().to_owned();
    assert_eq!(
        finished(&base, workspace, &install_id).await["state"],
        "completed"
    );
    let abandon = |id: String| {
        let base = base.clone();
        async move {
            operator(
                &base,
                Method::POST,
                &format!("workspaces/{workspace}/solution-pack-installs/{id}/abandon"),
                None,
            )
            .await
        }
    };
    // A completed install stays.
    let (status, error) = refusal(abandon(install_id.clone()).await).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["code"], "solution_pack_application_invalid");

    // One that stopped can be given up, and a new install can start.
    sqlx::query(
        "UPDATE solution_pack_applications SET state = 'failed', completed_at = NULL WHERE id = $1",
    )
    .bind(Uuid::parse_str(&install_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let abandoned = abandon(install_id.clone()).await;
    assert_eq!(abandoned.status(), StatusCode::OK);
    let abandoned: Value = abandoned.json().await.unwrap();
    assert_eq!(abandoned["state"], "abandoned");
    let audited: Option<Uuid> = sqlx::query_scalar(
        "SELECT actor_user_id FROM audit_events WHERE workspace_id = $1 AND target->>'type' = 'solution_pack_application' AND metadata->>'actor' = 'operator' ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(workspace)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, None);

    let next = install(&base, workspace, SAMPLE_PACK, true).await;
    assert_eq!(next.status(), StatusCode::CREATED);
    let next: Value = next.json().await.unwrap();
    assert_ne!(next["id"], started["id"]);
    server.abort();
}

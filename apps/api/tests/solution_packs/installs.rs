//! Installing packs from the catalogue: review, background run, retries.

use std::{sync::Arc, time::Duration};

use api::{
    repository::SystemRepository,
    solution_pack_install_worker::SolutionPackInstallTaskHandler,
    solution_pack_installs::SolutionPackSources,
    storage::ObjectStore,
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError},
};

use super::*;

const PLM: &str = "attricat.plm";
const PIM: &str = "attricat.pim";

/// A pack with one blueprint of its own; it also reuses the product blueprint
/// of each pack in `needs`.
fn pack(id: &str, blueprint: (&str, &[u8]), needs: &[&str]) -> Vec<u8> {
    pack_with_extensions(id, blueprint, needs, json!([]))
}

fn pack_with_extensions(
    id: &str,
    blueprint: (&str, &[u8]),
    needs: &[&str],
    extensions: Value,
) -> Vec<u8> {
    let (code, definition) = blueprint;
    let path = format!("blueprints/{code}.yaml");
    let mut blueprints = vec![json!({
        "key": format!("blueprints/{code}"), "path": path, "required": true,
        "sha256": digest(definition),
    })];
    let mut files = vec![(path.as_str(), definition)];
    if !needs.is_empty() {
        blueprints.push(json!({
            "key": "blueprints/product", "path": "blueprints/product.yaml", "required": true,
            "sha256": digest(PRODUCT_BLUEPRINT),
            "reuse": {"prerequisite": "prerequisites/p0", "blueprint": "blueprints/product"},
        }));
        files.push(("blueprints/product.yaml", PRODUCT_BLUEPRINT));
    }
    let manifest = serde_json::to_vec(&json!({
        "manifest_version": 1, "id": id, "name": id, "version": "1.0.0",
        "description": "Catalogue pack", "attricat": {"host_api": "^1.0"},
        "resources": {"blueprints": blueprints},
        "extensions": extensions,
        "prerequisites": needs.iter().enumerate().map(|(index, id)| json!({
            "key": format!("prerequisites/p{index}"), "id": id, "version": "^1.0",
        })).collect::<Vec<_>>(),
    }))
    .unwrap();
    files.insert(0, ("solution-pack.json", &manifest));
    tar_zst(&files)
}

struct Installer {
    client: Client,
    base_url: String,
    repository: SystemRepository,
    packs: Arc<FakeSolutionPacks>,
    extensions: Arc<FakeOfficialExtensions>,
    handler: SolutionPackInstallTaskHandler,
    server: JoinHandle<()>,
}

impl Installer {
    async fn start(pool: &PgPool, demo_mode: bool) -> Self {
        let packs = Arc::new(FakeSolutionPacks::default());
        let extensions = Arc::new(FakeOfficialExtensions::default());
        let releases = packs.clone();
        let extension_releases = extensions.clone();
        let store: Arc<dyn ObjectStore> = Arc::new(FakeObjectStore::available());
        let server_store = store.clone();
        let (base_url, server) = start_server_with_config(pool.clone(), move |state| {
            state.solution_pack_releases = releases;
            state.official_extension_releases = extension_releases;
            state.object_store = server_store;
            state.demo_mode = demo_mode;
        })
        .await;
        let repository = AttricatRepository::system(pool.clone());
        let handler = SolutionPackInstallTaskHandler::new(
            repository.clone(),
            SolutionPackSources {
                packs: packs.clone(),
                extensions: extensions.clone(),
                object_store: store,
            },
        );
        Self {
            client: authenticated_client(),
            base_url,
            repository,
            packs,
            extensions,
            handler,
            server,
        }
    }

    async fn get(&self, path: &str) -> Value {
        let response = self
            .client
            .get(format!("{}{path}", self.base_url))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        response.json().await.unwrap()
    }

    async fn post(&self, path: &str, body: &Value) -> (StatusCode, Value) {
        let response = self
            .client
            .post(format!("{}{path}", self.base_url))
            .json(body)
            .send()
            .await
            .unwrap();
        (response.status(), response.json().await.unwrap())
    }

    async fn review(&self, body: Value) -> Value {
        let (status, install) = self.post("/solution-packs/installs", &body).await;
        assert_eq!(status, StatusCode::CREATED, "{install}");
        install
    }

    async fn begin(&self, install: &Value) -> (StatusCode, Value) {
        let id = install["id"].as_str().unwrap();
        self.post(&format!("/solution-packs/installs/{id}/start"), &json!({}))
            .await
    }

    /// Runs the queued install task once, as the task worker would.
    async fn work(&self) -> Result<(), TaskHandlerError> {
        let task = self
            .repository
            .claim_task_for_kinds(
                "install-test",
                Duration::from_secs(30),
                &[TaskKind::SolutionPackInstallV1],
            )
            .await
            .unwrap()
            .expect("an install is queued");
        self.handler.handle(task.clone()).await?;
        self.repository
            .complete_task(task.id, &task.lease_owner, task.lease_token)
            .await
            .unwrap();
        Ok(())
    }

    async fn reload(&self, install: &Value) -> Value {
        let id = install["id"].as_str().unwrap();
        self.get(&format!("/solution-packs/installs/{id}")).await
    }
}

async fn blueprint_codes(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT DISTINCT code FROM blueprints WHERE workspace_id=$1 AND status='published' ORDER BY code",
    )
    .bind(bootstrap_workspace_id())
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_pack_installs_after_the_prerequisite_it_needs(pool: PgPool) {
    let installer = Installer::start(&pool, false).await;
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    installer.packs.publish(
        PIM,
        "pim",
        &[PLM],
        pack(PIM, ("category", CATEGORY_BLUEPRINT), &[PLM]),
    );

    let catalog = installer.get("/solution-packs/catalog").await;
    assert_eq!(catalog["items"][1]["version"], "1.0.0");
    assert_eq!(catalog["items"][1]["prerequisites"][0]["id"], PLM);
    assert_eq!(catalog["items"][1]["prerequisites"][0]["installed"], false);
    assert_eq!(catalog["items"][1]["installed"], Value::Null);

    let install = installer
        .review(json!({"pack_id": PIM, "prefixes": {PIM: "media"}}))
        .await;
    assert_eq!(install["state"], "review");
    assert_eq!(install["packs"][0]["pack_id"], PLM);
    assert_eq!(install["packs"][0]["prefix"], "plm");
    assert_eq!(install["packs"][1]["prefix"], "media");
    assert!(install["packs"][1]["plan_id"].is_null());
    assert!(blueprint_codes(&pool).await.is_empty());
    let plan_id = install["packs"][0]["plan_id"].as_str().unwrap();
    let plan = installer
        .get(&format!("/solution-packs/plans/{plan_id}"))
        .await;
    assert_eq!(plan["source_kind"], "registry");
    assert_eq!(plan["source_metadata"]["tag_name"], "plm-v1.0.0");
    // Nothing is running, so the history is still empty.
    assert_eq!(
        installer.get("/solution-packs/installs").await,
        json!({"items": [], "next_cursor": null})
    );

    let (status, started) = installer.begin(&install).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(started["state"], "queued");
    installer.work().await.unwrap();

    let done = installer.reload(&install).await;
    assert_eq!(done["state"], "completed", "{done}");
    for pack in done["packs"].as_array().unwrap() {
        assert_eq!(pack["state"], "completed");
        assert_eq!(pack["completed_steps"], pack["total_steps"]);
    }
    assert_eq!(
        blueprint_codes(&pool).await,
        ["media_category", "plm_product"]
    );
    let actors: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT DISTINCT actor_user_id FROM solution_pack_applications WHERE workspace_id=$1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(matches!(actors.as_slice(), [Some(_)]), "{actors:?}");

    let catalog = installer.get("/solution-packs/catalog").await;
    assert_eq!(catalog["items"][1]["installed"]["version"], "1.0.0");
    assert_eq!(catalog["items"][1]["prerequisites"][0]["installed"], true);
    let (status, error) = installer.begin(&install).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"]["code"],
        "solution_pack_install_not_startable"
    );
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_undone_install_takes_its_unused_prerequisites_along(pool: PgPool) {
    const QUALITY: &str = "attricat.quality";
    let installer = Installer::start(&pool, false).await;
    for (id, prefix, needs, blueprint) in [
        (PLM, "plm", &[][..], ("product", PRODUCT_BLUEPRINT)),
        (PIM, "pim", &[PLM][..], ("category", CATEGORY_BLUEPRINT)),
        (QUALITY, "qms", &[PLM][..], ("category", CATEGORY_BLUEPRINT)),
    ] {
        installer
            .packs
            .publish(id, prefix, needs, pack(id, blueprint, needs));
    }
    let install = installer.review(json!({"pack_id": PIM})).await;
    installer.begin(&install).await;
    installer.work().await.unwrap();
    let done = installer.reload(&install).await;
    let application = done["packs"][1]["application_id"].as_str().unwrap();
    let url = format!("/solution-packs/applications/{application}/undo");

    let preview = installer.get(&url).await;
    assert_eq!(preview["packs"].as_array().unwrap().len(), 1);
    let preview = installer
        .get(&format!("{url}?include_prerequisites=true"))
        .await;
    assert_eq!(preview["packs"][0]["pack_id"], PIM);
    assert_eq!(preview["packs"][1]["pack_id"], PLM);

    // Another pack that needs PLM keeps it.
    let quality = installer.review(json!({"pack_id": QUALITY})).await;
    assert_eq!(quality["packs"].as_array().unwrap().len(), 1);
    installer.begin(&quality).await;
    let response = installer
        .client
        .get(format!("{}{url}", installer.base_url))
        .send()
        .await
        .unwrap();
    expect_error(
        response,
        StatusCode::CONFLICT,
        "solution_pack_install_active",
    )
    .await;
    installer.work().await.unwrap();
    let preview = installer
        .get(&format!("{url}?include_prerequisites=true"))
        .await;
    assert_eq!(preview["packs"].as_array().unwrap().len(), 1);
    assert_eq!(preview["kept_packs"][0]["pack_id"], PLM);

    let (status, undone) = installer
        .post(
            &url,
            &json!({"include_prerequisites": true, "fingerprint": preview["fingerprint"]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(
        blueprint_codes(&pool).await,
        ["plm_product", "qms_category"]
    );
    assert_eq!(
        installer.reload(&install).await["packs"][1]["state"],
        "undone"
    );
    let catalog = installer.get("/solution-packs/catalog").await;
    assert_eq!(catalog["items"][1]["id"], PIM);
    assert_eq!(catalog["items"][1]["installed"], Value::Null);

    // Changing one's mind again works with the same prefix.
    let again = installer.review(json!({"pack_id": PIM})).await;
    installer.begin(&again).await;
    installer.work().await.unwrap();
    assert_eq!(installer.reload(&again).await["state"], "completed");
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_conflicting_prefix_is_reported_before_anything_changes(pool: PgPool) {
    let installer = Installer::start(&pool, false).await;
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    let first = installer.review(json!({"pack_id": PLM})).await;
    let waiting = installer
        .review(json!({"pack_id": PLM, "prefixes": {PLM: "other"}}))
        .await;
    installer.begin(&first).await;
    // One install at a time.
    let (status, error) = installer.begin(&waiting).await;
    assert_eq!(status, StatusCode::CONFLICT, "{error}");
    assert_eq!(error["error"]["code"], "solution_pack_install_active");
    installer.work().await.unwrap();

    let again = installer.review(json!({"pack_id": PLM})).await;
    let (status, error) = installer.begin(&again).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "solution_pack_plan_not_ready");
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_outage_is_retried_and_a_replaced_archive_is_refused(pool: PgPool) {
    let installer = Installer::start(&pool, false).await;
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    let pim = pack(PIM, ("category", CATEGORY_BLUEPRINT), &[PLM]);
    installer.packs.publish(PIM, "pim", &[PLM], pim.clone());
    let install = installer.review(json!({"pack_id": PIM})).await;
    installer.begin(&install).await;

    // PLM is planned already; PIM still has to be downloaded.
    installer.packs.set_unavailable(true);
    installer.work().await.unwrap_err();
    let waiting = installer.reload(&install).await;
    assert_eq!(waiting["state"], "running");
    assert_eq!(
        waiting["diagnostic_code"],
        "solution_pack_registry_unavailable"
    );
    assert_eq!(waiting["packs"][0]["state"], "completed");

    installer.packs.set_unavailable(false);
    installer
        .packs
        .replace_archive(PIM, pack(PIM, ("product", PRODUCT_BLUEPRINT), &[]));
    sqlx::query("UPDATE tasks SET lease_until=now() - interval '1 second' WHERE kind='solution_pack_install.v1'")
        .execute(&pool)
        .await
        .unwrap();
    installer.work().await.unwrap();
    let failed = installer.reload(&install).await;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["diagnostic_code"], "solution_pack_release_mismatch");
    assert_eq!(failed["diagnostic_details"]["pack_id"], PIM);
    assert_eq!(failed["packs"][1]["state"], "failed");
    assert_eq!(blueprint_codes(&pool).await, ["plm_product"]);

    // Starting it again resumes after the pack that is already applied.
    installer.packs.replace_archive(PIM, pim);
    installer.begin(&install).await;
    installer.work().await.unwrap();
    assert_eq!(installer.reload(&install).await["state"], "completed");
    assert_eq!(
        blueprint_codes(&pool).await,
        ["pim_category", "plm_product"]
    );
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_install_stops_when_its_actor_loses_access(pool: PgPool) {
    let installer = Installer::start(&pool, false).await;
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    let install = installer.review(json!({"pack_id": PLM})).await;
    installer.begin(&install).await;
    sqlx::query("DELETE FROM role_grants WHERE workspace_id=$1")
        .bind(bootstrap_workspace_id())
        .execute(&pool)
        .await
        .unwrap();
    installer.work().await.unwrap();
    let state: (String, Option<String>) =
        sqlx::query_as("SELECT state,diagnostic_code FROM solution_pack_installs")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(state.0, "failed");
    assert_eq!(state.1.as_deref(), Some("solution_pack_install_forbidden"));
    assert!(blueprint_codes(&pool).await.is_empty());
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn demo_visitors_can_browse_but_not_install(pool: PgPool) {
    let installer = Installer::start(&pool, true).await;
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    assert_eq!(
        installer.get("/solution-packs/catalog").await["items"][0]["id"],
        PLM
    );
    let (status, error) = installer
        .post("/solution-packs/installs", &json!({"pack_id": PLM}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(error["error"]["code"], "disabled_in_demo");
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_later_pack_waits_for_its_extensions_to_be_reviewed(pool: PgPool) {
    const EXTENSION: &str = "acme.shopify";
    let installer = Installer::start(&pool, false).await;
    installer.extensions.publish(
        EXTENSION,
        "v2.2.0",
        super::extensions::official_extension_archive(EXTENSION, "2.2.0", "official release"),
    );
    installer.packs.publish(
        PLM,
        "plm",
        &[],
        pack(PLM, ("product", PRODUCT_BLUEPRINT), &[]),
    );
    installer.packs.publish(
        PIM,
        "pim",
        &[PLM],
        pack_with_extensions(
            PIM,
            ("category", CATEGORY_BLUEPRINT),
            &[PLM],
            json!([{"key": "extensions/shopify", "id": EXTENSION, "version": "^2.1", "required": true}]),
        ),
    );
    let install = installer.review(json!({"pack_id": PIM})).await;
    installer.begin(&install).await;
    installer.work().await.unwrap();

    // Its permissions could not be shown before, so nothing is granted yet.
    let paused = installer.reload(&install).await;
    assert_eq!(paused["state"], "failed");
    assert_eq!(
        paused["diagnostic_code"],
        "solution_pack_install_review_needed"
    );
    assert_eq!(paused["packs"][0]["state"], "completed");
    let plan_id = paused["packs"][1]["plan_id"].as_str().unwrap();
    let plan = installer
        .get(&format!("/solution-packs/plans/{plan_id}"))
        .await;
    assert_eq!(
        plan["extension_requirements"][0]["install"]["version"],
        "2.2.0"
    );
    let installed = "SELECT count(*) FROM extension_installations WHERE workspace_id=$1";
    let count = || async {
        sqlx::query_scalar::<_, i64>(installed)
            .bind(bootstrap_workspace_id())
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(count().await, 0);

    installer.begin(&install).await;
    installer.work().await.unwrap();
    let done = installer.reload(&install).await;
    assert_eq!(done["state"], "completed", "{done}");
    assert_eq!(done["packs"][1]["plan_id"], plan_id);
    assert_eq!(count().await, 1);

    // Undoing the pack leaves the extension, and says so.
    let application = done["packs"][1]["application_id"].as_str().unwrap();
    let url = format!("/solution-packs/applications/{application}/undo");
    let preview = installer.get(&url).await;
    assert_eq!(preview["kept_extensions"], json!([EXTENSION]));
    let (status, undone) = installer
        .post(&url, &json!({"fingerprint": preview["fingerprint"]}))
        .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(count().await, 1);
    assert_eq!(blueprint_codes(&pool).await, ["plm_product"]);
    installer.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_catalog_serves_the_icon_a_pack_names(pool: PgPool) {
    let installer = Installer::start(&pool, false).await;
    for (id, prefix) in [(PLM, "plm"), (PIM, "pim")] {
        installer.packs.publish(
            id,
            prefix,
            &[],
            pack(id, ("product", PRODUCT_BLUEPRINT), &[]),
        );
    }
    installer.packs.set_icon(PLM, "packs/plm/icon.svg");

    let catalog = installer.get("/solution-packs/catalog").await;
    let has_icon = |id: &str| {
        catalog["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == id)
            .unwrap()["has_icon"]
            .clone()
    };
    assert_eq!(has_icon(PLM), true);
    assert_eq!(has_icon(PIM), false);

    let icon = |id: &str| {
        installer
            .client
            .get(format!(
                "{}/solution-packs/catalog/{id}/icon",
                installer.base_url
            ))
            .send()
    };
    let response = icon(PLM).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "image/svg+xml");
    assert!(
        response
            .headers()
            .contains_key(reqwest::header::CONTENT_SECURITY_POLICY)
    );
    assert_eq!(response.text().await.unwrap(), FAKE_PACK_ICON);
    for missing in [PIM, "attricat.unlisted"] {
        assert_eq!(
            icon(missing).await.unwrap().status(),
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }

    installer.packs.set_unavailable(true);
    assert_eq!(
        icon(PLM).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

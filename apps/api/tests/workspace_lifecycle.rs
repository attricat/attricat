//! The operator suspends, resumes and deletes workspaces.
//!
//! Suspension refuses every way into the workspace and pauses its background
//! work without deleting anything. Deletion removes every row of every table
//! with a `workspace_id`, and every stored object those rows name, while the
//! other workspace's rows (compared by [`fingerprint`]) and objects stay as
//! they were. The workspaces are seeded the way the isolation tests seed them.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use api::{
    account::{Password, hash_password},
    extension_installer::{dev_artifact_key, installed_artifact_key},
    file_worker::{FileWorker, WorkerConfig},
    http::{AppState, OperatorToken},
    repository::{AttricatRepository, OBJECT_KEY_SOURCES, ObjectKeys, SystemRepository},
    storage::{FakeObjectStore, ObjectStore},
    task_queue::TaskKind,
    workspace_deletion::{DeletionRun, DeletionRunLimits, run_once},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Response, header::SET_COOKIE};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;

use crate::support::*;
use crate::workspace_isolation::{client, fingerprint, second_workspace, seed};

const OPERATOR_SECRET: &str = "operator-test-token-with-enough-bytes";
const OWNER_EMAIL: &str = "api-test-owner@example.test";
const OWNER_PASSWORD: &str = "correct horse battery staple";
const BOOTSTRAP_LOGIN_IDENTIFIER: &str = "default.local";
const KEPT_MARKER: &str = "kept-workspace";
const DELETED_MARKER: &str = "deleted-workspace";
/// A person who belongs only to the deleted workspace.
const ONLY_MEMBER_EMAIL: &str = "only-here@example.test";
/// The public extension file link token the access test issues.
const FILE_LINK_TOKEN: &str = "suspended-file-link";

fn with_operator_token(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

async fn operator(base: &str, method: reqwest::Method, path: &str) -> Response {
    Client::new()
        .request(
            method,
            format!("{base}/operator/workspaces/{path}")
                .trim_end_matches('/')
                .to_owned(),
        )
        .bearer_auth(OPERATOR_SECRET)
        .send()
        .await
        .unwrap()
}

async fn answer(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let body = response.json().await.unwrap_or(Value::Null);
    (status, body)
}

/// The status and error code of a refused request.
async fn refusal(response: Response) -> (StatusCode, String) {
    let (status, body) = answer(response).await;
    (
        status,
        body["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    )
}

fn suspended() -> (StatusCode, String) {
    (StatusCode::FORBIDDEN, "workspace_suspended".to_owned())
}

/// The `Cookie` header and CSRF value a sign-in response set.
fn session_cookies(response: &Response) -> (String, String) {
    let pairs: Vec<&str> = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .collect();
    let csrf = pairs
        .iter()
        .find_map(|pair| pair.strip_prefix("attricat_csrf="))
        .unwrap()
        .to_owned();
    (pairs.join("; "), csrf)
}

async fn sign_in(base: &str) -> Response {
    Client::new()
        .post(format!("{base}/auth/login"))
        .json(&json!({
            "login_identifier": BOOTSTRAP_LOGIN_IDENTIFIER,
            "email": OWNER_EMAIL,
            "password": OWNER_PASSWORD,
        }))
        .send()
        .await
        .unwrap()
}

/// Starts a command-line login and approves it in the browser. Returns the
/// verifier that redeems it.
async fn approved_cli_login(base: &str, cookie: &str, csrf: &str) -> String {
    let verifier = URL_SAFE_NO_PAD.encode(Uuid::new_v4().as_bytes().repeat(2));
    let started: Value = Client::new()
        .post(format!("{base}/auth/cli-login/requests"))
        .json(&json!({
            "client_name": "build-box",
            "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let user_code = started["user_code"].as_str().unwrap();
    Client::new()
        .post(format!(
            "{base}/auth/cli-login/requests/{user_code}/approve"
        ))
        .header("cookie", cookie)
        .header("x-attricat-csrf", csrf)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    verifier
}

async fn redeem(base: &str, verifier: &str) -> Response {
    Client::new()
        .post(format!("{base}/auth/cli-login/token"))
        .json(&json!({ "code_verifier": verifier }))
        .send()
        .await
        .unwrap()
}

/// Every way into the bootstrap workspace the access test tries, with the
/// answers it got.
struct AccessAttempts {
    session: (StatusCode, String),
    token: (StatusCode, String),
    trusted_headers: (StatusCode, String),
    discovery: (StatusCode, String),
    sign_in: (StatusCode, String),
    cli_token: (StatusCode, String),
    webhook: (StatusCode, String),
    file_link: (StatusCode, String),
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_suspended_workspace_refuses_every_way_in_until_it_is_resumed(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (trusted, trusted_server) =
        start_configured_server_with_object_store(pool.clone(), true, store.clone(), |_| {}).await;
    let (base, server) = start_configured_server_with_object_store(
        pool.clone(),
        false,
        store.clone(),
        with_operator_token,
    )
    .await;
    let workspace = bootstrap_workspace_id();
    let seeded = seed(&pool, &trusted, &store, workspace, KEPT_MARKER).await;
    sqlx::query("INSERT INTO extension_file_links (id, workspace_id, extension_id, file_id, record_id, token_sha256, expires_at) VALUES (gen_random_uuid(), $1, 'acme.isolation', $2, $3, encode(sha256($4::text::bytea), 'hex'), now() + interval '1 hour')")
        .bind(workspace)
        .bind(seeded.id("file"))
        .bind(seeded.id("record"))
        .bind(FILE_LINK_TOKEN)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .bind(
            hash_password(&Password::new(OWNER_PASSWORD))
                .unwrap()
                .as_phc(),
        )
        .execute(&pool)
        .await
        .unwrap();
    let signed_in = sign_in(&base).await;
    assert_eq!(signed_in.status(), StatusCode::OK);
    let (cookie, csrf) = session_cookies(&signed_in);
    let issued: Value = redeem(&base, &approved_cli_login(&base, &cookie, &csrf).await)
        .await
        .json()
        .await
        .unwrap();
    let token = issued["secret"].as_str().unwrap().to_owned();
    let waiting_cli_login = approved_cli_login(&base, &cookie, &csrf).await;

    let attempt = async |cli_verifier: &str| AccessAttempts {
        session: refusal(
            Client::new()
                .get(format!("{base}/auth/session"))
                .header("cookie", &cookie)
                .send()
                .await
                .unwrap(),
        )
        .await,
        token: refusal(
            Client::new()
                .get(format!("{base}/auth/session"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap(),
        )
        .await,
        trusted_headers: refusal(
            client(workspace)
                .get(format!("{trusted}/blueprints"))
                .send()
                .await
                .unwrap(),
        )
        .await,
        discovery: refusal(
            Client::new()
                .post(format!("{base}/auth/discover"))
                .json(&json!({ "login_identifier": BOOTSTRAP_LOGIN_IDENTIFIER }))
                .send()
                .await
                .unwrap(),
        )
        .await,
        sign_in: refusal(sign_in(&base).await).await,
        cli_token: refusal(redeem(&base, cli_verifier).await).await,
        // The isolation seed names its webhook endpoint by the marker.
        webhook: refusal(
            Client::new()
                .post(format!("{base}/public/extension-webhooks/{KEPT_MARKER}"))
                .body("{}")
                .send()
                .await
                .unwrap(),
        )
        .await,
        file_link: refusal(
            Client::new()
                .get(format!("{base}/public/extension-files/{FILE_LINK_TOKEN}"))
                .send()
                .await
                .unwrap(),
        )
        .await,
    };

    let (status, body) = answer(
        operator(
            &base,
            reqwest::Method::POST,
            &format!("{workspace}/suspend"),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "suspended");
    assert!(body["suspended_at"].is_string());
    let while_suspended = attempt(&waiting_cli_login).await;
    for (kind, answer) in [
        ("browser session", &while_suspended.session),
        ("personal API token", &while_suspended.token),
        ("trusted headers", &while_suspended.trusted_headers),
        ("workspace discovery", &while_suspended.discovery),
        ("password sign-in", &while_suspended.sign_in),
        ("command-line login", &while_suspended.cli_token),
        ("extension webhook", &while_suspended.webhook),
        ("extension file link", &while_suspended.file_link),
    ] {
        assert_eq!(answer, &suspended(), "{kind}");
    }
    // Suspending again changes nothing; the operator still sees the workspace.
    let (status, again) = answer(
        operator(
            &base,
            reqwest::Method::POST,
            &format!("{workspace}/suspend"),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["suspended_at"], body["suspended_at"]);
    let (_, listed) = answer(operator(&base, reqwest::Method::GET, "").await).await;
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|listed| listed["id"] == workspace.to_string() && listed["state"] == "suspended")
    );

    let (status, body) =
        answer(operator(&base, reqwest::Method::POST, &format!("{workspace}/resume")).await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["state"], "active");
    assert_eq!(body["suspended_at"], Value::Null);
    let resumed = attempt(&waiting_cli_login).await;
    assert_eq!(resumed.session.0, StatusCode::OK);
    assert_eq!(resumed.token.0, StatusCode::OK);
    assert_eq!(resumed.trusted_headers.0, StatusCode::OK);
    assert_eq!(resumed.discovery.0, StatusCode::OK);
    assert_eq!(resumed.sign_in.0, StatusCode::OK);
    // The login approved before the suspension can still be redeemed.
    assert_eq!(resumed.cli_token.0, StatusCode::OK);
    // What the extension does with them is not this test's concern.
    assert_ne!(resumed.webhook, suspended());
    assert_ne!(resumed.file_link, suspended());

    // A member's sign-out is the one request a suspended session may make.
    operator(
        &base,
        reqwest::Method::POST,
        &format!("{workspace}/suspend"),
    )
    .await;
    let signed_out = Client::new()
        .post(format!("{base}/auth/logout"))
        .header("cookie", &cookie)
        .header("x-attricat-csrf", &csrf)
        .send()
        .await
        .unwrap();
    assert!(signed_out.status().is_success(), "{}", signed_out.status());
    server.abort();
    trusted_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_suspended_workspace_pauses_its_background_work_until_resumed(pool: PgPool) {
    // Starting the server creates the bootstrap workspace and its owner.
    let (_, server) = start_server(pool.clone()).await;
    let repository = AttricatRepository::system(pool.clone());
    let paused = second_workspace(&pool).await;
    let workspace = bootstrap_workspace_id();
    for workspace in [workspace, paused] {
        let file = Uuid::new_v4();
        sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'a.png', 'a.png', 'image/png', 1, repeat('0', 64), $3, 'queued')")
            .bind(file)
            .bind(workspace)
            .bind(format!("files/{file}"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO file_processing_jobs (id, workspace_id, file_id, kind, status) VALUES ($1, $2, $3, 'metadata', 'queued')")
            .bind(Uuid::new_v4())
            .bind(workspace)
            .bind(file)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO tasks (id, workspace_id, kind, subject_id, generation, envelope_version, max_failures) VALUES ($1, $2, $3, $4, 0, 1, 3)")
            .bind(Uuid::new_v4())
            .bind(workspace)
            .bind(TaskKind::RuleRunV1.as_str())
            .bind(Uuid::new_v4())
            .execute(&pool)
            .await
            .unwrap();
    }
    repository.suspend_workspace(paused).await.unwrap();
    let file_worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "lifecycle-test".into(),
            max_pixels: 1_000_000,
            max_attempts: 3,
            delete_grace: Duration::from_secs(0),
        },
    );
    let claim_task = || {
        repository.claim_task_for_kinds("lifecycle-test", Duration::from_secs(30), &TaskKind::ALL)
    };

    // Schedules, event intake and extension coordination run per workspace
    // from this list.
    assert_eq!(
        repository.active_workspace_ids().await.unwrap(),
        vec![workspace]
    );
    // Only the other workspace's task and file job are claimed.
    assert_eq!(claim_task().await.unwrap().unwrap().workspace_id, workspace);
    assert!(claim_task().await.unwrap().is_none());
    assert_eq!(
        file_worker.claim().await.unwrap().unwrap().workspace_id,
        workspace
    );
    assert!(file_worker.claim().await.unwrap().is_none());
    let queued: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM tasks WHERE workspace_id = $1 AND status = 'queued') + (SELECT count(*) FROM file_processing_jobs WHERE workspace_id = $1 AND status = 'queued')")
        .bind(paused)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(queued, 2, "suspension keeps the work, it does not drop it");

    repository.resume_workspace(paused).await.unwrap();
    assert!(
        repository
            .active_workspace_ids()
            .await
            .unwrap()
            .contains(&paused)
    );
    assert_eq!(claim_task().await.unwrap().unwrap().workspace_id, paused);
    assert_eq!(
        file_worker.claim().await.unwrap().unwrap().workspace_id,
        paused
    );
    server.abort();
}

/// The key of every stored object the workspace's rows name, by the same
/// sources the deletion reads.
async fn object_keys(pool: &PgPool, workspace: Uuid) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for (table, source) in OBJECT_KEY_SOURCES {
        let rows: Vec<Value> = match source {
            ObjectKeys::DevArtifact => sqlx::query_scalar(AssertSqlSafe(format!("SELECT to_jsonb(t) FROM {table} t JOIN installed_extension_releases r ON r.id = t.installed_release_id WHERE r.workspace_id = $1"))),
            _ => sqlx::query_scalar(AssertSqlSafe(format!("SELECT to_jsonb(t) FROM {table} t WHERE t.workspace_id = $1"))),
        }
        .bind(workspace)
        .fetch_all(pool)
        .await
        .unwrap();
        for row in rows {
            let text = |name: &str| row[name].as_str().map(str::to_owned);
            match source {
                ObjectKeys::Column(column) => {
                    keys.extend(text(column));
                }
                ObjectKeys::ReleaseArtifacts => {
                    let release: Uuid = text("id").unwrap().parse().unwrap();
                    for artifact in row["manifest"]["artifacts"].as_array().unwrap() {
                        keys.insert(installed_artifact_key(
                            release,
                            artifact["id"].as_str().unwrap(),
                        ));
                    }
                }
                ObjectKeys::DevArtifact => {
                    keys.insert(dev_artifact_key(
                        text("installed_release_id").unwrap().parse().unwrap(),
                        &text("revision").unwrap(),
                    ));
                }
            }
        }
    }
    keys
}

async fn stored(store: &FakeObjectStore, keys: &BTreeSet<String>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for key in keys {
        if store.get(key).await.is_ok() {
            found.insert(key.clone());
        }
    }
    found
}

/// Tables that still hold a row of `workspace`.
async fn tables_with_rows(pool: &PgPool, workspace: Uuid) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'workspace_id' AND NOT a.attisdropped WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(tables.len() > 100, "found only {} tables", tables.len());
    let mut left = Vec::new();
    for table in tables {
        let rows: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE workspace_id = $1"
        )))
        .bind(workspace)
        .fetch_one(pool)
        .await
        .unwrap();
        if rows > 0 {
            left.push(table);
        }
    }
    let workspace_row: i64 = sqlx::query_scalar("SELECT count(*) FROM workspaces WHERE id = $1")
        .bind(workspace)
        .fetch_one(pool)
        .await
        .unwrap();
    if workspace_row > 0 {
        left.push("workspaces".to_owned());
    }
    left
}

/// A person whose only membership is in `workspace`, with a password and a
/// session, as an invitation would have left them.
async fn add_only_member(pool: &PgPool, workspace: Uuid) -> Uuid {
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(user)
        .bind(ONLY_MEMBER_EMAIL)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(user)
        .bind(
            hash_password(&Password::new(OWNER_PASSWORD))
                .unwrap()
                .as_phc(),
        )
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    user
}

async fn user_exists(pool: &PgPool, user: Uuid) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Two seeded workspaces, the second with a member of its own, and what
/// deleting the second must leave alone.
struct Deletion {
    base: String,
    server: JoinHandle<()>,
    store: Arc<FakeObjectStore>,
    repository: SystemRepository,
    kept: Uuid,
    deleted: Uuid,
    only_member: Uuid,
    system_user: Uuid,
    /// The member the isolation seed adds to each workspace.
    seeded_member: Uuid,
    kept_rows: std::collections::BTreeMap<String, Option<String>>,
    kept_objects: BTreeSet<String>,
    deleted_objects: BTreeSet<String>,
}

impl Deletion {
    async fn seed(pool: &PgPool) -> Self {
        let store = Arc::new(FakeObjectStore::available());
        let (base, server) = start_configured_server_with_object_store(
            pool.clone(),
            true,
            store.clone(),
            with_operator_token,
        )
        .await;
        let kept = bootstrap_workspace_id();
        let deleted = second_workspace(pool).await;
        seed(pool, &base, &store, kept, KEPT_MARKER).await;
        let seeded_member = seed(pool, &base, &store, deleted, DELETED_MARKER)
            .await
            .id("user");
        let only_member = add_only_member(pool, deleted).await;
        let system_user: Uuid =
            sqlx::query_scalar("SELECT system_user_id FROM workspaces WHERE id = $1")
                .bind(deleted)
                .fetch_one(pool)
                .await
                .unwrap();
        let kept_objects = stored(&store, &object_keys(pool, kept).await).await;
        let deleted_objects = stored(&store, &object_keys(pool, deleted).await).await;
        // Files, variants, extension artifacts and presentation assets.
        assert!(deleted_objects.len() >= 5, "{deleted_objects:?}");
        assert!(kept_objects.is_disjoint(&deleted_objects));
        Self {
            base,
            server,
            store,
            repository: AttricatRepository::system(pool.clone()),
            kept,
            deleted,
            only_member,
            system_user,
            seeded_member,
            kept_rows: fingerprint(pool, kept).await,
            kept_objects,
            deleted_objects,
        }
    }

    async fn suspend_and_delete(&self) -> Value {
        let (status, _) = answer(
            operator(
                &self.base,
                reqwest::Method::POST,
                &format!("{}/suspend", self.deleted),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, deletion) = answer(
            operator(
                &self.base,
                reqwest::Method::DELETE,
                &self.deleted.to_string(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{deletion}");
        deletion
    }

    async fn progress(&self) -> Value {
        let (status, deletion) = answer(
            operator(
                &self.base,
                reqwest::Method::GET,
                &format!("{}/deletion", self.deleted),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        deletion
    }

    async fn run(&self, worker: &str, limits: DeletionRunLimits) -> DeletionRun {
        run_once(&self.repository, self.store.as_ref(), worker, limits)
            .await
            .unwrap()
    }

    /// Nothing of the deleted workspace is left but its deletion record, and
    /// nothing of the other workspace changed.
    async fn assert_deleted(&self, pool: &PgPool) {
        assert_eq!(
            tables_with_rows(pool, self.deleted).await,
            Vec::<String>::new()
        );
        assert_eq!(
            stored(&self.store, &self.deleted_objects).await,
            BTreeSet::new(),
            "objects of the deleted workspace remain"
        );
        assert_eq!(
            stored(&self.store, &self.kept_objects).await,
            self.kept_objects
        );
        assert_eq!(fingerprint(pool, self.kept).await, self.kept_rows);
        // Accounts nobody else needs go; the owner, who belongs to the other
        // workspace too, stays.
        assert!(!user_exists(pool, self.only_member).await);
        assert!(!user_exists(pool, self.system_user).await);
        assert!(!user_exists(pool, self.seeded_member).await);
        assert!(user_exists(pool, BOOTSTRAP_OWNER_ID.parse().unwrap()).await);
        let scratch: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM workspace_deletion_objects) + (SELECT count(*) FROM workspace_deletion_users)")
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(scratch, 0);

        let deletion = self.progress().await;
        assert_eq!(deletion["phase"], "completed");
        assert_eq!(deletion["requested_by"], "operator");
        assert!(deletion["completed_at"].is_string());
        assert!(deletion["rows_deleted"].as_i64().unwrap() > 100);
        assert!(deletion["objects_deleted"].as_u64().unwrap() >= self.deleted_objects.len() as u64);
        assert_eq!(deletion["objects_remaining"], 0);
        // The two people only it had, and its system user.
        assert_eq!(deletion["users_deleted"], 3);
        let (status, _) =
            answer(operator(&self.base, reqwest::Method::GET, &self.deleted.to_string()).await)
                .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // The ID is not handed out again.
        let recreated = Client::new()
            .put(format!("{}/operator/workspaces/{}", self.base, self.deleted))
            .bearer_auth(OPERATOR_SECRET)
            .json(&json!({ "name": "Again", "login_identifier": "again.example", "owner_email": "again@example.test" }))
            .send()
            .await
            .unwrap();
        assert_eq!(
            refusal(recreated).await,
            (StatusCode::CONFLICT, "workspace_deleted".to_owned())
        );
        // A repeated deletion request reports the finished one.
        let (status, repeated) = answer(
            operator(
                &self.base,
                reqwest::Method::DELETE,
                &self.deleted.to_string(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(repeated["phase"], "completed");
    }
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn deleting_a_suspended_workspace_removes_its_rows_objects_and_unneeded_accounts(
    pool: PgPool,
) {
    let mut deletion = Deletion::seed(&pool).await;
    let base = deletion.base.clone();
    let base = &base;
    let target = deletion.deleted.to_string();

    // Deleting takes two steps, and the deployment's own workspace none.
    assert_eq!(
        refusal(operator(base, reqwest::Method::DELETE, &target).await).await,
        (StatusCode::CONFLICT, "workspace_not_suspended".to_owned())
    );
    operator(
        base,
        reqwest::Method::POST,
        &format!("{}/suspend", deletion.kept),
    )
    .await;
    assert_eq!(
        refusal(operator(base, reqwest::Method::DELETE, &deletion.kept.to_string()).await).await,
        (
            StatusCode::CONFLICT,
            "bootstrap_workspace_protected".to_owned()
        )
    );
    operator(
        base,
        reqwest::Method::POST,
        &format!("{}/resume", deletion.kept),
    )
    .await;
    // That suspension is in the bootstrap workspace's audit log, and resuming
    // prepares the workspace again; compare against what it left.
    deletion.kept_rows = fingerprint(&pool, deletion.kept).await;

    let requested = deletion.suspend_and_delete().await;
    assert_eq!(requested["workspace_id"], target);
    assert_eq!(requested["phase"], "rows");
    let (_, shown) = answer(operator(base, reqwest::Method::GET, &target).await).await;
    assert_eq!(shown["state"], "deleting");
    for action in ["resume", "suspend"] {
        assert_eq!(
            refusal(operator(base, reqwest::Method::POST, &format!("{target}/{action}")).await)
                .await,
            (
                StatusCode::CONFLICT,
                "workspace_deletion_in_progress".to_owned()
            ),
            "{action}"
        );
    }
    // Members of a workspace being deleted see it as suspended.
    assert_eq!(
        refusal(
            client(deletion.deleted)
                .get(format!("{base}/blueprints"))
                .send()
                .await
                .unwrap()
        )
        .await,
        suspended()
    );

    let mut runs = 0;
    while deletion.run("worker", DeletionRunLimits::default()).await != DeletionRun::Completed {
        runs += 1;
        assert!(runs < 100, "the deletion does not finish");
    }
    deletion.assert_deleted(&pool).await;
    deletion.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_interrupted_deletion_carries_on_after_a_crash_and_a_storage_outage(pool: PgPool) {
    let deletion = Deletion::seed(&pool).await;
    deletion.suspend_and_delete().await;

    // A worker stops after a few small steps.
    let small = DeletionRunLimits {
        row_batch: 3,
        object_batch: 2,
        steps: 4,
    };
    assert_eq!(deletion.run("first", small).await, DeletionRun::Paused);
    let progress = deletion.progress().await;
    assert_eq!(progress["phase"], "rows");
    assert!(progress["rows_deleted"].as_i64().unwrap() > 0);
    assert!(!tables_with_rows(&pool, deletion.deleted).await.is_empty());

    // Another dies holding the lease. Nobody takes the deletion over until
    // the lease runs out.
    let crashed = deletion
        .repository
        .claim_workspace_deletion("crashed", Duration::from_secs(60))
        .await
        .unwrap()
        .expect("the deletion is due");
    drop(crashed);
    assert_eq!(
        deletion.run("second", DeletionRunLimits::default()).await,
        DeletionRun::Idle
    );
    sqlx::query("UPDATE workspace_deletions SET lease_until = clock_timestamp() - interval '1 second' WHERE id = $1")
        .bind(deletion.deleted)
        .execute(&pool)
        .await
        .unwrap();

    // Object storage is down: the rows go, the objects wait.
    deletion.store.set_available(false);
    while deletion.progress().await["phase"] == "rows" {
        assert_eq!(
            deletion.run("second", DeletionRunLimits::default()).await,
            DeletionRun::Paused
        );
    }
    let progress = deletion.progress().await;
    assert_eq!(progress["phase"], "objects");
    assert_eq!(progress["last_error_code"], "object_storage_unavailable");
    assert!(
        progress["objects_remaining"].as_i64().unwrap() >= deletion.deleted_objects.len() as i64
    );
    assert_eq!(
        tables_with_rows(&pool, deletion.deleted).await,
        Vec::<String>::new()
    );
    // The failed step is retried later, not at once.
    assert_eq!(
        deletion.run("second", DeletionRunLimits::default()).await,
        DeletionRun::Idle
    );

    deletion.store.set_available(true);
    sqlx::query("UPDATE workspace_deletions SET available_at = clock_timestamp() WHERE id = $1")
        .bind(deletion.deleted)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        deletion.run("third", DeletionRunLimits::default()).await,
        DeletionRun::Completed
    );
    let progress = deletion.progress().await;
    assert_eq!(progress["last_error_code"], Value::Null);
    deletion.assert_deleted(&pool).await;
    deletion.server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn every_object_key_column_is_classified(pool: PgPool) {
    let columns: BTreeSet<(String, String)> = sqlx::query_as(
        "SELECT c.table_name::text, c.column_name::text FROM information_schema.columns c WHERE c.table_schema = 'public' AND c.data_type = 'text' AND c.column_name LIKE '%\\_key' \
         AND EXISTS (SELECT 1 FROM information_schema.columns w WHERE w.table_schema = 'public' AND w.table_name = c.table_name AND w.column_name = 'workspace_id')",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    let classified: BTreeSet<(String, String)> = OBJECT_KEY_SOURCES
        .iter()
        .filter_map(|(table, source)| match source {
            ObjectKeys::Column(column) => Some(((*table).to_owned(), (*column).to_owned())),
            _ => None,
        })
        .chain(
            api::repository::NOT_OBJECT_KEY_COLUMNS
                .iter()
                .map(|(table, column)| ((*table).to_owned(), (*column).to_owned())),
        )
        .collect();
    assert_eq!(
        columns.difference(&classified).collect::<Vec<_>>(),
        Vec::<&(String, String)>::new(),
        "say whether these name stored objects in OBJECT_KEY_SOURCES or NOT_OBJECT_KEY_COLUMNS (crates/repository/src/repository/workspace_deletion.rs)"
    );
    assert_eq!(
        classified.difference(&columns).collect::<Vec<_>>(),
        Vec::<&(String, String)>::new(),
        "remove dropped columns from the workspace deletion lists"
    );
    // The schema's foreign keys give an order that empties every table.
    let plan = AttricatRepository::system(pool)
        .workspace_deletion_plan()
        .await
        .unwrap();
    assert!(plan.tables().count() > 100);
}

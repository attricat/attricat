#![allow(dead_code, unused_imports)]

mod database;
mod extension_fixtures;
mod members;
mod mock_tls;
mod requests;

pub mod fake_oidc;

pub use database::*;
pub use extension_fixtures::*;
pub use members::*;
pub use mock_tls::*;
pub use requests::*;

use sqlx::AssertSqlSafe;
use std::{net::SocketAddr, sync::Arc};

use tokio::sync::Mutex;

use api::{
    extension_registry::{
        DiscoveredRelease, DiscoveredSolutionPack, ExtensionIcon, GitHubRegistry, GitHubRepository,
        RegistryError, ReleaseAsset, ReviewedSolutionPackVersion, parse_solution_packs,
    },
    extension_runtime::{ExtensionRuntime, ExtensionRuntimeConfig},
    file_access::{AllowFileAccess, FileAccessPolicy},
    http::OperatorToken,
    http::{AppState, BuildInfo, StreamControl, router},
    mail::{MailDelivery, MailError},
    repository::AttricatRepository,
    solution_pack_extensions::OfficialExtensionReleases,
    solution_pack_installs::SolutionPackReleases,
    storage::{FakeObjectStore, ObjectStore},
    telemetry::init_metrics,
};
use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderValue};
pub use reqwest::{Client, StatusCode};
pub use serde_json::{Value, json};
pub use sqlx::PgPool;
pub use tokio::{net::TcpListener, task::JoinHandle};
pub use uuid::Uuid;

/// The icon every fake pack that names one serves.
pub const FAKE_PACK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"/>"#;

/// An in-memory solution-pack catalogue. It lists nothing until a test
/// publishes packs.
#[derive(Default)]
pub struct FakeSolutionPacks {
    packs: std::sync::Mutex<Vec<(Value, Vec<u8>)>>,
    unavailable: std::sync::atomic::AtomicBool,
}

impl FakeSolutionPacks {
    /// Lists version 1.0.0 of a pack; its digest is that of `archive`.
    pub fn publish(&self, id: &str, prefix: &str, prerequisites: &[&str], archive: Vec<u8>) {
        use sha2::Digest as _;
        let entry = json!({
            "id": id, "name": format!("{id} pack"), "description": "Test pack",
            "repository": "attricat/solution-packs", "default_prefix": prefix,
            "sample_data": true,
            "versions": [{
                "version": "1.0.0", "tag": format!("{prefix}-v1.0.0"),
                "asset": format!("{prefix}.tar.zst"),
                "sha256": hex::encode(sha2::Sha256::digest(&archive)),
                "host_api": "*", "attricat": "*",
                "prerequisites": prerequisites.iter()
                    .map(|id| json!({"id": id, "version": "^1.0"})).collect::<Vec<_>>(),
            }],
        });
        self.packs.lock().unwrap().push((entry, archive));
    }

    /// Replaces a listed archive without reviewing it again.
    pub fn replace_archive(&self, id: &str, archive: Vec<u8>) {
        let mut packs = self.packs.lock().unwrap();
        packs
            .iter_mut()
            .find(|(entry, _)| entry["id"] == id)
            .unwrap()
            .1 = archive;
    }

    /// Names an icon for a listed pack, which the catalogue then serves as
    /// [`FAKE_PACK_ICON`].
    pub fn set_icon(&self, id: &str, path: &str) {
        let mut packs = self.packs.lock().unwrap();
        packs
            .iter_mut()
            .find(|(entry, _)| entry["id"] == id)
            .unwrap()
            .0["icon"] = json!(path);
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable
            .store(unavailable, std::sync::atomic::Ordering::SeqCst);
    }

    fn check_available(&self) -> Result<(), RegistryError> {
        if self.unavailable.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(RegistryError::Unavailable);
        }
        Ok(())
    }
}

#[async_trait]
impl SolutionPackReleases for FakeSolutionPacks {
    async fn packs(&self) -> Result<Vec<DiscoveredSolutionPack>, RegistryError> {
        self.check_available()?;
        let entries: Vec<Value> = self
            .packs
            .lock()
            .unwrap()
            .iter()
            .map(|(entry, _)| entry.clone())
            .collect();
        parse_solution_packs(
            &serde_json::to_vec(&json!({"registry_version": 2, "solution_packs": entries}))
                .unwrap(),
        )
    }

    async fn download(
        &self,
        pack: &DiscoveredSolutionPack,
        _: &ReviewedSolutionPackVersion,
    ) -> Result<Vec<u8>, RegistryError> {
        self.check_available()?;
        let packs = self.packs.lock().unwrap();
        Ok(packs
            .iter()
            .find(|(entry, _)| entry["id"] == pack.id)
            .unwrap()
            .1
            .clone())
    }

    async fn icon(&self, pack: &DiscoveredSolutionPack) -> Result<ExtensionIcon, RegistryError> {
        self.check_available()?;
        let (_, media_type) = pack.icon_path().ok_or(RegistryError::NotFound)?;
        Ok(ExtensionIcon {
            media_type,
            bytes: FAKE_PACK_ICON.as_bytes().to_vec().into(),
        })
    }
}

/// An in-memory official extension registry. It lists no extensions until a
/// test publishes releases, so tests never reach GitHub.
#[derive(Default)]
pub struct FakeOfficialExtensions {
    releases: std::sync::Mutex<Vec<(String, DiscoveredRelease, Vec<u8>)>>,
    unavailable: std::sync::atomic::AtomicBool,
    digest_mismatch: std::sync::atomic::AtomicBool,
}

impl FakeOfficialExtensions {
    pub fn publish(&self, extension_id: &str, tag_name: &str, archive: Vec<u8>) {
        let mut releases = self.releases.lock().unwrap();
        let id = releases.len() as u64 + 1;
        releases.push((
            extension_id.to_owned(),
            DiscoveredRelease {
                source: format!("github:attricat/{extension_id}"),
                release_id: id,
                tag_name: tag_name.to_owned(),
                name: tag_name.to_owned(),
                published_at: None,
                asset: ReleaseAsset {
                    id,
                    name: format!("{extension_id}.tar.zst"),
                    download_url: format!(
                        "https://github.com/attricat/{extension_id}/releases/download/{tag_name}/{extension_id}.tar.zst"
                    ),
                    digest: None,
                },
            },
            archive,
        ));
    }

    /// Replaces the asset behind an existing release, as a re-uploaded asset would.
    pub fn replace_archive(&self, extension_id: &str, tag_name: &str, archive: Vec<u8>) {
        let mut releases = self.releases.lock().unwrap();
        let release = releases
            .iter_mut()
            .find(|(id, release, _)| id == extension_id && release.tag_name == tag_name)
            .expect("published release");
        release.2 = archive;
    }

    /// Removes a release from the official registry's reviewed versions.
    pub fn withdraw(&self, extension_id: &str, tag_name: &str) {
        self.releases
            .lock()
            .unwrap()
            .retain(|(id, release, _)| id != extension_id || release.tag_name != tag_name);
    }

    /// Makes downloads fail as they do once a release's reviewed pin changes.
    pub fn set_digest_mismatch(&self, mismatch: bool) {
        self.digest_mismatch
            .store(mismatch, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        self.unavailable
            .store(unavailable, std::sync::atomic::Ordering::SeqCst);
    }

    fn check_available(&self) -> Result<(), RegistryError> {
        if self.unavailable.load(std::sync::atomic::Ordering::SeqCst) {
            Err(RegistryError::Unavailable)
        } else {
            Ok(())
        }
    }
}

#[async_trait]
impl OfficialExtensionReleases for FakeOfficialExtensions {
    async fn releases(&self, extension_id: &str) -> Result<Vec<DiscoveredRelease>, RegistryError> {
        self.check_available()?;
        Ok(self
            .releases
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, _, _)| id == extension_id)
            .map(|(_, release, _)| release.clone())
            .collect())
    }

    async fn download(&self, release: &DiscoveredRelease) -> Result<Vec<u8>, RegistryError> {
        self.check_available()?;
        if self
            .digest_mismatch
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(RegistryError::DigestMismatch);
        }
        self.releases
            .lock()
            .unwrap()
            .iter()
            .find(|(_, candidate, _)| candidate.release_id == release.release_id)
            .map(|(_, _, archive)| archive.clone())
            .ok_or(RegistryError::Unavailable)
    }
}

#[derive(Default)]
pub struct TestMailDelivery {
    workspace_invitation_urls: Mutex<Vec<(String, String)>>,
    workspace_onboarding_urls: Mutex<Vec<(String, String)>>,
    password_changed_recipients: Mutex<Vec<String>>,
    password_reset_recipients: Mutex<Vec<String>>,
    fail_next_delivery: std::sync::atomic::AtomicBool,
}

impl TestMailDelivery {
    pub async fn workspace_invitation_url(&self, recipient: &str) -> Option<String> {
        self.workspace_invitation_urls
            .lock()
            .await
            .iter()
            .rev()
            .find_map(|(delivered_to, url)| (delivered_to == recipient).then(|| url.clone()))
    }

    pub async fn workspace_onboarding_url(&self, recipient: &str) -> Option<String> {
        self.workspace_onboarding_urls
            .lock()
            .await
            .iter()
            .rev()
            .find_map(|(delivered_to, url)| (delivered_to == recipient).then(|| url.clone()))
    }

    /// How many password-changed notices went to `recipient`.
    pub async fn password_changed_notices(&self, recipient: &str) -> usize {
        self.password_changed_recipients
            .lock()
            .await
            .iter()
            .filter(|delivered_to| *delivered_to == recipient)
            .count()
    }

    /// How many password reset links went to `recipient`.
    pub async fn password_resets(&self, recipient: &str) -> usize {
        self.password_reset_recipients
            .lock()
            .await
            .iter()
            .filter(|delivered_to| *delivered_to == recipient)
            .count()
    }

    pub async fn delivered_count(&self) -> usize {
        self.workspace_invitation_urls.lock().await.len()
            + self.workspace_onboarding_urls.lock().await.len()
    }

    /// Makes the next invitation or onboarding email fail.
    pub fn fail_next_delivery(&self) {
        self.fail_next_delivery
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn take_failure(&self) -> Result<(), MailError> {
        if self
            .fail_next_delivery
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Err(MailError::Delivery);
        }
        Ok(())
    }
}

#[async_trait]
impl MailDelivery for TestMailDelivery {
    async fn deliver_password_reset(&self, recipient: &str, _: &str) -> Result<(), MailError> {
        self.password_reset_recipients
            .lock()
            .await
            .push(recipient.to_owned());
        Ok(())
    }
    async fn deliver_workspace_invitation(
        &self,
        recipient: &str,
        invitation_url: &str,
    ) -> Result<(), MailError> {
        self.take_failure()?;
        self.workspace_invitation_urls
            .lock()
            .await
            .push((recipient.to_owned(), invitation_url.to_owned()));
        Ok(())
    }
    async fn deliver_workspace_onboarding(
        &self,
        recipient: &str,
        onboarding_url: &str,
    ) -> Result<(), MailError> {
        self.take_failure()?;
        self.workspace_onboarding_urls
            .lock()
            .await
            .push((recipient.to_owned(), onboarding_url.to_owned()));
        Ok(())
    }

    async fn deliver_password_changed(&self, recipient: &str) -> Result<(), MailError> {
        self.password_changed_recipients
            .lock()
            .await
            .push(recipient.to_owned());
        Ok(())
    }
}

pub async fn start_server(pool: PgPool) -> (String, JoinHandle<()>) {
    start_server_with_data_health_cache_ttl(pool, 0).await
}

pub async fn start_server_with_devtools(pool: PgPool) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store_with_devtools(
        pool,
        0,
        true,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
        true,
    )
    .await
}

pub async fn start_server_with_test_mail(
    pool: PgPool,
    mail_delivery: Arc<TestMailDelivery>,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store(
        pool,
        0,
        true,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        mail_delivery,
    )
    .await
}

pub async fn start_server_with_object_store(
    pool: PgPool,
    object_store: Arc<FakeObjectStore>,
) -> (String, JoinHandle<()>) {
    start_server_with_custom_object_store(pool, object_store).await
}

pub async fn start_server_with_custom_object_store(
    pool: PgPool,
    object_store: Arc<dyn ObjectStore>,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store(
        pool,
        0,
        true,
        object_store,
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
    )
    .await
}

/// A server that holds every new upload for a malware scan, storing files
/// in `object_store` so a test's file worker can scan them.
pub async fn start_server_with_upload_scanning(
    pool: PgPool,
    object_store: Arc<FakeObjectStore>,
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        0,
        true,
        object_store,
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
        false,
        |state| state.repository = state.repository.clone().with_upload_scanning(true),
    )
    .await
}

pub async fn start_server_with_file_access_policy(
    pool: PgPool,
    object_store: Arc<FakeObjectStore>,
    file_access_policy: Arc<dyn FileAccessPolicy>,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store(
        pool,
        0,
        true,
        object_store,
        file_access_policy,
        Arc::new(TestMailDelivery::default()),
    )
    .await
}

/// A cookie-authenticated server whose state `configure` adjusts, for tests of
/// deployment-level settings such as the operator token.
pub async fn start_configured_session_server(
    pool: PgPool,
    mail_delivery: Arc<TestMailDelivery>,
    configure: impl FnOnce(&mut AppState),
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        0,
        false,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        mail_delivery,
        false,
        configure,
    )
    .await
}

/// A server with this object store whose state `configure` adjusts, taking
/// trusted test headers or browser sessions.
pub async fn start_configured_server_with_object_store(
    pool: PgPool,
    allow_trusted_headers: bool,
    object_store: Arc<dyn ObjectStore>,
    configure: impl FnOnce(&mut AppState),
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        0,
        allow_trusted_headers,
        object_store,
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
        false,
        configure,
    )
    .await
}

/// A server with trusted test headers whose state `configure` adjusts.
pub async fn start_configured_trusted_server(
    pool: PgPool,
    configure: impl FnOnce(&mut AppState),
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        0,
        true,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
        false,
        configure,
    )
    .await
}

pub async fn start_session_server(pool: PgPool) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode(pool, 0, false).await
}

pub const METRICS_TOKEN: &str = "test-metrics-token";
/// The operator API token [`with_operator_token`] configures.
pub const OPERATOR_SECRET: &str = "operator-test-token-with-enough-bytes";

/// Accepts [`OPERATOR_SECRET`] on the operator API.
pub fn with_operator_token(state: &mut AppState) {
    state.operator_token = Some(OperatorToken::new(OPERATOR_SECRET));
}

/// A request to `url` that authenticates as the operator.
pub fn operator_request(
    method: reqwest::Method,
    url: impl reqwest::IntoUrl,
) -> reqwest::RequestBuilder {
    Client::new()
        .request(method, url)
        .bearer_auth(OPERATOR_SECRET)
}
/// The `extension_credential_key` every test installs. The key is
/// process-wide and set once, so all tests in the binary must agree on it.
pub const TEST_CREDENTIAL_KEY: [u8; 32] = [9; 32];
pub const BOOTSTRAP_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000002";
/// The default context, seeded by migration `20260814000000_context_hierarchy.sql`.
pub const DEFAULT_CONTEXT_ID: &str = "00000000-0000-4000-8000-000000000001";
pub const BOOTSTRAP_OWNER_ID: &str = "00000000-0000-4000-8000-000000000201";

pub fn bootstrap_workspace_id() -> Uuid {
    BOOTSTRAP_WORKSPACE_ID.parse().unwrap()
}

pub fn bootstrap_owner_id() -> Uuid {
    BOOTSTRAP_OWNER_ID.parse().unwrap()
}

pub async fn start_server_with_data_health_cache_ttl(
    pool: PgPool,
    data_health_cache_ttl_seconds: u64,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode(pool, data_health_cache_ttl_seconds, true).await
}

async fn start_server_with_auth_mode(
    pool: PgPool,
    data_health_cache_ttl_seconds: u64,
    allow_trusted_headers: bool,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store(
        pool,
        data_health_cache_ttl_seconds,
        allow_trusted_headers,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
    )
    .await
}

async fn start_server_with_auth_mode_and_store(
    pool: PgPool,
    data_health_cache_ttl_seconds: u64,
    allow_trusted_headers: bool,
    object_store: Arc<dyn ObjectStore>,
    file_access_policy: Arc<dyn FileAccessPolicy>,
    mail_delivery: Arc<dyn MailDelivery>,
) -> (String, JoinHandle<()>) {
    start_server_with_auth_mode_and_store_with_devtools(
        pool,
        data_health_cache_ttl_seconds,
        allow_trusted_headers,
        object_store,
        file_access_policy,
        mail_delivery,
        false,
    )
    .await
}

async fn start_server_with_auth_mode_and_store_with_devtools(
    pool: PgPool,
    data_health_cache_ttl_seconds: u64,
    allow_trusted_headers: bool,
    object_store: Arc<dyn ObjectStore>,
    file_access_policy: Arc<dyn FileAccessPolicy>,
    mail_delivery: Arc<dyn MailDelivery>,
    devtools_enabled: bool,
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        data_health_cache_ttl_seconds,
        allow_trusted_headers,
        object_store,
        file_access_policy,
        mail_delivery,
        devtools_enabled,
        |_| {},
    )
    .await
}

pub async fn start_server_with_config(
    pool: PgPool,
    configure: impl FnOnce(&mut AppState),
) -> (String, JoinHandle<()>) {
    start_configured_server(
        pool,
        0,
        true,
        Arc::new(FakeObjectStore::available()),
        Arc::new(AllowFileAccess),
        Arc::new(TestMailDelivery::default()),
        false,
        configure,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn start_configured_server(
    pool: PgPool,
    data_health_cache_ttl_seconds: u64,
    allow_trusted_headers: bool,
    object_store: Arc<dyn ObjectStore>,
    file_access_policy: Arc<dyn FileAccessPolicy>,
    mail_delivery: Arc<dyn MailDelivery>,
    devtools_enabled: bool,
    configure: impl FnOnce(&mut AppState),
) -> (String, JoinHandle<()>) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let owner_id = BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap();
    let system = AttricatRepository::system(pool.clone());
    for workspace in system.active_workspace_ids().await.unwrap() {
        system.initialize_workspace(workspace).await.unwrap();
    }
    let membership_id = Uuid::from_u128(0x00000000000040008000000000000202);
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'api-test-owner@example.test') ON CONFLICT (id) DO NOTHING")
        .bind(owner_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3) ON CONFLICT (workspace_id, user_id) DO NOTHING")
        .bind(membership_id)
        .bind(workspace_id)
        .bind(owner_id)
        .execute(&pool)
        .await
        .unwrap();
    let membership_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM workspace_memberships WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(workspace_id)
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000101', 'workspace', $2) ON CONFLICT DO NOTHING")
        .bind(Uuid::from_u128(0x00000000000040008000000000000203))
        .bind(workspace_id)
        .bind(membership_id)
        .execute(&pool)
        .await
        .unwrap();
    AttricatRepository::system(pool.clone())
        .ensure_builtin_permissions()
        .await
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: SocketAddr = listener.local_addr().unwrap();
    let mut state = AppState {
        repository: AttricatRepository::system(pool.clone()),
        agent_provider: None,
        registry: Arc::new(fake_github().await),
        official_registry: "attricat/attricat-extensions"
            .parse::<GitHubRepository>()
            .unwrap(),
        official_extension_releases: Arc::new(FakeOfficialExtensions::default()),
        solution_pack_releases: Arc::new(FakeSolutionPacks::default()),
        extension_runtime: ExtensionRuntime::new(
            object_store.clone(),
            ExtensionRuntimeConfig::default(),
        )
        .unwrap(),
        object_store,
        file_access_policy,
        mail_delivery,
        password_reset_url: "http://127.0.0.1/password-reset/confirm".to_owned(),
        workspace_invitation_url: "http://127.0.0.1/invitations/accept".to_owned(),
        workspace_onboarding_url: "http://127.0.0.1/onboarding".to_owned(),
        cli_login_url: "http://127.0.0.1/cli-login".parse().unwrap(),
        metrics: init_metrics().unwrap(),
        max_preview_relationship_depth: 3,
        max_preview_relationship_items: 10,
        max_record_page_size: 100,
        max_incoming_relationship_page_size: 50,
        max_relationship_facet_nodes: 100,
        max_upload_file_bytes: 50 * 1024 * 1024,
        max_upload_files: 10,
        data_health_cache_ttl_seconds,
        data_health_cache: Default::default(),
        form_assist_permits: Default::default(),
        session_cookie_secure: false,
        allow_trusted_headers,
        request_permits: Arc::new(tokio::sync::Semaphore::new(256)),
        request_timeout: std::time::Duration::from_secs(30),
        stream_control: Default::default(),
        record_stream_control: StreamControl::records(),
        readiness_permits: Arc::new(tokio::sync::Semaphore::new(2)),
        default_body_limit: 2 * 1024 * 1024,
        devtools_enabled,
        demo_mode: false,
        setup_mode: false,
        oidc: None,
        client_ip_header: None,
        operator_token: None,
        solution_pack_catalog: Default::default(),
        bootstrap_workspace_id: bootstrap_workspace_id(),
        metrics_token: Some(OperatorToken::new(METRICS_TOKEN)),
        sample_logins: None,
        client_config: Default::default(),
        build_info: BuildInfo {
            version: env!("CARGO_PKG_VERSION"),
            branch: env!("ATTRICAT_BUILD_BRANCH"),
            commit: env!("ATTRICAT_BUILD_COMMIT"),
        },
        web_dist_dir: None,
    };
    configure(&mut state);
    let router = router(state);
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    // Clients reach the API below `/api`, as the web app and CLI do.
    (format!("http://{address}/api"), server)
}

/// Import tasks [`run_import_tasks`] runs before deciding the queue will not
/// drain.
const MAX_IMPORT_TASKS: usize = 100;

/// Runs queued record-import tasks as the worker would until none is left,
/// and returns the statements they issued. Each task must complete; a queue
/// that still has tasks after [`MAX_IMPORT_TASKS`] fails the test.
pub async fn run_import_tasks(pool: &PgPool) -> u64 {
    use api::{
        record_import_worker::RecordImportTaskHandler,
        round_trips,
        task_queue::TaskKind,
        task_worker::{TaskHandler, TaskOutcome},
    };
    let repository = AttricatRepository::system(pool.clone());
    let handler = RecordImportTaskHandler::new(repository.clone());
    let mut statements = 0;
    for _ in 0..MAX_IMPORT_TASKS {
        let Some(task) = repository
            .claim_task_for_kinds(
                "record-import-test",
                std::time::Duration::from_secs(30),
                &[TaskKind::RecordImportV1],
            )
            .await
            .unwrap()
        else {
            return statements;
        };
        let (outcome, count) = round_trips::measure("test:record_import", async {
            let outcome = handler.handle(task.clone()).await.unwrap();
            (outcome, round_trips::current_round_trips().unwrap())
        })
        .await;
        assert!(matches!(outcome, TaskOutcome::Complete));
        statements += count;
        repository
            .complete_task(task.id, &task.lease_owner, task.lease_token)
            .await
            .unwrap();
    }
    panic!("import tasks were still queued after {MAX_IMPORT_TASKS} of them");
}

pub fn authenticated_client() -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-attricat-user-id",
        HeaderValue::from_static(BOOTSTRAP_OWNER_ID),
    );
    headers.insert(
        "x-attricat-workspace-id",
        HeaderValue::from_static(BOOTSTRAP_WORKSPACE_ID),
    );
    Client::builder().default_headers(headers).build().unwrap()
}

pub async fn create_blueprint(client: &Client, base_url: &str, definition: &str) -> Value {
    let blueprint: Value = client
        .post(format!("{base_url}/blueprints"))
        .json(&json!({ "definition": definition }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    client
        .post(format!(
            "{base_url}/blueprints/{}/versions/{}/publish",
            blueprint["blueprint"]["id"].as_str().unwrap(),
            blueprint["blueprint"]["version"].as_i64().unwrap(),
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

pub async fn create_record(client: &Client, base_url: &str, blueprint: &Value) -> Value {
    client
        .post(format!("{base_url}/v1/records"))
        .json(&json!({
            "blueprint": {
                "code": blueprint["blueprint"]["code"],
                "version": blueprint["blueprint"]["version"],
            },
            "values": [],
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// The latest domain event for `aggregate_id`, optionally of `event_type`.
pub async fn latest_domain_event(
    pool: &PgPool,
    aggregate_id: Uuid,
    event_type: Option<&str>,
) -> api::domain_events::DomainEvent {
    query_domain_event(
        pool,
        "aggregate_id=$1 AND ($2::text IS NULL OR event_type=$2) ORDER BY sequence DESC LIMIT 1",
        aggregate_id,
        event_type,
    )
    .await
}

pub async fn domain_event(pool: &PgPool, id: Uuid) -> api::domain_events::DomainEvent {
    query_domain_event(pool, "id=$1 AND $2::text IS NULL", id, None).await
}

/// Domain events have no SQL row mapping outside the repository, so read the
/// row as JSON.
async fn query_domain_event(
    pool: &PgPool,
    condition: &str,
    id: Uuid,
    text: Option<&str>,
) -> api::domain_events::DomainEvent {
    let row: Value = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT to_jsonb(e) FROM (SELECT id,sequence,workspace_id,occurred_at,event_type,aggregate_kind,aggregate_id,correlation_id,causation_id,source_kind,source_name,metadata,payload FROM domain_events WHERE {condition}) e"
    )))
    .bind(id)
    .bind(text)
    .fetch_one(pool)
    .await
    .unwrap();
    serde_json::from_value(row).unwrap()
}

/// A registry reading from a local stand-in for GitHub, so tests never need the
/// network. Anything not listed here is a 404, as on GitHub.
async fn fake_github() -> GitHubRegistry {
    use axum::{Router, http::StatusCode, response::IntoResponse, routing::get};
    let listing = || async {
        serde_json::json!({"registry_version": 2, "extensions": [{
            "id": "acme.listed",
            "repository": "acme/listed",
            "name": "Listed",
            "description": "An extension two registries list",
            "versions": [{
                "version": "1.0.0",
                "host_api": "^1",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }]
        }]})
        .to_string()
    };
    let app = Router::new()
        .route(
            "/attricat/attricat-extensions/HEAD/registry.json",
            get(listing),
        )
        .route("/acme/example/HEAD/registry.json", get(listing))
        .route(
            "/acme/invalid/HEAD/registry.json",
            get(|| async { "not a registry" }),
        )
        .route(
            "/acme/limited/HEAD/registry.json",
            get(|| async { StatusCode::TOO_MANY_REQUESTS.into_response() }),
        )
        .route("/repos/acme/listed/readme", get(|| async { "# Listed" }))
        .route("/repos/acme/listed/releases", get(|| async { "[]" }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}/", listener.local_addr().unwrap())
        .parse::<reqwest::Url>()
        .unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    GitHubRegistry::with_origins(origin.clone(), origin).unwrap()
}

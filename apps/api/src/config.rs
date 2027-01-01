//! Deployment configuration shared by the API, file worker and migrate
//! binaries.
//!
//! [`Config::load`] reads every setting once at startup. Plain settings come
//! from the process environment, after `.env` is loaded. Secrets come only
//! from files in the Docker secrets directory (`/run/secrets` unless
//! `ATTRICAT_SECRETS_DIR` names another), never from environment variables, so
//! they do not appear in `docker inspect`, process listings or crash dumps.

use std::{
    fmt, fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use secrecy::SecretString;
use uuid::Uuid;

use crate::{
    agents::AgentProviderConfig,
    blueprint_migration_worker::BlueprintMigrationBatchConfig,
    constants::{
        DEFAULT_DATA_HEALTH_CACHE_TTL_SECONDS, DEFAULT_FILE_UPLOAD_MAX_BYTES,
        DEFAULT_FILE_UPLOAD_MAX_FILES, DEFAULT_HTTP_DEFAULT_BODY_BYTES,
        DEFAULT_HTTP_EVENT_STREAM_LIFETIME_SECONDS, DEFAULT_HTTP_MAX_CONCURRENT_REQUESTS,
        DEFAULT_HTTP_MAX_EVENT_STREAMS, DEFAULT_HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL,
        DEFAULT_HTTP_MAX_RECORD_STREAMS, DEFAULT_HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL,
        DEFAULT_HTTP_REQUEST_TIMEOUT_SECONDS, DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE,
        DEFAULT_PREVIEW_RELATIONSHIP_DEPTH, DEFAULT_PREVIEW_RELATIONSHIP_ITEMS,
        DEFAULT_RECORD_PAGE_SIZE, DEFAULT_RELATIONSHIP_FACET_NODES, DISPATCHER_POOL_CONNECTIONS,
        REQUEST_POOL_CONNECTIONS, TASK_POOL_CONNECTIONS,
    },
    event_dispatcher::DispatcherConfig,
    extension_policy::ExtensionPolicy,
    extension_registry::{DEFAULT_OFFICIAL_REGISTRY, GitHubRepository},
    file_worker::WorkerConfig,
    http::{FaroConfig, InterfaceLanguage},
    maintenance::RetentionConfig,
    repository::is_login_identifier,
    storage::StorageConfig,
    task_worker::TaskWorkerConfig,
    telemetry::LogFormat,
};
use attricat_cache::CacheConfig;

mod settings;
mod source;

pub use settings::UnknownSettings;
use source::Source;

pub const DEFAULT_SECRETS_DIR: &str = "/run/secrets";
const MAX_GLOBAL_POOL_CONNECTIONS: u32 = 100;
const DEFAULT_BIND_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 3000);
const DEFAULT_FILE_WORKER_OPERATIONS_BIND_ADDR: SocketAddr =
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 3001);
const DEFAULT_FILE_WORKER_POLL_MILLISECONDS: u64 = 500;
const DEFAULT_FILE_WORKER_CONCURRENCY: usize = 4;
/// The longest a configurable malware-scan timeout may be.
const MAX_FILE_SCAN_TIMEOUT_SECONDS: u64 = 3600;
/// `FILE_SCANNER` values.
const FILE_SCANNER_NONE: &str = "none";
const FILE_SCANNER_CLAMD: &str = "clamd";
/// Each job can hold up to two pool connections, so this bounds the worker's
/// pool well below PostgreSQL's default connection limit.
pub const MAX_FILE_WORKER_CONCURRENCY: usize = 32;
const DEFAULT_WORKSPACE_ID: Uuid = Uuid::from_u128(0x00000000_0000_4000_8000_000000000002);
const DEFAULT_BOOTSTRAP_OWNER_EMAIL: &str = "owner@example.test";
const DEFAULT_BOOTSTRAP_LOGIN_IDENTIFIER: &str = "default.local";
/// Stands for the workspace's ID in `ATTRICAT_BILLING_URL`.
pub const BILLING_WORKSPACE_PLACEHOLDER: &str = "{workspace_id}";

/// Sign-in identifier of the bootstrap workspace in `ATTRICAT_DEMO_MODE`.
const DEMO_LOGIN_IDENTIFIER: &str = "demo.attricat.com";
// Local development defaults: a mail catcher and the Vite dev server.
const DEFAULT_SMTP_HOST: &str = "127.0.0.1";
const DEFAULT_SMTP_PORT: u16 = 1025;
const DEFAULT_SMTP_TLS_MODE: &str = "starttls";
const DEFAULT_MAIL_FROM: &str = "Attricat <no-reply@attricat.local>";
const DEFAULT_PASSWORD_RESET_URL: &str = "http://127.0.0.1:5173/password-reset/confirm";
const DEFAULT_WORKSPACE_INVITATION_URL: &str = "http://127.0.0.1:5173/invitations/accept";
const DEFAULT_WORKSPACE_ONBOARDING_URL: &str = "http://127.0.0.1:5173/onboarding";
/// The web app's pages and public API routes, below `ATTRICAT_WEB_URL`.
const PASSWORD_RESET_PATH: &str = "/password-reset/confirm";
const WORKSPACE_INVITATION_PATH: &str = "/invitations/accept";
const WORKSPACE_ONBOARDING_PATH: &str = "/onboarding";
/// The web app's page that approves a command-line login.
const CLI_LOGIN_PATH: &str = "/cli-login";
const OIDC_CALLBACK_PATH: &str = "/api/auth/oidc/callback";
const PUBLIC_FILE_PATH: &str = "/api/public/extension-files/";
const WEBHOOK_PATH: &str = "/api/public/extension-webhooks/";
const OAUTH_CALLBACK_PATH: &str = "/api/public/extension-oauth/callback";
/// Settings whose development defaults can't deliver a real email.
const REQUIRED_MAIL_SETTINGS: [&str; 5] = [
    "SMTP_HOST",
    "MAIL_FROM",
    "PASSWORD_RESET_URL",
    "WORKSPACE_INVITATION_URL",
    "WORKSPACE_ONBOARDING_URL",
];
/// The [`REQUIRED_MAIL_SETTINGS`] that `ATTRICAT_WEB_URL` provides.
const MAIL_LINK_SETTINGS: [&str; 3] = [
    "PASSWORD_RESET_URL",
    "WORKSPACE_INVITATION_URL",
    "WORKSPACE_ONBOARDING_URL",
];
/// The operator token can create workspaces, so a short one is refused.
const OPERATOR_API_TOKEN_MIN_BYTES: usize = 32;

/// Names of the files the secrets directory may hold.
pub mod secret {
    pub const DATABASE_URL: &str = "database_url";
    pub const S3_SECRET_ACCESS_KEY: &str = "s3_secret_access_key";
    pub const SMTP_PASSWORD: &str = "smtp_password";
    pub const LLM_API_KEY: &str = "llm_api_key";
    pub const REDIS_URL: &str = "redis_url";
    pub const BOOTSTRAP_OWNER_PASSWORD: &str = "bootstrap_owner_password";
    pub const E2E_FIXTURE_PASSWORD: &str = "e2e_fixture_password";
    pub const FILE_WORKER_METRICS_TOKEN: &str = "file_worker_metrics_token";
    pub const EXTENSION_CREDENTIAL_KEY: &str = "extension_credential_key";
    pub const OPERATOR_API_TOKEN: &str = "operator_api_token";
    pub const API_METRICS_TOKEN: &str = "api_metrics_token";
    pub const IDENTITY_PROVIDER_CREDENTIAL_KEY: &str = "identity_provider_credential_key";
    pub const TWO_STEP_CREDENTIAL_KEY: &str = "two_step_credential_key";
}

/// Environment variables named after a secret. Startup refuses them rather
/// than silently ignoring a credential an operator meant to apply.
/// `DATABASE_URL` is absent: SQLx tooling and tests still read it, so the
/// binaries ignore it instead.
const SECRET_VARIABLES: [(&str, &str); 12] = [
    ("S3_SECRET_ACCESS_KEY", secret::S3_SECRET_ACCESS_KEY),
    ("SMTP_PASSWORD", secret::SMTP_PASSWORD),
    ("LLM_API_KEY", secret::LLM_API_KEY),
    ("REDIS_URL", secret::REDIS_URL),
    (
        "ATTRICAT_BOOTSTRAP_OWNER_PASSWORD",
        secret::BOOTSTRAP_OWNER_PASSWORD,
    ),
    (
        "ATTRICAT_E2E_FIXTURE_PASSWORD",
        secret::E2E_FIXTURE_PASSWORD,
    ),
    (
        "FILE_WORKER_METRICS_TOKEN",
        secret::FILE_WORKER_METRICS_TOKEN,
    ),
    ("API_METRICS_TOKEN", secret::API_METRICS_TOKEN),
    ("OPERATOR_API_TOKEN", secret::OPERATOR_API_TOKEN),
    ("EXTENSION_CREDENTIAL_KEY", secret::EXTENSION_CREDENTIAL_KEY),
    (
        "IDENTITY_PROVIDER_CREDENTIAL_KEY",
        secret::IDENTITY_PROVIDER_CREDENTIAL_KEY,
    ),
    ("TWO_STEP_CREDENTIAL_KEY", secret::TWO_STEP_CREDENTIAL_KEY),
];

/// Every setting the binaries read. Each binary loads all of it, so one
/// deployment environment configures and validates every role the same way.
pub struct Config {
    /// Variables that look like settings but are none, such as a misspelling.
    pub unknown_settings: UnknownSettings,
    pub telemetry: TelemetryConfig,
    pub database: DatabaseConfig,
    pub storage: StorageConfig,
    pub http: HttpConfig,
    pub bootstrap: BootstrapConfig,
    pub mail: MailConfig,
    pub cache: CacheConfig,
    /// `None` when no `llm_api_key` secret is configured: agents are then
    /// unavailable.
    pub agent_provider: Option<AgentProviderConfig>,
    pub extensions: ExtensionsConfig,
    pub retention: RetentionConfig,
    pub event_dispatcher: DispatcherConfig,
    pub task_worker: TaskWorkerConfig,
    pub blueprint_migration: BlueprintMigrationBatchConfig,
    pub file_worker: FileWorkerConfig,
    /// `None` unless `FILE_SCANNER` names a scanner: uploads are then used
    /// without a malware scan.
    pub file_scanning: Option<FileScanningConfig>,
}

/// The malware scanner new uploads wait for. The API holds uploads for it
/// and the file worker scans them, so both read the same settings.
pub struct FileScanningConfig {
    pub scanner: FileScannerConfig,
    /// How long one scan may take before it is tried again later.
    pub timeout: Duration,
}

pub enum FileScannerConfig {
    /// A ClamAV `clamd` daemon at `address` (`host:port`), over TCP.
    Clamd { address: String },
}

pub struct TelemetryConfig {
    /// `RUST_LOG` directives.
    pub log_filter: Option<String>,
    pub log_format: LogFormat,
    pub otlp_traces_endpoint: Option<String>,
}

pub struct DatabaseConfig {
    pub url: SecretString,
    pub request_pool_connections: u32,
    pub task_pool_connections: u32,
    pub dispatcher_pool_connections: u32,
    pub auto_migrate: bool,
}

/// Deployment settings for signing in through workspaces' identity providers.
/// Without them, workspaces can store a provider but cannot use it.
pub struct OidcConfig {
    /// `OIDC_CALLBACK_URL`, ending in `/api/auth/oidc/callback`.
    pub callback_url: url::Url,
    /// `OIDC_ALLOWED_PRIVATE_HOSTS`, comma-separated.
    pub allowed_private_hosts: Vec<String>,
    /// The contents of the PEM file named by `OIDC_CA_FILE`.
    pub extra_root_certificates_pem: Option<Vec<u8>>,
    /// The `identity_provider_credential_key` secret.
    pub credential_key: [u8; 32],
}

pub struct HttpConfig {
    pub bind_addr: SocketAddr,
    pub web_dist_dir: Option<String>,
    /// `None` leaves the web app's language to the browser.
    pub default_language: Option<InterfaceLanguage>,
    /// `ATTRICAT_FARO_URL`: the Grafana Faro collector browsers report to.
    /// `None` keeps browser telemetry off.
    pub faro: Option<FaroConfig>,
    pub session_cookie_secure: bool,
    /// `ATTRICAT_WEB_URL`: the origin people open the web app at. The other
    /// public URLs default to their paths below it.
    pub web_url: Option<String>,
    /// `ATTRICAT_BILLING_URL`: where a workspace's billing is managed, with
    /// [`BILLING_WORKSPACE_PLACEHOLDER`] for the workspace's ID. `None`
    /// offers no billing link.
    pub billing_url: Option<String>,
    /// `CLI_LOGIN_URL`: the web page that approves `acli login`. Defaults to
    /// `/cli-login` on `ATTRICAT_WEB_URL`, or beside `WORKSPACE_INVITATION_URL`.
    pub cli_login_url: url::Url,
    pub devtools_enabled: bool,
    /// `ATTRICAT_SETUP_MODE`: allows setup-only operations, such as the
    /// catalog reset, for a deployment that holds no data worth keeping yet.
    pub setup_mode: bool,
    pub operator_api_token: Option<SecretString>,
    /// Bearer token of `/metrics`, which stays closed without it.
    pub api_metrics_token: Option<SecretString>,
    pub oidc: Option<OidcConfig>,
    /// `TRUSTED_CLIENT_IP_HEADER`, set by the reverse proxy in front of the
    /// API. Sign-in attempts are limited per client address only with it.
    pub client_ip_header: Option<axum::http::HeaderName>,
    /// The `two_step_credential_key` secret, which encrypts authenticator
    /// secrets. Two-step login is unavailable without it.
    pub two_step_credential_key: Option<[u8; 32]>,
    pub request_timeout: Duration,
    pub max_concurrent_requests: usize,
    pub default_body_limit: usize,
    pub max_event_streams: usize,
    pub max_event_streams_per_principal: usize,
    pub max_record_streams: usize,
    pub max_record_streams_per_principal: usize,
    pub event_stream_lifetime: Duration,
    pub max_preview_relationship_depth: u8,
    pub max_preview_relationship_items: u32,
    pub max_record_page_size: u32,
    pub max_incoming_relationship_page_size: u32,
    pub max_relationship_facet_nodes: u32,
    pub max_upload_file_bytes: u64,
    pub max_upload_files: usize,
    pub data_health_cache_ttl_seconds: u64,
}

pub struct BootstrapConfig {
    pub workspace_id: Uuid,
    pub workspace_name: String,
    /// Sign-in identifier, applied at every start. Trimmed and lowercased.
    pub login_identifier: String,
    /// The web sign-in skips the workspace step and opens this workspace.
    /// Implied by `demo_mode`.
    pub single_workspace: bool,
    /// Trimmed and lowercased.
    pub owner_email: String,
    pub owner_id: Option<Uuid>,
    pub owner_password: Option<SecretString>,
    pub demo_mode: bool,
    /// Implied by `demo_mode`; requires `owner_password`.
    pub sample_accounts: bool,
    pub e2e_fixture: Option<E2eFixture>,
}

/// An independent principal for browser E2E fixture setup.
pub struct E2eFixture {
    /// Trimmed and lowercased.
    pub email: String,
    pub password: SecretString,
}

pub struct MailConfig {
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls_mode: String,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<SecretString>,
    pub from: String,
    pub password_reset_url: String,
    pub workspace_invitation_url: String,
    pub workspace_onboarding_url: String,
    /// Which of [`REQUIRED_MAIL_SETTINGS`] fell back to a development default.
    unset_settings: Vec<&'static str>,
}

pub struct ExtensionsConfig {
    pub official_registry: GitHubRepository,
    pub policy: ExtensionPolicy,
    /// `INSTALL_DEFAULT_EXTENSIONS`: whether every workspace is given the
    /// default extensions from the official registry.
    pub install_defaults: bool,
    /// Development only: solution packs install locally built extensions
    /// from this directory. Requires `ATTRICAT_DEVTOOLS`.
    pub local_extensions_dir: Option<String>,
    /// `SOLUTION_PACK_CATALOG_DIR`: the reviewed pack archives, with their
    /// `catalog.json`, that the operator API can install.
    pub solution_pack_catalog_dir: Option<String>,
    /// Development only: the solution pack catalogue is read from this
    /// directory's `registry.json`. Requires `ATTRICAT_DEVTOOLS`.
    pub local_packs_dir: Option<String>,
    /// AES-256 key encrypting extension connection credentials; without it
    /// connections cannot be created or used.
    pub credential_key: Option<[u8; 32]>,
    /// Externally reachable base URL of extension-issued public file links
    /// (`EXTENSION_PUBLIC_FILE_BASE_URL`, ending in
    /// `/api/public/extension-files/`); without it links are unavailable.
    pub public_file_base_url: Option<url::Url>,
    /// Externally reachable base URL of extension webhook endpoints
    /// (`EXTENSION_WEBHOOK_BASE_URL`, ending in
    /// `/api/public/extension-webhooks/`). Without it, operators get each
    /// endpoint's path and prefix their public origin themselves.
    pub webhook_base_url: Option<url::Url>,
    /// Externally reachable URL of the public OAuth callback
    /// (`EXTENSION_OAUTH_CALLBACK_URL`, the `/api/public/extension-oauth/callback`
    /// route), which operators register as their apps' redirect URI. Without
    /// it, authorization-code connections are authorized by pasting codes.
    pub oauth_callback_url: Option<url::Url>,
    /// Where the callback sends the browser afterwards
    /// (`EXTENSION_OAUTH_RETURN_URL`, the web app's `/manage/extensions/`,
    /// ending in '/'). Defaults to that path on the callback URL's origin.
    pub oauth_return_url: Option<url::Url>,
    /// Development only: egress overrides that let the extension broker
    /// reach local marketplace mocks. Requires `ATTRICAT_DEVTOOLS`.
    pub development_egress: Option<DevelopmentEgressConfig>,
    /// `EXTENSION_PRIVATE_EGRESS_CA_FILE`: a PEM bundle of certificate
    /// authorities the broker trusts for approved private destinations only.
    pub private_egress_ca_file: Option<String>,
}

/// `EXTENSION_DEV_EGRESS_RESOLVE` (`host=ip:port,*.suffix=ip:port`) and
/// `EXTENSION_DEV_EGRESS_CA_FILE` (a PEM bundle).
pub struct DevelopmentEgressConfig {
    pub resolve: Vec<(String, SocketAddr)>,
    pub ca_file: Option<String>,
}

pub struct FileWorkerConfig {
    pub worker: WorkerConfig,
    pub operations_bind_addr: SocketAddr,
    /// Required when `operations_bind_addr` is not loopback.
    pub metrics_token: Option<SecretString>,
    pub poll_interval: Duration,
    /// Jobs one process runs at once.
    pub concurrency: usize,
}

pub struct ConfigError(String);

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// `main` reports a returned error with `Debug`; show operators the message.
impl fmt::Debug for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

impl From<String> for ConfigError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for ConfigError {
    fn from(message: &str) -> Self {
        Self(message.to_owned())
    }
}

impl Config {
    /// Refuses to serve with development mail defaults outside development:
    /// invitations and password resets would otherwise fail, or carry links to
    /// localhost, only once someone needs them. A demo sends no mail.
    pub fn ensure_mail_configured(&self) -> Result<(), ConfigError> {
        if self.http.devtools_enabled
            || self.bootstrap.demo_mode
            || self.mail.unset_settings.is_empty()
        {
            return Ok(());
        }
        Err(format!(
            "set {} to send email (ATTRICAT_WEB_URL provides every link); only ATTRICAT_DEVTOOLS may use the development defaults",
            self.mail.unset_settings.join(", ")
        )
        .into())
    }

    /// Loads `.env` when present, then reads the process environment and the
    /// secrets directory.
    pub fn load() -> Result<Self, ConfigError> {
        dotenvy::dotenv().ok();
        let vars = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        Self::from_source(&Source::new(vars))
    }

    fn from_source(source: &Source) -> Result<Self, ConfigError> {
        source.reject_secret_variables()?;
        let get = |name: &str| source.owned(name);
        let web_url = web_url(source)?;
        let web_url = web_url.as_ref();

        let devtools_enabled = source.boolean("ATTRICAT_DEVTOOLS", false)?;
        let demo_mode = source.boolean("ATTRICAT_DEMO_MODE", false)?;
        let mut agent_provider =
            AgentProviderConfig::from_values(get, source.secret(secret::LLM_API_KEY)?)
                .map_err(|error| format!("invalid agent provider configuration: {error}"))?;
        // Demo visitors share accounts, so the agent may only read there.
        if let Some(config) = &mut agent_provider {
            config.read_only = demo_mode;
        }

        let local_extensions_dir = source.owned("SOLUTION_PACK_LOCAL_EXTENSIONS_DIR");
        if local_extensions_dir.is_some() && !devtools_enabled {
            return Err(
                "SOLUTION_PACK_LOCAL_EXTENSIONS_DIR requires ATTRICAT_DEVTOOLS=true".into(),
            );
        }

        let local_packs_dir = source.owned("SOLUTION_PACK_LOCAL_PACKS_DIR");
        if local_packs_dir.is_some() && !devtools_enabled {
            return Err("SOLUTION_PACK_LOCAL_PACKS_DIR requires ATTRICAT_DEVTOOLS=true".into());
        }

        Ok(Self {
            unknown_settings: UnknownSettings::among(&source.vars),
            telemetry: TelemetryConfig {
                log_filter: source.owned("RUST_LOG"),
                log_format: log_format(source)?,
                otlp_traces_endpoint: source.owned("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"),
            },
            database: DatabaseConfig {
                url: source.required_secret(secret::DATABASE_URL)?,
                request_pool_connections: source.pool_connections(
                    "DATABASE_REQUEST_POOL_CONNECTIONS",
                    REQUEST_POOL_CONNECTIONS,
                )?,
                task_pool_connections: source
                    .pool_connections("DATABASE_TASK_POOL_CONNECTIONS", TASK_POOL_CONNECTIONS)?,
                dispatcher_pool_connections: source.pool_connections(
                    "DATABASE_DISPATCHER_POOL_CONNECTIONS",
                    DISPATCHER_POOL_CONNECTIONS,
                )?,
                auto_migrate: source.boolean("ATTRICAT_AUTO_MIGRATE", true)?,
            },
            storage: StorageConfig::from_values(get, source.secret(secret::S3_SECRET_ACCESS_KEY)?)
                .map_err(|error| format!("invalid object storage configuration: {error}"))?,
            http: HttpConfig {
                bind_addr: source.parsed("BIND_ADDR", DEFAULT_BIND_ADDR)?,
                web_dist_dir: source.owned("WEB_DIST_DIR"),
                default_language: default_language(source)?,
                faro: faro(source)?,
                session_cookie_secure: source.boolean("SESSION_COOKIE_SECURE", true)?,
                web_url: web_url.map(|url| url.origin().ascii_serialization()),
                billing_url: billing_url(source)?,
                cli_login_url: cli_login_url(source, web_url)?,
                devtools_enabled,
                setup_mode: source.boolean("ATTRICAT_SETUP_MODE", false)?,
                operator_api_token: operator_api_token(source)?,
                api_metrics_token: source.secret(secret::API_METRICS_TOKEN)?,
                oidc: oidc_config(source, web_url)?,
                client_ip_header: source
                    .var("TRUSTED_CLIENT_IP_HEADER")
                    .map(str::parse)
                    .transpose()
                    .map_err(|_| "TRUSTED_CLIENT_IP_HEADER must be a valid header name")?,
                two_step_credential_key: source
                    .secret(secret::TWO_STEP_CREDENTIAL_KEY)?
                    .map(|secret| {
                        base64_key(&secret).ok_or(
                            "the two_step_credential_key secret must be 32 base64-encoded bytes",
                        )
                    })
                    .transpose()?,
                request_timeout: Duration::from_secs(source.positive(
                    "HTTP_REQUEST_TIMEOUT_SECONDS",
                    DEFAULT_HTTP_REQUEST_TIMEOUT_SECONDS as u64,
                )?),
                max_concurrent_requests: source.positive(
                    "HTTP_MAX_CONCURRENT_REQUESTS",
                    DEFAULT_HTTP_MAX_CONCURRENT_REQUESTS,
                )?,
                default_body_limit: source
                    .positive("HTTP_DEFAULT_BODY_BYTES", DEFAULT_HTTP_DEFAULT_BODY_BYTES)?,
                max_event_streams: source
                    .positive("HTTP_MAX_EVENT_STREAMS", DEFAULT_HTTP_MAX_EVENT_STREAMS)?,
                max_event_streams_per_principal: source.positive(
                    "HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL",
                    DEFAULT_HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL,
                )?,
                max_record_streams: source
                    .positive("HTTP_MAX_RECORD_STREAMS", DEFAULT_HTTP_MAX_RECORD_STREAMS)?,
                max_record_streams_per_principal: source.positive(
                    "HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL",
                    DEFAULT_HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL,
                )?,
                event_stream_lifetime: Duration::from_secs(source.positive(
                    "HTTP_EVENT_STREAM_LIFETIME_SECONDS",
                    DEFAULT_HTTP_EVENT_STREAM_LIFETIME_SECONDS,
                )?),
                max_preview_relationship_depth: source.parsed(
                    "PREVIEW_MAX_RELATIONSHIP_DEPTH",
                    DEFAULT_PREVIEW_RELATIONSHIP_DEPTH,
                )?,
                max_preview_relationship_items: source.positive(
                    "PREVIEW_MAX_RELATIONSHIP_ITEMS",
                    DEFAULT_PREVIEW_RELATIONSHIP_ITEMS,
                )?,
                max_record_page_size: source
                    .positive("RECORD_MAX_PAGE_SIZE", DEFAULT_RECORD_PAGE_SIZE)?,
                max_incoming_relationship_page_size: source.positive(
                    "INCOMING_RELATIONSHIP_MAX_PAGE_SIZE",
                    DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE,
                )?,
                max_relationship_facet_nodes: source.positive(
                    "RELATIONSHIP_FACET_MAX_NODES",
                    DEFAULT_RELATIONSHIP_FACET_NODES,
                )?,
                max_upload_file_bytes: source.positive(
                    "FILE_UPLOAD_MAX_BYTES",
                    DEFAULT_FILE_UPLOAD_MAX_BYTES as u64,
                )?,
                max_upload_files: source
                    .positive("FILE_UPLOAD_MAX_FILES", DEFAULT_FILE_UPLOAD_MAX_FILES)?,
                data_health_cache_ttl_seconds: source.parsed(
                    "DATA_HEALTH_CACHE_TTL_SECONDS",
                    DEFAULT_DATA_HEALTH_CACHE_TTL_SECONDS,
                )?,
            },
            bootstrap: bootstrap(source, demo_mode)?,
            mail: MailConfig {
                // Checked here, or the first email to use one fails after its
                // token was already issued.
                password_reset_url: mail_url(source, web_url, "PASSWORD_RESET_URL", PASSWORD_RESET_PATH, DEFAULT_PASSWORD_RESET_URL)?,
                workspace_invitation_url: mail_url(source, web_url, "WORKSPACE_INVITATION_URL", WORKSPACE_INVITATION_PATH, DEFAULT_WORKSPACE_INVITATION_URL)?,
                workspace_onboarding_url: mail_url(source, web_url, "WORKSPACE_ONBOARDING_URL", WORKSPACE_ONBOARDING_PATH, DEFAULT_WORKSPACE_ONBOARDING_URL)?,
                smtp_host: source.var("SMTP_HOST").unwrap_or(DEFAULT_SMTP_HOST).to_owned(),
                smtp_port: source.parsed("SMTP_PORT", DEFAULT_SMTP_PORT)?,
                smtp_tls_mode: source.var("SMTP_TLS_MODE").unwrap_or(DEFAULT_SMTP_TLS_MODE).to_owned(),
                smtp_username: get("SMTP_USERNAME"),
                smtp_password: source.secret(secret::SMTP_PASSWORD)?,
                from: source.var("MAIL_FROM").unwrap_or(DEFAULT_MAIL_FROM).to_owned(),
                unset_settings: REQUIRED_MAIL_SETTINGS
                    .into_iter()
                    .filter(|name| source.var(name).is_none())
                    .filter(|name| web_url.is_none() || !MAIL_LINK_SETTINGS.contains(name))
                    .collect(),
            },
            cache: CacheConfig::parse(
                source.var("CACHE_BACKEND"),
                source
                    .secret(secret::REDIS_URL)?
                    .as_ref()
                    .map(secrecy::ExposeSecret::expose_secret),
                source.var("CACHE_MAX_ENTRIES"),
                source.var("CACHE_KEY_PREFIX"),
            )?,
            agent_provider,
            extensions: ExtensionsConfig {
                official_registry: source
                    .var("EXTENSION_OFFICIAL_REGISTRY")
                    .unwrap_or(DEFAULT_OFFICIAL_REGISTRY)
                    .parse()
                    .map_err(|error| format!("invalid EXTENSION_OFFICIAL_REGISTRY: {error}"))?,
                policy: ExtensionPolicy::parse(
                    source.var("EXTENSIONS_MODE"),
                    source.var("EXTENSION_DENYLIST"),
                )?,
                install_defaults: source.boolean("INSTALL_DEFAULT_EXTENSIONS", true)?,
                local_extensions_dir,
                solution_pack_catalog_dir: source.owned("SOLUTION_PACK_CATALOG_DIR"),
                local_packs_dir,
                credential_key: credential_key(source)?,
                public_file_base_url: deployment_url(source, web_url, "EXTENSION_PUBLIC_FILE_BASE_URL", PUBLIC_FILE_PATH)
                    .map(|value| {
                        plain_http_url(&value)
                            .filter(|url| url.path().ends_with('/'))
                            .ok_or_else(|| {
                                ConfigError::from(
                                    "EXTENSION_PUBLIC_FILE_BASE_URL must be an HTTP(S) URL ending in '/'",
                                )
                            })
                    })
                    .transpose()?,
                webhook_base_url: deployment_url(source, web_url, "EXTENSION_WEBHOOK_BASE_URL", WEBHOOK_PATH)
                    .map(|value| {
                        plain_http_url(&value)
                            .filter(|url| url.path().ends_with("/public/extension-webhooks/"))
                            .ok_or_else(|| {
                                ConfigError::from(
                                    "EXTENSION_WEBHOOK_BASE_URL must be an HTTP(S) URL ending in /api/public/extension-webhooks/",
                                )
                            })
                    })
                    .transpose()?,
                oauth_callback_url: oauth_callback_url(source, web_url)?,
                oauth_return_url: oauth_return_url(source)?,
                development_egress: development_egress(source, devtools_enabled)?,
                private_egress_ca_file: source.owned("EXTENSION_PRIVATE_EGRESS_CA_FILE"),
            },
            retention: RetentionConfig::from_values(get)
                .map_err(|error| format!("invalid retention configuration: {error}"))?,
            event_dispatcher: DispatcherConfig::from_values(get)
                .map_err(|error| format!("invalid event dispatcher configuration: {error}"))?,
            task_worker: TaskWorkerConfig::from_values(get)
                .map_err(|error| format!("invalid task worker configuration: {error}"))?,
            blueprint_migration: BlueprintMigrationBatchConfig::from_values(get)
                .map_err(|error| format!("invalid blueprint migration configuration: {error}"))?,
            file_worker: file_worker(source)?,
            file_scanning: file_scanning(source)?,
        })
    }
}

fn default_language(source: &Source) -> Result<Option<InterfaceLanguage>, ConfigError> {
    source
        .var("ATTRICAT_DEFAULT_LANGUAGE")
        .map(|value| {
            value.trim().to_lowercase().parse().map_err(|()| {
                let codes: Vec<_> = InterfaceLanguage::ALL
                    .iter()
                    .map(|language| language.as_str())
                    .collect();
                format!(
                    "ATTRICAT_DEFAULT_LANGUAGE must be one of {}",
                    codes.join(", ")
                )
                .into()
            })
        })
        .transpose()
}

fn log_format(source: &Source) -> Result<LogFormat, ConfigError> {
    source
        .var("ATTRICAT_LOG_FORMAT")
        .map_or(Ok(LogFormat::default()), |value| {
            value
                .parse()
                .map_err(|()| "ATTRICAT_LOG_FORMAT must be `text` or `json`".into())
        })
}

/// Browser telemetry stays off unless an operator names a collector.
fn faro(source: &Source) -> Result<Option<FaroConfig>, ConfigError> {
    let Some(value) = source.var("ATTRICAT_FARO_URL") else {
        if source.var("ATTRICAT_FARO_ENVIRONMENT").is_some() {
            return Err("ATTRICAT_FARO_ENVIRONMENT needs ATTRICAT_FARO_URL".into());
        }
        return Ok(None);
    };
    let url = plain_http_url(value.trim())
        .ok_or("ATTRICAT_FARO_URL must be an http(s) URL without credentials, query or fragment")?;
    Ok(Some(FaroConfig {
        url: url.to_string(),
        environment: source
            .var("ATTRICAT_FARO_ENVIRONMENT")
            .map(|value| value.trim().to_owned()),
    }))
}

fn bootstrap(source: &Source, demo_mode: bool) -> Result<BootstrapConfig, ConfigError> {
    // A blank address is a mistake, not a request for the test default.
    let owner_email = source
        .vars
        .get("ATTRICAT_BOOTSTRAP_OWNER_EMAIL")
        .map_or(DEFAULT_BOOTSTRAP_OWNER_EMAIL, String::as_str)
        .trim()
        .to_lowercase();
    if !owner_email.contains('@') {
        return Err("ATTRICAT_BOOTSTRAP_OWNER_EMAIL must be a valid email address".into());
    }
    let owner_password = source.secret(secret::BOOTSTRAP_OWNER_PASSWORD)?;
    // A public demo signs visitors in to the bootstrap workspace with seeded
    // per-role accounts, which the web app offers to pre-fill.
    let sample_accounts = demo_mode || source.boolean("ATTRICAT_SAMPLE_ACCOUNTS", false)?;
    if sample_accounts && owner_password.is_none() {
        return Err(
            "ATTRICAT_SAMPLE_ACCOUNTS and ATTRICAT_DEMO_MODE require the bootstrap_owner_password secret"
                .into(),
        );
    }
    // Test-only, and effective only when both halves are configured.
    let e2e_fixture = source
        .var("ATTRICAT_E2E_FIXTURE_EMAIL")
        .zip(source.secret(secret::E2E_FIXTURE_PASSWORD)?)
        .map(|(email, password)| E2eFixture {
            email: email.trim().to_lowercase(),
            password,
        });
    let login_identifier = source
        .var("ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER")
        .unwrap_or(if demo_mode {
            DEMO_LOGIN_IDENTIFIER
        } else {
            DEFAULT_BOOTSTRAP_LOGIN_IDENTIFIER
        })
        .trim()
        .to_lowercase();
    if !is_login_identifier(&login_identifier) {
        return Err(
            "ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER must look like a domain name, such as acme.example"
                .into(),
        );
    }
    Ok(BootstrapConfig {
        workspace_id: source.parsed("ATTRICAT_WORKSPACE_ID", DEFAULT_WORKSPACE_ID)?,
        workspace_name: source
            .owned("ATTRICAT_BOOTSTRAP_WORKSPACE_NAME")
            .unwrap_or_else(|| {
                if demo_mode {
                    "Demo"
                } else {
                    "Default workspace"
                }
                .to_owned()
            }),
        login_identifier,
        single_workspace: demo_mode || source.boolean("ATTRICAT_SINGLE_WORKSPACE", false)?,
        owner_email,
        owner_id: source
            .var("ATTRICAT_BOOTSTRAP_OWNER_ID")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "ATTRICAT_BOOTSTRAP_OWNER_ID must be a UUID")
            })
            .transpose()?,
        owner_password,
        demo_mode,
        sample_accounts,
        e2e_fixture,
    })
}

/// An absolute HTTP(S) URL without credentials, query or fragment. A
/// trailing ':' without a port is refused: URL parsing would silently use the
/// scheme's default port, as when `$API_PORT` was unset in `host:$API_PORT`.
fn plain_http_url(value: &str) -> Option<url::Url> {
    let authority = value.split_once("://").map_or(value, |(_, rest)| {
        rest.split(['/', '?', '#']).next().unwrap_or(rest)
    });
    if authority.ends_with(':') {
        return None;
    }
    url::Url::parse(value).ok().filter(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    })
}

/// `ATTRICAT_WEB_URL`. The web app is served from its origin's root, so a
/// path would be silently dropped from every derived URL; it is refused.
fn web_url(source: &Source) -> Result<Option<url::Url>, ConfigError> {
    source
        .var("ATTRICAT_WEB_URL")
        .map(|value| {
            plain_http_url(value)
                .filter(|url| url.path() == "/")
                .ok_or_else(|| {
                    ConfigError::from(
                        "ATTRICAT_WEB_URL must be the web app's HTTP(S) origin, such as https://attricat.example.com",
                    )
                })
        })
        .transpose()
}

/// `ATTRICAT_BILLING_URL`, checked with a workspace ID in place of
/// [`BILLING_WORKSPACE_PLACEHOLDER`] and kept as given, for the web app to
/// fill in.
fn billing_url(source: &Source) -> Result<Option<String>, ConfigError> {
    source
        .var("ATTRICAT_BILLING_URL")
        .map(|value| {
            let value = value.trim();
            let example = value.replace(BILLING_WORKSPACE_PLACEHOLDER, &Uuid::nil().to_string());
            plain_http_url(&example)
                .map(|_| value.to_owned())
                .ok_or_else(|| {
                    ConfigError::from(
                        "ATTRICAT_BILLING_URL must be an http(s) URL without credentials, query or fragment; {workspace_id} stands for the workspace's ID",
                    )
                })
        })
        .transpose()
}

/// The setting `name`, or else `path` on `ATTRICAT_WEB_URL`.
fn deployment_url(
    source: &Source,
    web_url: Option<&url::Url>,
    name: &str,
    path: &str,
) -> Option<String> {
    source.owned(name).or_else(|| {
        web_url.map(|base| {
            let mut url = base.clone();
            url.set_path(path);
            url.into()
        })
    })
}

fn oauth_callback_url(
    source: &Source,
    web_url: Option<&url::Url>,
) -> Result<Option<url::Url>, ConfigError> {
    deployment_url(
        source,
        web_url,
        "EXTENSION_OAUTH_CALLBACK_URL",
        OAUTH_CALLBACK_PATH,
    )
        .map(|value| {
            plain_http_url(&value)
                .filter(|url| url.path().ends_with("/public/extension-oauth/callback"))
                .ok_or_else(|| {
                    ConfigError::from(
                        "EXTENSION_OAUTH_CALLBACK_URL must be an HTTP(S) URL ending in /api/public/extension-oauth/callback",
                    )
                })
        })
        .transpose()
}

fn oauth_return_url(source: &Source) -> Result<Option<url::Url>, ConfigError> {
    source
        .var("EXTENSION_OAUTH_RETURN_URL")
        .map(|value| {
            plain_http_url(value)
                .filter(|url| url.path().ends_with('/'))
                .ok_or_else(|| {
                    ConfigError::from(
                        "EXTENSION_OAUTH_RETURN_URL must be an HTTP(S) URL ending in '/'",
                    )
                })
        })
        .transpose()
}

fn oidc_config(
    source: &Source,
    web_url: Option<&url::Url>,
) -> Result<Option<OidcConfig>, ConfigError> {
    let credential_key = source.secret(secret::IDENTITY_PROVIDER_CREDENTIAL_KEY)?;
    // An explicit callback demands the key. A derived one must not: only the
    // key then says that the deployment offers provider sign-in.
    let web_url = web_url.filter(|_| credential_key.is_some());
    let Some(callback) = deployment_url(source, web_url, "OIDC_CALLBACK_URL", OIDC_CALLBACK_PATH)
    else {
        return Ok(None);
    };
    let callback_url = plain_http_url(&callback)
        .filter(|url| url.path().ends_with(OIDC_CALLBACK_PATH))
        .ok_or("OIDC_CALLBACK_URL must be an HTTP(S) URL ending in /api/auth/oidc/callback")?;
    let credential_key = credential_key
        .ok_or("OIDC_CALLBACK_URL requires the identity_provider_credential_key secret")?;
    let credential_key = base64_key(&credential_key)
        .ok_or("the identity_provider_credential_key secret must be 32 base64-encoded bytes")?;
    let extra_root_certificates_pem = source
        .var("OIDC_CA_FILE")
        .map(|path| {
            fs::read(path).map_err(|error| format!("cannot read OIDC_CA_FILE {path}: {error}"))
        })
        .transpose()?;
    Ok(Some(OidcConfig {
        callback_url,
        allowed_private_hosts: source
            .var("OIDC_ALLOWED_PRIVATE_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(|host| host.trim().to_lowercase())
            .filter(|host| !host.is_empty())
            .collect(),
        extra_root_certificates_pem,
        credential_key,
    }))
}

fn base64_key(secret: &SecretString) -> Option<[u8; 32]> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(secrecy::ExposeSecret::expose_secret(secret).trim())
        .ok()
        .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
}

fn operator_api_token(source: &Source) -> Result<Option<SecretString>, ConfigError> {
    let token = source.secret(secret::OPERATOR_API_TOKEN)?;
    if token.as_ref().is_some_and(|token| {
        secrecy::ExposeSecret::expose_secret(token).len() < OPERATOR_API_TOKEN_MIN_BYTES
    }) {
        return Err(format!(
            "the operator_api_token secret must be at least {OPERATOR_API_TOKEN_MIN_BYTES} bytes"
        )
        .into());
    }
    Ok(token)
}

fn credential_key(source: &Source) -> Result<Option<[u8; 32]>, ConfigError> {
    let Some(secret) = source.secret(secret::EXTENSION_CREDENTIAL_KEY)? else {
        return Ok(None);
    };
    base64_key(&secret)
        .map(Some)
        .ok_or_else(|| "the extension_credential_key secret must be 32 base64-encoded bytes".into())
}

/// Where `acli login` sends the browser: `CLI_LOGIN_URL`, or the page on
/// `ATTRICAT_WEB_URL`, or else beside the invitation page.
fn cli_login_url(source: &Source, web_url: Option<&url::Url>) -> Result<url::Url, ConfigError> {
    if let Some(value) = deployment_url(source, web_url, "CLI_LOGIN_URL", CLI_LOGIN_PATH) {
        return url::Url::parse(&value)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .ok_or_else(|| "CLI_LOGIN_URL must be an HTTP(S) URL".into());
    }
    let invitation = source
        .var("WORKSPACE_INVITATION_URL")
        .unwrap_or(DEFAULT_WORKSPACE_INVITATION_URL);
    url::Url::parse(invitation)
        .and_then(|url| url.join(CLI_LOGIN_PATH))
        .map_err(|_| "WORKSPACE_INVITATION_URL must be an absolute URL".into())
}

/// A base URL for links sent by email.
fn mail_url(
    source: &Source,
    web_url: Option<&url::Url>,
    name: &str,
    path: &str,
    default: &str,
) -> Result<String, ConfigError> {
    let value = deployment_url(source, web_url, name, path).unwrap_or_else(|| default.to_owned());
    url::Url::parse(&value)
        .map_err(|_| ConfigError::from(format!("{name} must be an absolute URL").as_str()))?;
    Ok(value)
}

fn development_egress(
    source: &Source,
    devtools_enabled: bool,
) -> Result<Option<DevelopmentEgressConfig>, ConfigError> {
    let resolve = source.var("EXTENSION_DEV_EGRESS_RESOLVE");
    let ca_file = source.owned("EXTENSION_DEV_EGRESS_CA_FILE");
    if resolve.is_none() && ca_file.is_none() {
        return Ok(None);
    }
    if !devtools_enabled {
        return Err("EXTENSION_DEV_EGRESS_* settings require ATTRICAT_DEVTOOLS=true".into());
    }
    let resolve = resolve
        .unwrap_or_default()
        .split(',')
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let (host, address) = entry.trim().split_once('=').ok_or_else(|| {
                ConfigError::from("EXTENSION_DEV_EGRESS_RESOLVE entries are host=ip:port")
            })?;
            let address = address.parse::<SocketAddr>().map_err(|_| {
                ConfigError::from("EXTENSION_DEV_EGRESS_RESOLVE has an invalid address")
            })?;
            Ok((host.to_ascii_lowercase(), address))
        })
        .collect::<Result<Vec<_>, ConfigError>>()?;
    Ok(Some(DevelopmentEgressConfig { resolve, ca_file }))
}

fn file_worker(source: &Source) -> Result<FileWorkerConfig, ConfigError> {
    let operations_bind_addr = source.parsed(
        "FILE_WORKER_OPERATIONS_BIND_ADDR",
        DEFAULT_FILE_WORKER_OPERATIONS_BIND_ADDR,
    )?;
    let metrics_token = source.secret(secret::FILE_WORKER_METRICS_TOKEN)?;
    if !operations_bind_addr.ip().is_loopback() && metrics_token.is_none() {
        return Err(
            "the file_worker_metrics_token secret is required when FILE_WORKER_OPERATIONS_BIND_ADDR is not loopback"
                .into(),
        );
    }
    Ok(FileWorkerConfig {
        worker: WorkerConfig::from_values(|name| source.owned(name))?,
        operations_bind_addr,
        metrics_token,
        poll_interval: Duration::from_millis(source.positive(
            "FILE_WORKER_POLL_MILLISECONDS",
            DEFAULT_FILE_WORKER_POLL_MILLISECONDS,
        )?),
        concurrency: source.bounded(
            "FILE_WORKER_CONCURRENCY",
            DEFAULT_FILE_WORKER_CONCURRENCY,
            MAX_FILE_WORKER_CONCURRENCY,
        )?,
    })
}

fn file_scanning(source: &Source) -> Result<Option<FileScanningConfig>, ConfigError> {
    let address = source.owned("FILE_SCAN_CLAMD_ADDRESS");
    let scanner = match source.var("FILE_SCANNER").map(str::trim) {
        None | Some(FILE_SCANNER_NONE) => {
            if address.is_some() || source.var("FILE_SCAN_TIMEOUT_SECONDS").is_some() {
                return Err("FILE_SCAN_* settings need FILE_SCANNER=clamd".into());
            }
            return Ok(None);
        }
        Some(FILE_SCANNER_CLAMD) => FileScannerConfig::Clamd {
            address: address
                .filter(|address| !address.trim().is_empty())
                .ok_or("FILE_SCANNER=clamd needs FILE_SCAN_CLAMD_ADDRESS (host:port)")?,
        },
        Some(_) => {
            return Err(format!(
                "FILE_SCANNER must be `{FILE_SCANNER_NONE}` or `{FILE_SCANNER_CLAMD}`"
            )
            .into());
        }
    };
    let timeout = source.bounded(
        "FILE_SCAN_TIMEOUT_SECONDS",
        crate::file_worker::DEFAULT_MALWARE_SCAN_TIMEOUT.as_secs(),
        MAX_FILE_SCAN_TIMEOUT_SECONDS,
    )?;
    Ok(Some(FileScanningConfig {
        scanner,
        timeout: Duration::from_secs(timeout),
    }))
}

#[cfg(test)]
mod tests;

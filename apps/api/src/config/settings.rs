//! The names of every setting, so a misspelled one is reported instead of
//! silently leaving its default in place.

use std::collections::HashMap;

/// Every variable [`Config`](super::Config) reads. [`Source`](super::Source)
/// checks each read against it in debug builds, and a test checks it against
/// `docs/configuration.md`.
pub(super) const SETTINGS: &[&str] = &[
    "AGENT_RUN_EVENT_RETENTION_DAYS",
    "ATTRIBUTE_VALUE_HISTORY_RETENTION_DAYS",
    "ATTRICAT_AUTO_MIGRATE",
    "ATTRICAT_BILLING_URL",
    "ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER",
    "ATTRICAT_BOOTSTRAP_OWNER_EMAIL",
    "ATTRICAT_BOOTSTRAP_OWNER_ID",
    "ATTRICAT_BOOTSTRAP_WORKSPACE_NAME",
    "ATTRICAT_DEFAULT_LANGUAGE",
    "ATTRICAT_DEMO_MODE",
    "ATTRICAT_DEVTOOLS",
    "ATTRICAT_E2E_FIXTURE_EMAIL",
    "ATTRICAT_FARO_ENVIRONMENT",
    "ATTRICAT_FARO_URL",
    "ATTRICAT_LOG_FORMAT",
    "ATTRICAT_SAMPLE_ACCOUNTS",
    "ATTRICAT_SECRETS_DIR",
    "ATTRICAT_SETUP_MODE",
    "ATTRICAT_SINGLE_WORKSPACE",
    "ATTRICAT_WEB_URL",
    "ATTRICAT_WORKSPACE_ID",
    "AUDIT_EVENT_RETENTION_DAYS",
    "BIND_ADDR",
    "BLUEPRINT_MIGRATION_CONCURRENCY",
    "BLUEPRINT_MIGRATION_PAGE_SIZE",
    "BROWSER_SESSION_RETENTION_DAYS",
    "CACHE_BACKEND",
    "CACHE_KEY_PREFIX",
    "CACHE_MAX_ENTRIES",
    "CLI_LOGIN_URL",
    "DATABASE_DISPATCHER_POOL_CONNECTIONS",
    "DATABASE_REQUEST_POOL_CONNECTIONS",
    "DATABASE_TASK_POOL_CONNECTIONS",
    "DATA_HEALTH_CACHE_TTL_SECONDS",
    "DOMAIN_EVENT_RETENTION_DAYS",
    "EVENT_DISPATCHER_CLAIM_BATCH",
    "EVENT_DISPATCHER_LEASE_SECONDS",
    "EVENT_DISPATCHER_MAX_ATTEMPTS",
    "EVENT_DISPATCHER_POLL_MILLIS",
    "EVENT_DISPATCHER_RETRY_INITIAL_SECONDS",
    "EVENT_DISPATCHER_RETRY_MAX_SECONDS",
    "EVENT_DISPATCHER_WORKSPACE_CONCURRENCY",
    "EXTENSIONS_MODE",
    "EXTENSION_DENYLIST",
    "EXTENSION_DEV_EGRESS_CA_FILE",
    "EXTENSION_DEV_EGRESS_RESOLVE",
    "EXTENSION_OAUTH_CALLBACK_URL",
    "EXTENSION_OAUTH_RETURN_URL",
    "EXTENSION_OFFICIAL_REGISTRY",
    "EXTENSION_OPERATION_RUN_RETENTION_DAYS",
    "EXTENSION_PRIVATE_EGRESS_CA_FILE",
    "EXTENSION_PUBLIC_FILE_BASE_URL",
    "EXTENSION_WEBHOOK_BASE_URL",
    "FILE_DELETE_GRACE_SECONDS",
    "FILE_PROCESSING_JOB_RETENTION_DAYS",
    "FILE_SCANNER",
    "FILE_SCAN_CLAMD_ADDRESS",
    "FILE_SCAN_TIMEOUT_SECONDS",
    "FILE_UPLOAD_MAX_BYTES",
    "FILE_UPLOAD_MAX_FILES",
    "FILE_WORKER_CONCURRENCY",
    "FILE_WORKER_ID",
    "FILE_WORKER_MAX_ATTEMPTS",
    "FILE_WORKER_MAX_PIXELS",
    "FILE_WORKER_OPERATIONS_BIND_ADDR",
    "FILE_WORKER_POLL_MILLISECONDS",
    "HTTP_DEFAULT_BODY_BYTES",
    "HTTP_EVENT_STREAM_LIFETIME_SECONDS",
    "HTTP_MAX_CONCURRENT_REQUESTS",
    "HTTP_MAX_EVENT_STREAMS",
    "HTTP_MAX_EVENT_STREAMS_PER_PRINCIPAL",
    "HTTP_MAX_RECORD_STREAMS",
    "HTTP_MAX_RECORD_STREAMS_PER_PRINCIPAL",
    "HTTP_REQUEST_TIMEOUT_SECONDS",
    "INCOMING_RELATIONSHIP_MAX_PAGE_SIZE",
    "INSTALL_DEFAULT_EXTENSIONS",
    "LLM_API",
    "LLM_BASE_URL",
    "LLM_MAX_TOOL_ROUNDS",
    "LLM_MODEL",
    "LLM_REASONING_EFFORT",
    "LLM_REQUEST_TIMEOUT_SECONDS",
    "LLM_RUN_TIMEOUT_SECONDS",
    "LLM_STREAM_USAGE",
    "MAIL_FROM",
    "OIDC_ALLOWED_PRIVATE_HOSTS",
    "OIDC_CALLBACK_URL",
    "OIDC_CA_FILE",
    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
    "PASSWORD_RESET_URL",
    "PREVIEW_MAX_RELATIONSHIP_DEPTH",
    "PREVIEW_MAX_RELATIONSHIP_ITEMS",
    "READ_NOTIFICATION_RETENTION_DAYS",
    "RECORD_MAX_PAGE_SIZE",
    "RELATIONSHIP_FACET_MAX_NODES",
    "RETENTION_BATCH_ROWS",
    "RETENTION_SWEEP_BUDGET_SECONDS",
    "RETENTION_SWEEP_INTERVAL_SECONDS",
    "RULE_RUN_RECORD_RETENTION_DAYS",
    "RULE_RUN_RETENTION_DAYS",
    "RUST_LOG",
    "S3_ACCESS_KEY_ID",
    "S3_BUCKET",
    "S3_DOWNLOAD_TIMEOUT_SECONDS",
    "S3_ENDPOINT",
    "S3_FORCE_PATH_STYLE",
    "S3_REGION",
    "S3_UPLOAD_TIMEOUT_SECONDS",
    "SESSION_COOKIE_SECURE",
    "SMTP_HOST",
    "SMTP_PORT",
    "SMTP_TLS_MODE",
    "SMTP_USERNAME",
    "SOLUTION_PACK_CATALOG_DIR",
    "SOLUTION_PACK_CHECK_RUN_RETENTION_DAYS",
    "SOLUTION_PACK_LOCAL_EXTENSIONS_DIR",
    "SOLUTION_PACK_LOCAL_PACKS_DIR",
    "TASK_RETENTION_DAYS",
    "TASK_WORKER_CONCURRENCY",
    "TASK_WORKER_ID",
    "TASK_WORKER_POLL_MILLIS",
    "TASK_WORKER_SHUTDOWN_GRACE_SECONDS",
    "TRUSTED_CLIENT_IP_HEADER",
    "USER_ACTION_TOKEN_RETENTION_DAYS",
    "WEB_DIST_DIR",
    "WORKFLOW_RUN_RETENTION_DAYS",
    "WORKSPACE_EXPORT_RETENTION_DAYS",
    "WORKSPACE_INVITATION_RETENTION_DAYS",
    "WORKSPACE_INVITATION_URL",
    "WORKSPACE_ONBOARDING_URL",
];

/// Variables of Compose files, the CLI and development scripts. They share a
/// deployment's `.env`, so the binaries see them without reading them.
pub(super) const TOOLING_VARIABLES: &[&str] = &[
    "ATTRICAT_API_URL",
    "ATTRICAT_BIND_IP",
    "ATTRICAT_BUILD_BRANCH",
    "ATTRICAT_BUILD_COMMIT",
    "ATTRICAT_COMPOSE_PROJECT",
    "ATTRICAT_CREDENTIALS_FILE",
    "ATTRICAT_ENV_FILE",
    "ATTRICAT_EXTENSION_EXAMPLE_DIR",
    "ATTRICAT_IMAGE",
    "ATTRICAT_OPERATOR_TOKEN",
    "ATTRICAT_PORT",
    "ATTRICAT_SECRETS_HOST_DIR",
    "ATTRICAT_SERVER",
    "ATTRICAT_SESSION_FILE",
    "ATTRICAT_TOKEN",
    "CLAMD_PORT",
    "DATABASE_URL",
    "JAEGER_OTLP_GRPC_PORT",
    "JAEGER_UI_PORT",
    "LLM_LOOPBACK_PROXY_PORT",
    "LLM_UPSTREAM_BASE_URL",
    "MAILPIT_SMTP_PORT",
    "MAILPIT_UI_PORT",
    "POSTGRES_DB",
    "POSTGRES_PASSWORD",
    "POSTGRES_PORT",
    "POSTGRES_USER",
    "REDIS_PORT",
    "RUSTFS_CONSOLE_PORT",
    "RUSTFS_PORT",
    "WEB_PORT",
];

/// Prefixes only Attricat's settings use. Shared ones, such as `HTTP_` (as in
/// `HTTP_PROXY`) and `CACHE_` (as in CI's `CACHE_ON_FAILURE`), are left out: an unrelated variable must not be reported.
const SETTING_PREFIXES: &[&str] = &[
    "ATTRICAT_",
    "EVENT_DISPATCHER_",
    "EXTENSION_",
    "EXTENSIONS_",
    "FILE_SCAN",
    "FILE_UPLOAD_",
    "FILE_WORKER_",
    "LLM_",
    "OIDC_",
    "S3_",
    "SMTP_",
    "TASK_WORKER_",
];

/// The end-to-end tests' own variables.
const TEST_PREFIX: &str = "ATTRICAT_E2E_";

/// Kubernetes and Docker links describe a service named `attricat` in
/// variables such as `ATTRICAT_SERVICE_HOST` and `ATTRICAT_PORT_3000_TCP`.
fn is_service_link(name: &str) -> bool {
    name.contains("_SERVICE_HOST")
        || name.contains("_SERVICE_PORT")
        || name
            .split_once("_PORT_")
            .is_some_and(|(_, rest)| rest.starts_with(|character: char| character.is_ascii_digit()))
}

/// The names set to a value that look like Attricat settings but are not,
/// sorted. Values are left out, since one may be a misplaced secret.
pub struct UnknownSettings(pub(super) Vec<String>);

impl UnknownSettings {
    pub(super) fn among(vars: &HashMap<String, String>) -> Self {
        let mut unknown: Vec<_> = vars
            .iter()
            .filter(|(name, value)| !value.is_empty() && is_unknown(name))
            .map(|(name, _)| name.clone())
            .collect();
        unknown.sort_unstable();
        Self(unknown)
    }

    /// Reports them, once logging is set up. They do not stop startup: an
    /// environment written for a newer release must still start this one.
    pub fn warn(&self) {
        for name in &self.0 {
            tracing::warn!(
                setting = %name,
                "unknown setting ignored; check its spelling in the configuration reference"
            );
        }
    }
}

fn is_unknown(name: &str) -> bool {
    SETTING_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && !name.starts_with(TEST_PREFIX)
        && !is_service_link(name)
        && !SETTINGS.contains(&name)
        && !TOOLING_VARIABLES.contains(&name)
}

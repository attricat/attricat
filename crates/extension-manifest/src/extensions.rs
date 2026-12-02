//! Shared extension manifest contracts and host-side policy validation.
//!
//! This module intentionally does not load packages or execute components. Those
//! concerns belong to the registry and runtime follow-on work; the installer
//! accepts trusted release archives and applies only structural safety limits.

use attricat_domain::value_type::ValueType;
use std::{
    collections::{BTreeMap, HashSet},
    io::{Cursor, Read},
    net::IpAddr,
    path::{Component, Path},
};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use url::Url;

mod package;
mod validation;

pub const MANIFEST_VERSION: u32 = 1;
/// The host ABI accepted by manifests: the `attricat:host` WIT package version.
/// It evolves additively, so a manifest whose `attricat.host_api` range accepts
/// it may use every server and client feature.
pub const SUPPORTED_HOST_API: &str = "1.3.0";
pub const MAX_EXTENSION_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_EXTENSION_UNPACKED_BYTES: usize = 128 * 1024 * 1024;
/// A server component, which leaves room for a debug build. This bounds what is
/// stored and read, not what compiling it costs; see the runtime's `compilation`.
pub const MAX_SERVER_COMPONENT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_EXTENSION_ARCHIVE_ENTRIES: usize = 256;
/// Tar header and padding allowance per archive entry when bounding the
/// decompressed archive size.
const TAR_ENTRY_OVERHEAD_BYTES: usize = 1024;
pub const MAX_CONTRIBUTION_KEY_BYTES: usize = 256;

pub fn valid_contribution_key(value: &str) -> bool {
    let Some((extension_id, contribution_id)) = value.split_once(':') else {
        return false;
    };
    value.len() <= MAX_CONTRIBUTION_KEY_BYTES
        && !extension_id.is_empty()
        && !contribution_id.is_empty()
        && !contribution_id.contains(':')
        && value
            .chars()
            .filter(|character| *character != ':')
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionLayoutPlacement {
    Exact,
    Absent,
    Conflict,
}

/// Classifies one stable contribution key without interpreting unrelated
/// layout data. Planning and application share this to keep merge semantics
/// identical across the immutable snapshot and the locked current row.
pub fn classify_extension_layout_placement(
    layout: &Value,
    contribution: &str,
    outlet: &str,
    hidden: bool,
    promoted: bool,
) -> ExtensionLayoutPlacement {
    let mut found: Option<(&str, bool, bool)> = None;
    let mut promoted_seen = false;
    let Some(outlets) = layout.get("outlets").and_then(Value::as_object) else {
        return ExtensionLayoutPlacement::Conflict;
    };
    for (current_outlet, item) in outlets {
        let Some(item) = item.as_object() else {
            return ExtensionLayoutPlacement::Conflict;
        };
        let is_promoted = item
            .get("promoted")
            .and_then(Value::as_array)
            .is_some_and(|values| {
                values
                    .iter()
                    .any(|value| value.as_str() == Some(contribution))
            });
        promoted_seen |= is_promoted;
        for (list, is_hidden) in [("order", false), ("hidden", true)] {
            if item
                .get(list)
                .and_then(Value::as_array)
                .is_some_and(|values| {
                    values
                        .iter()
                        .any(|value| value.as_str() == Some(contribution))
                })
            {
                if found.is_some() {
                    return ExtensionLayoutPlacement::Conflict;
                }
                found = Some((current_outlet, is_hidden, is_promoted));
            }
        }
    }
    if promoted_seen && !matches!(found, Some(("navigation", false, true))) {
        return ExtensionLayoutPlacement::Conflict;
    }
    match found {
        None => ExtensionLayoutPlacement::Absent,
        Some((current_outlet, current_hidden, current_promoted))
            if current_outlet == outlet
                && current_hidden == hidden
                && current_promoted == promoted =>
        {
            ExtensionLayoutPlacement::Exact
        }
        Some(_) => ExtensionLayoutPlacement::Conflict,
    }
}
pub const DEFAULT_HOST_REQUEST_BYTES: u64 = 64 * 1024;
pub const DEFAULT_HOST_RESPONSE_BYTES: u64 = 1024 * 1024;
pub const DEFAULT_HOST_TIMEOUT_MILLIS: u64 = 10_000;
pub const MAX_HOST_REQUEST_BYTES: u64 = DEFAULT_HOST_REQUEST_BYTES;
pub const MAX_HOST_RESPONSE_BYTES: u64 = DEFAULT_HOST_REQUEST_BYTES;
pub const MAX_NETWORK_RESPONSE_BYTES: u64 = DEFAULT_HOST_RESPONSE_BYTES;
pub const MAX_HOST_TIMEOUT_MILLIS: u64 = 60_000;
/// The largest bulk transfer a host permission may grant.
pub const MAX_HOST_TRANSFER_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_EXTENSION_IDENTIFIER_BYTES: usize = 128;
/// Initial interactive operations keep the Explorer bulk-selection bound; a
/// larger, server-managed selection resource is a separate contract.
pub const MAX_INTERACTIVE_SELECTION: u32 = 50;
/// The longest title a host-rendered action may show.
pub const MAX_ACTION_TITLE_CHARS: usize = 64;
/// The longest record tab label, in any language; tab bars are narrow.
pub const MAX_RECORD_TAB_TITLE_CHARS: usize = 24;
/// How many record tabs one extension may add.
pub const MAX_RECORD_TABS_PER_EXTENSION: usize = 2;
/// Most decimal places a declarative number cell shows.
pub const MAX_CELL_PRECISION: u32 = 20;
/// Longest unit a declarative number cell appends to its value.
pub const MAX_CELL_UNIT_CHARS: usize = 16;
/// Props one declarative cell may accept from a table column.
pub const MAX_CELL_PROPS: usize = 16;
/// Longest string a cell prop may declare as its `max_length`.
pub const MAX_CELL_STRING_PROP_CHARS: u32 = 256;
/// Table renderers with IDs under this prefix are built in, not extensions' cells.
pub const BUILT_IN_CELL_PREFIX: &str = "attricat.";
pub const CAPABILITIES: &[&str] = &[
    "attricat.read",
    "attricat.write",
    "events.subscribe",
    "events.emit",
    "storage.extension",
    "artifacts.read",
    "artifacts.write",
    "configuration.read",
    "configuration.write",
    "client.commands",
    "client.blueprint_configuration",
    "client.record_action",
    "client.explorer_row_action",
    "client.explorer_table_cell",
    "client.blueprint_detail_panel",
    "client.record_tab",
    SECRETS_READ_CAPABILITY,
    "logging.write",
    "client.navigation",
    "client.notification",
    "client.events",
    "client.refresh",
    "client.files.upload",
    "client.explorer_action",
    "client.explorer_bulk_action",
    "client.record_header_action",
    "client.blueprint_panel",
    "client.blueprint_publish_check",
    RECORD_FIELD_NOTES_CAPABILITY,
    "client.audit_event_panel",
    "client.data_health_card",
    "client.action_dialog",
    "client.operations.start",
    "client.operations.read",
    "client.operations.cancel",
    "attricat.annotations.write",
    "network.request",
    // 1.1 export platform (#424).
    "exports.mappings",
    "connections.use",
    "attricat.files.read",
    "attricat.files.public_links",
    "client.export_mapping",
    "client.attribute_editor",
    // 1.2 inbound webhooks (#279).
    WEBHOOKS_RECEIVE_CAPABILITY,
    FORM_ASSIST_CAPABILITY,
];

/// Reads the extension's own secrets at run time (`secrets.get.v1`) and names
/// them in mediated requests (`secret_headers`, `secret_body`).
pub const SECRETS_READ_CAPABILITY: &str = "secrets.read";

/// Receives inbound webhooks: the host answers declared webhooks' public
/// endpoints through the component's `webhook-receiver` export.
pub const WEBHOOKS_RECEIVE_CAPABILITY: &str = "webhooks.receive";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub manifest_version: u32,
    pub name: String,
    pub version: String,
    pub description: String,
    pub icons: BTreeMap<String, String>,
    pub attricat: AttricatIdentity,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub optional_permissions: Vec<String>,
    #[serde(default)]
    pub host_permissions: Vec<HostPermission>,
    #[serde(default)]
    pub optional_host_permissions: Vec<HostPermission>,
    pub artifacts: Vec<Artifact>,
    #[serde(default)]
    pub configuration: Option<Configuration>,
    /// Extension-owned values associated with Attricat objects rather than the
    /// installation. These values never modify the blueprint definition.
    #[serde(default)]
    pub scoped_configuration: Option<ScopedConfiguration>,
    #[serde(default)]
    pub dependencies: Vec<Dependency>,
    /// Versioned extension-owned event contracts. They are the only supported
    /// inter-extension communication primitive in host API 1.1.
    #[serde(default)]
    pub event_contracts: EventContracts,
    #[serde(default)]
    pub server: Option<Server>,
    #[serde(default)]
    pub ui: Vec<UiContribution>,
    /// Versioned logical attribute types. These select host-owned storage and
    /// validation primitives; they never execute code while validating values.
    #[serde(default)]
    pub attribute_types: Vec<ExtensionAttributeType>,
    /// Badges and notes the host shows beside a record's fields and files.
    /// The host asks for them once per record and context and renders them
    /// itself; no extension frame runs beside a field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_field_notes: Option<RecordFieldNotes>,
}

/// Where the host gets a record's field notes from.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordFieldNotes {
    pub version: u32,
    pub source: FieldNotesSource,
}

/// Where field notes come from. Both sources answer with the same contract.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FieldNotesSource {
    /// A declared server command, called with the records, revisions and context.
    Command(String),
    /// A client component the host runs headless in a sandboxed frame; its
    /// module exports `handle(request, attricat)`.
    Client(String),
}

/// The only supported `record_field_notes` contract version.
pub const RECORD_FIELD_NOTES_VERSION: u32 = 1;
/// The capability a field-notes source and its badge actions need.
pub const RECORD_FIELD_NOTES_CAPABILITY: &str = "client.record_field_notes";
/// Lets a `form_assist` contribution propose values in record forms.
pub const FORM_ASSIST_CAPABILITY: &str = "client.form_assist";
/// The most fields one form assist may watch, and the most it may propose.
pub const MAX_FORM_ASSIST_FIELDS: usize = 16;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AttricatIdentity {
    pub id: String,
    pub host_api: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub id: String,
    pub kind: ArtifactKind,
    pub path: String,
    /// The UI kit versions a `client_native` artifact works with, as a SemVer
    /// range. Required on native artifacts and rejected on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_kit: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    ServerWasm,
    /// Frame UI: an ES module that draws its own HTML in a sandboxed frame.
    ClientFrame,
    /// Native UI: a Worker module that composes UI kit components, which the
    /// host validates and draws with its own components.
    ClientNative,
}

/// Who draws a contribution that runs extension code in the browser.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RenderingMode {
    /// The extension's own HTML in a sandboxed frame.
    Frame,
    /// UI kit components the host draws from the extension's Worker.
    Native,
}

/// UI kit versions this host draws, oldest first. A released version is
/// frozen; a later minor only adds elements, props or events.
pub const SUPPORTED_UI_KIT_VERSIONS: &[&str] = &["1.0.0"];
/// The largest native Worker bundle a release may carry; the SDK's build
/// enforces the same budget.
pub const MAX_NATIVE_ARTIFACT_BYTES: usize = 1024 * 1024;
/// Appended to a native artifact's path to name the build record the SDK
/// packs beside it: `{"ui_kit": "<lowest UI kit version it was built against>"}`.
pub const NATIVE_BUILD_RECORD_SUFFIX: &str = ".build.json";

/// What the SDK records about a native bundle at build time.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NativeBuildRecord {
    pub ui_kit: String,
}

/// The highest supported UI kit version in a range; the host draws an
/// extension's native UI with it.
pub fn negotiated_ui_kit(range: &str) -> Option<Version> {
    let range = VersionReq::parse(range).ok()?;
    SUPPORTED_UI_KIT_VERSIONS
        .iter()
        .filter_map(|version| Version::parse(version).ok())
        .filter(|version| range.matches(version))
        .max()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HostPermission {
    pub id: String,
    pub matches: Vec<String>,
    pub methods: Vec<String>,
    #[serde(default = "default_request_limit")]
    pub max_request_bytes: u64,
    #[serde(default = "default_response_limit")]
    pub max_response_bytes: u64,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// Only for v1.4 mediated artifact transfers. Zero disables bulk transfer.
    #[serde(default)]
    pub max_transfer_bytes: u64,
    /// Explicit operator-reviewed declaration that this POST endpoint honors
    /// the stable Idempotency-Key header for bulk deliveries.
    #[serde(default)]
    pub idempotent_delivery: bool,
    /// 1.1: `network.request.v2` and transfer v2 may send query strings (for
    /// example presigned URLs) to this rule's destinations. Query values are
    /// never logged, traced or audited.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_query: bool,
    /// 1.1: response headers, beyond `content-type`, `etag` and
    /// `retry-after`, that `network.request.v2` returns from this rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub response_headers: Vec<String>,
    /// 1.1: this rule's request budget. Without one, the extension shares the
    /// default budget of 60 requests per minute across its rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimit>,
}

/// A token bucket: `requests` tokens refill every `per_seconds`, and up to
/// `burst` (default `requests`) may be spent at once. Operators may lower it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RateLimit {
    pub requests: u32,
    pub per_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub burst: Option<u32>,
}

/// The default budget of a release across its rules without a `rate_limit`.
pub const DEFAULT_RATE_LIMIT: RateLimit = RateLimit {
    requests: 60,
    per_seconds: 60,
    burst: None,
};
pub const MAX_RATE_LIMIT_REQUESTS: u32 = 100_000;
pub const MAX_RATE_LIMIT_SECONDS: u32 = 86_400;
pub const MAX_RESPONSE_HEADERS: usize = 16;
/// Response headers a rule may never expose to a component.
const FORBIDDEN_RESPONSE_HEADERS: &[&str] = &[
    "set-cookie",
    "set-cookie2",
    "authorization",
    "proxy-authorization",
    "proxy-authenticate",
    "www-authenticate",
];

impl RateLimit {
    pub fn burst(&self) -> u32 {
        self.burst.unwrap_or(self.requests)
    }

    fn validate(&self, rule: &str) -> Result<(), ManifestError> {
        if self.requests == 0
            || self.requests > MAX_RATE_LIMIT_REQUESTS
            || self.per_seconds == 0
            || self.per_seconds > MAX_RATE_LIMIT_SECONDS
            || self
                .burst
                .is_some_and(|burst| burst == 0 || burst > MAX_RATE_LIMIT_REQUESTS)
        {
            return Err(ManifestError::Invalid(format!(
                "host permission '{rule}' has an invalid rate limit"
            )));
        }
        Ok(())
    }
}
fn default_request_limit() -> u64 {
    DEFAULT_HOST_REQUEST_BYTES
}
fn default_response_limit() -> u64 {
    DEFAULT_HOST_RESPONSE_BYTES
}
fn default_timeout() -> u64 {
    DEFAULT_HOST_TIMEOUT_MILLIS
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub version: u32,
    pub schema: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScopedConfiguration {
    pub version: u32,
    pub schema: Value,
    pub scopes: Vec<ConfigurationScope>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ConfigurationScope {
    Blueprint,
    Attribute,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub id: String,
    pub version: String,
}

/// Exports are owned by this extension; imports name both a provider and its
/// stable contract ID. Contract versions are independent of package versions.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventContracts {
    #[serde(default)]
    pub exports: Vec<EventContractExport>,
    #[serde(default)]
    pub consumes: Vec<EventContractConsume>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventContractExport {
    pub id: String,
    pub version: String,
    pub event_type: String,
    pub schema: Value,
    pub max_payload_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventContractConsume {
    pub provider: String,
    pub contract: String,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    /// Durable catalog event subscriptions delivered to named component exports.
    #[serde(default)]
    pub event_handlers: Vec<EventHandler>,
    /// Client-mediated component calls. Commands have no route or ambient
    /// browser access; the host resolves and authorizes each invocation.
    #[serde(default)]
    pub commands: Vec<ServerCommand>,
    /// Long-running, checkpointed, release-pinned component operations. The
    /// released 1.2/1.3 worlds remain immutable; 1.4 adds connector imports.
    #[serde(default)]
    pub operations: Vec<ServerOperation>,
    /// 1.1: kinds of host-managed credential connections. Operators create
    /// named connections of these kinds; tokens never enter the component.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<ConnectionKind>,
    /// 1.1: export destinations, which give the host's export status, retry,
    /// preview and resync surfaces their names and entry points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<ExportDestination>,
    /// 1.2: inbound webhooks. Operators create named public endpoints of
    /// these; the component answers each request and may keep its payload.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub webhooks: Vec<Webhook>,
    /// Secrets the extension expects operators to set, so management can name
    /// and describe them and point out required ones that are missing. The
    /// component may still read secrets it does not declare, such as one per
    /// webhook endpoint.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<SecretDeclaration>,
}

/// A secret the extension expects an operator to set.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SecretDeclaration {
    /// The secret's name, as `secrets.get.v1` and mediated requests use it.
    pub name: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the extension cannot do its work until the secret is set.
    #[serde(default)]
    pub required: bool,
}

/// The most secrets one release may declare.
pub const MAX_SECRET_DECLARATIONS: usize = 32;
/// The longest secret description a manifest may give.
const MAX_SECRET_DESCRIPTION_BYTES: usize = 1_000;
/// The longest secret name, matching the stored name's limit.
pub const MAX_SECRET_NAME_BYTES: usize = 128;

/// An inbound webhook an operator can create endpoints for.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Webhook {
    pub id: String,
    pub title: String,
    /// The largest request body the host accepts, and the largest payload the
    /// component may keep from it.
    #[serde(default = "default_webhook_body_bytes")]
    pub max_body_bytes: u64,
}

pub const DEFAULT_WEBHOOK_BODY_BYTES: u64 = 64 * 1024;
/// Half the host's 1 MiB response bound, so a kept payload always fits in the
/// JSON of `webhooks.receipt.get.v1` however much of it needs escaping.
pub const MAX_WEBHOOK_BODY_BYTES: u64 = 512 * 1024;
/// The most webhooks one release may declare.
pub const MAX_WEBHOOKS: usize = 16;

fn default_webhook_body_bytes() -> u64 {
    DEFAULT_WEBHOOK_BODY_BYTES
}

/// OAuth 2.0 grant types the host can run for a connection.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum GrantType {
    RefreshToken,
    ClientCredentials,
    DeviceCode,
    AuthorizationCode,
}

impl GrantType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RefreshToken => "refresh_token",
            Self::ClientCredentials => "client_credentials",
            Self::DeviceCode => "device_code",
            Self::AuthorizationCode => "authorization_code",
        }
    }
}

/// A kind of destination account an extension connects to.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionKind {
    pub id: String,
    pub title: String,
    pub grant_types: Vec<GrantType>,
    /// The host-permission rule token (and device authorization) endpoints
    /// must match. The host sends token requests through it.
    pub host_permission: String,
    /// The rules whose requests may carry this connection's access token.
    /// The host injects the token only into requests matched by one of them.
    pub api_host_permissions: Vec<String>,
    /// How the access token is sent: `Authorization: Bearer <token>` by
    /// default, or the named header with an optional prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_header: Option<TokenHeader>,
    /// JSON Schema of the connection's non-secret parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters_schema: Option<Value>,
    /// How the client authenticates to the token endpoint.
    #[serde(default)]
    pub client_authentication: ClientAuthentication,
}

/// `body` sends `client_id` and `client_secret` as form fields
/// (`client_secret_post`); `basic` sends them as HTTP Basic credentials.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClientAuthentication {
    #[default]
    Body,
    Basic,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TokenHeader {
    pub name: String,
    #[serde(default)]
    pub prefix: String,
}

/// An export destination: names the operations and commands the host's
/// export surfaces call.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExportDestination {
    pub id: String,
    pub title: String,
    /// The connection kind whose connections this destination targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// A server command returning the destination payload of one record
    /// without pushing it, for preview and dry runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_command: Option<String>,
    /// The operation a full resync or backfill runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resync_operation: Option<String>,
    /// The operation that compares the destination with Attricat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_operation: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerCommand {
    pub id: String,
    pub handler: String,
    pub request_schema: Value,
    pub response_schema: Value,
    #[serde(default = "default_command_bytes")]
    pub max_request_bytes: u64,
    #[serde(default = "default_command_bytes")]
    pub max_response_bytes: u64,
}
fn default_command_bytes() -> u64 {
    DEFAULT_HOST_REQUEST_BYTES
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventHandler {
    pub id: String,
    pub event_types: Vec<String>,
    pub handler: String,
    /// 1.1: deliver a record's events only after it has been quiet this long,
    /// so a burst of edits causes one invocation with the latest event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub debounce_ms: Option<u64>,
    /// 1.1: the longest a debounced event waits while newer ones keep
    /// arriving. Defaults to ten times `debounce_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wait_ms: Option<u64>,
}

/// The longest connection kind or export destination title.
const MAX_TITLE_BYTES: usize = 200;
pub const MAX_DEBOUNCE_MS: u64 = 60 * 60 * 1000;
pub const MAX_DEBOUNCE_WAIT_MS: u64 = 24 * 60 * 60 * 1000;

impl EventHandler {
    /// The debounce window and longest wait, when the handler is debounced.
    pub fn debounce(&self) -> Option<(std::time::Duration, std::time::Duration)> {
        let debounce = self.debounce_ms?;
        let max_wait = self
            .max_wait_ms
            .unwrap_or(debounce.saturating_mul(10))
            .min(MAX_DEBOUNCE_WAIT_MS);
        Some((
            std::time::Duration::from_millis(debounce),
            std::time::Duration::from_millis(max_wait.max(debounce)),
        ))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerOperation {
    pub id: String,
    /// Stable component operation name. It is deliberately not a host route.
    pub handler: String,
    pub request_schema: Value,
    #[serde(default = "default_command_bytes")]
    pub max_request_bytes: u64,
    #[serde(default = "default_command_bytes")]
    pub max_checkpoint_bytes: u64,
    /// Present only when signed-in users may start this operation for a
    /// selection from a host action. Administrative starts remain separate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactive: Option<InteractiveOperation>,
}

/// Versioned exposure of an operation to end-user action surfaces.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct InteractiveOperation {
    pub version: u32,
    /// How many records a run may select; required for the `selection` scope
    /// and rejected on the `blueprint` scope, which selects none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_selection: u32,
    #[serde(default, skip_serializing_if = "InteractiveScope::is_selection")]
    pub scope: InteractiveScope,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// What an interactive run may reach, besides what its initiator may do.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractiveScope {
    /// The records selected when the run starts.
    #[default]
    Selection,
    /// One blueprint revision: the run selects nothing, cannot read records,
    /// and may only create or upsert records of that revision.
    Blueprint,
}

impl InteractiveScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Blueprint => "blueprint",
        }
    }

    fn is_selection(&self) -> bool {
        *self == Self::Selection
    }
}

/// A client contribution is either a namespaced full page or an embedded view
/// at a host-owned outlet. The host never accepts arbitrary route paths or DOM
/// selectors from an extension.
/// How the host shows an attribute value in an Explorer table column that
/// names this cell. The host renders it; no extension code runs per cell.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CellDeclaration {
    /// Scalar value types a column using this cell may show.
    pub value_types: Vec<String>,
    /// Props a table column may pass, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, CellProp>,
    pub display: CellDisplay,
}

/// The type of a value a table column passes as a cell prop.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CellProp {
    Integer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<i64>,
    },
    String {
        max_length: u32,
    },
}

/// A host-owned way to show a value. Each setting is a literal or names a
/// prop the column passes.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CellDisplay {
    /// Each numeric value in the viewer's locale, right-aligned, with a fixed
    /// number of decimal places and a unit when given.
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        precision: Option<CellSetting<u32>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<CellSetting<String>>,
    },
}

/// A display setting: a literal, or the value of a declared prop.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum CellSetting<T> {
    Prop(CellPropReference),
    Value(T),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CellPropReference {
    pub prop: String,
}

/// Checks a cell's or editor's scalar value types and its declared props.
fn validate_value_types_and_props(
    value_types: &[String],
    props: &BTreeMap<String, CellProp>,
) -> Result<(), String> {
    if value_types.is_empty() {
        return Err("requires value types".into());
    }
    let mut seen = HashSet::new();
    for value_type in value_types {
        let parsed = ValueType::parse(value_type).filter(|parsed| parsed.is_scalar());
        if parsed.is_none() || !seen.insert(value_type) {
            return Err(format!(
                "has an unsupported or repeated value type '{value_type}'"
            ));
        }
    }
    if props.len() > MAX_CELL_PROPS {
        return Err(format!("declares more than {MAX_CELL_PROPS} props"));
    }
    for (name, prop) in props {
        if !valid_cell_prop_name(name) {
            return Err(format!("has an invalid prop name '{name}'"));
        }
        let valid = match prop {
            CellProp::Integer { minimum, maximum } => minimum
                .zip(*maximum)
                .is_none_or(|(minimum, maximum)| minimum <= maximum),
            CellProp::String { max_length } => {
                (1..=MAX_CELL_STRING_PROP_CHARS).contains(max_length)
            }
        };
        if !valid {
            return Err(format!("has invalid bounds for prop '{name}'"));
        }
    }
    Ok(())
}

/// Checks the props a blueprint passes to a cell or editor against the props
/// it declares.
fn validate_passed_props(
    declared: &BTreeMap<String, CellProp>,
    props: &Value,
) -> Result<(), String> {
    let props = match props {
        Value::Null => return Ok(()),
        Value::Object(props) => props,
        _ => return Err("props must be an object".into()),
    };
    for (name, value) in props {
        let valid = match declared.get(name) {
            None => return Err(format!("prop '{name}' is not declared")),
            Some(CellProp::Integer { minimum, maximum }) => value.as_i64().is_some_and(|value| {
                minimum.is_none_or(|minimum| value >= minimum)
                    && maximum.is_none_or(|maximum| value <= maximum)
            }),
            Some(CellProp::String { max_length }) => value.as_str().is_some_and(|value| {
                !value.trim().is_empty() && value.chars().count() <= *max_length as usize
            }),
        };
        if !valid {
            return Err(format!(
                "prop '{name}' is outside its declared type or bounds"
            ));
        }
    }
    Ok(())
}

impl CellDeclaration {
    fn validate(&self) -> Result<(), String> {
        validate_value_types_and_props(&self.value_types, &self.props)?;
        match &self.display {
            CellDisplay::Number { precision, unit } => {
                if !self
                    .value_types
                    .iter()
                    .all(|value_type| matches!(value_type.as_str(), "number" | "integer"))
                {
                    return Err(
                        "shows numbers, so its value types must be number or integer".into(),
                    );
                }
                match precision {
                    Some(CellSetting::Value(precision)) if *precision > MAX_CELL_PRECISION => {
                        return Err(format!("precision exceeds {MAX_CELL_PRECISION}"));
                    }
                    Some(CellSetting::Prop(reference)) => {
                        let bounded = matches!(
                            self.props.get(&reference.prop),
                            Some(CellProp::Integer { minimum: Some(minimum), maximum: Some(maximum) })
                                if *minimum >= 0 && *maximum <= i64::from(MAX_CELL_PRECISION)
                        );
                        if !bounded {
                            return Err(format!(
                                "precision must name an integer prop bounded to 0-{MAX_CELL_PRECISION}"
                            ));
                        }
                    }
                    _ => {}
                }
                match unit {
                    Some(CellSetting::Value(unit))
                        if unit.trim().is_empty() || unit.chars().count() > MAX_CELL_UNIT_CHARS =>
                    {
                        return Err(format!("unit must have 1-{MAX_CELL_UNIT_CHARS} characters"));
                    }
                    Some(CellSetting::Prop(reference)) => {
                        let bounded = matches!(
                            self.props.get(&reference.prop),
                            Some(CellProp::String { max_length })
                                if *max_length as usize <= MAX_CELL_UNIT_CHARS
                        );
                        if !bounded {
                            return Err(format!(
                                "unit must name a string prop of at most {MAX_CELL_UNIT_CHARS} characters"
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Checks the props a table column passes against this declaration.
    pub fn validate_props(&self, props: &Value) -> Result<(), String> {
        validate_passed_props(&self.props, props)
    }
}

/// An input control a blueprint field may use in place of the default one
/// for its value type. The extension's native UI draws it with UI kit
/// components; the host owns the label, errors and saving.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EditorDeclaration {
    /// Scalar value types a field using this editor may have.
    pub value_types: Vec<String>,
    /// Props a blueprint field may pass, by name, typed like cell props.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, CellProp>,
}

impl EditorDeclaration {
    fn validate(&self) -> Result<(), String> {
        validate_value_types_and_props(&self.value_types, &self.props)
    }

    /// Checks the props a blueprint field passes against this declaration.
    pub fn validate_props(&self, props: &Value) -> Result<(), String> {
        validate_passed_props(&self.props, props)
    }
}

/// A form assist: the fields of an open record form it watches, the fields
/// it may propose values for, and the server command the host calls when a
/// watched field changes. The host owns the form; proposals are unsaved
/// changes the user can keep or replace.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FormAssistDeclaration {
    /// The `server.commands` command the host calls.
    pub command: String,
    /// Attribute codes whose changes call the command.
    pub watch: Vec<String>,
    /// Attribute codes the command may propose values for.
    pub proposes: Vec<String>,
}

impl FormAssistDeclaration {
    fn validate(&self) -> Result<(), String> {
        for (label, codes) in [("watch", &self.watch), ("proposes", &self.proposes)] {
            if codes.is_empty() || codes.len() > MAX_FORM_ASSIST_FIELDS {
                return Err(format!(
                    "{label} must name 1 to {MAX_FORM_ASSIST_FIELDS} attribute codes"
                ));
            }
            let mut seen = HashSet::new();
            for code in codes {
                if !valid_cell_prop_name(code) || !seen.insert(code) {
                    return Err(format!(
                        "{label} has an invalid or repeated attribute code '{code}'"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Cell prop names follow attribute codes: lowercase snake case.
fn valid_cell_prop_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_EXTENSION_IDENTIFIER_BYTES
        && bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionAttributeType {
    pub id: String,
    pub version: String,
    pub primitive: String,
    #[serde(default)]
    pub value_schema: Option<Value>,
    #[serde(default)]
    pub configuration_schema: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UiContribution {
    pub id: String,
    pub version: u32,
    pub kind: UiContributionKind,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub outlet: Option<UiOutlet>,
    /// The blueprint view a record or Explorer contribution belongs to;
    /// required at those outlets (see [`UiOutlet::blueprint_view`]) and
    /// rejected elsewhere. It appears only on blueprints whose view lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ContributionView>,
    #[serde(default)]
    pub route: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// What a host-rendered `action` does when chosen; required for actions
    /// and rejected on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invoke: Option<ActionInvocation>,
    /// When the host offers an action; absent means wherever its outlet is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<ActionCondition>,
    /// A host-owned confirmation shown before an action runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ActionConfirmation>,
    /// Media types of the file an operation action asks for before it starts;
    /// the file becomes the run's `source` input.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts: Vec<String>,
    /// One of [`HOST_ICONS`], drawn by the host beside an action's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The title in other languages, keyed by language code (`pl`, `pt-BR`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, ContributionTranslation>,
    /// How a host-rendered `cell` shows a value; required for cells and
    /// rejected on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellDeclaration>,
    /// The value types and props of an attribute `editor`; required for
    /// editors and rejected on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<EditorDeclaration>,
    /// What a `form_assist` watches, proposes and calls; required for form
    /// assists and rejected on every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form_assist: Option<FormAssistDeclaration>,
}

/// Declarative conditions the host checks before offering an action. Every
/// condition holds for every record the action would apply to.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionCondition {
    /// Blueprint codes the action applies to; empty means every blueprint.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blueprints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_records: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_records: Option<u32>,
    /// Offered only to users who may change every record; the host also
    /// refuses the action's command or run otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_write: bool,
    /// System tags every record must carry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub has_tags: Vec<String>,
    /// System tags no record may carry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_tags: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionConfirmation {
    pub message: String,
    /// Shown as a destructive confirmation (a warning-coloured button).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ContributionTranslation {
    pub title: String,
}

/// An interactive operation an action starts for its records, with input
/// fixed in the manifest.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OperationInvocation {
    pub id: String,
    #[serde(default = "empty_object")]
    pub input: Value,
}

fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}

/// The longest media type an action may accept.
const MAX_MEDIA_TYPE_BYTES: usize = 255;
/// The capability that lets an action ask its user for a file.
pub const CLIENT_FILES_UPLOAD_CAPABILITY: &str = "client.files.upload";
/// The most media types one action may accept.
pub const MAX_ACTION_ACCEPTED_MEDIA_TYPES: usize = 16;

/// A complete lowercase `type/subtype`, with no wildcard or parameters.
fn valid_media_type(value: &str) -> bool {
    let token = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".+-_".contains(&byte)
            })
    };
    value.len() <= MAX_MEDIA_TYPE_BYTES
        && value
            .split_once('/')
            .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}

/// Icons the host draws for actions and field-note badges. Extensions name
/// one; they never supply images.
pub const HOST_ICONS: &[&str] = &[
    "alert",
    "calculator",
    "check",
    "clock",
    "download",
    "file",
    "info",
    "link",
    "refresh",
    "search",
    "send",
    "settings",
    "sparkles",
    "tag",
    "wand",
];
/// The longest confirmation message an action may show.
pub const MAX_ACTION_CONFIRMATION_CHARS: usize = 280;
/// The longest translated title of any contribution.
pub const MAX_TRANSLATED_TITLE_CHARS: usize = 128;

/// The single effect of a host-rendered action. Both receive the action
/// context: the outlet, the blueprint revision, the value context and the
/// records the action applies to.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionInvocation {
    /// Opens this extension's `dialog` contribution with that ID.
    Dialog(String),
    /// Calls this extension's server command with that ID.
    Command(String),
    /// Starts this extension's interactive operation for the records.
    Operation(OperationInvocation),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiContributionKind {
    Route,
    /// A host-owned main navigation entry targeting this extension's route.
    Navigation,
    /// Generic embedded contribution. New surfaces must use `Action` or
    /// `Panel`, so the host can own their compact/action or read-only layout.
    Embedded,
    /// A host-rendered menu item or button: a title and what choosing it
    /// invokes. It has no artifact; an extension may add several per outlet.
    Action,
    Panel,
    /// Host-managed dialog opened by the same extension's actions. It outlives
    /// the source outlet and receives the action's captured context.
    Dialog,
    /// A host-rendered Explorer table cell: a declared display a table column
    /// names. It has no artifact; an extension may declare several.
    Cell,
    /// A titled tab on the record page whose panel is the extension's frame.
    /// An extension may add up to [`MAX_RECORD_TABS_PER_EXTENSION`].
    Tab,
    /// An input control blueprint fields may name under `editor`. It is
    /// native UI; an extension may declare several.
    Editor,
    /// Proposes values in an open record form when watched fields change,
    /// through a server command. Host-rendered, so it has no artifact; a
    /// blueprint opts in by listing it in `views.detail.extensions`.
    FormAssist,
}

/// A blueprint view whose `extensions` list places contributions.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ContributionView {
    /// The record page and its form.
    Detail,
    /// The Explorer table: its row, bulk and toolbar actions.
    Table,
}

impl ContributionView {
    /// The blueprint view name, as under `views`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Detail => "detail",
            Self::Table => "table",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum UiOutlet {
    Navigation,
    /// The record page's tab bar; each `tab` contribution is one tab.
    RecordTab,
    BlueprintAttributeConfiguration,
    RecordAction,
    /// A compact, per-record explorer menu action. The host provides only the
    /// record and immutable blueprint revision identifiers.
    ExplorerRowAction,
    /// A sandboxed renderer for a visible Explorer table cell.
    ExplorerTableCell,
    /// A read-only panel on a blueprint revision detail page.
    BlueprintDetailPanel,
    ExplorerAction,
    ExplorerBulkAction,
    RecordHeaderAction,
    /// An action reached only from one of the extension's field-note badges,
    /// with that attribute in its context. It never appears in a menu.
    RecordAttributeAction,
    BlueprintPanel,
    BlueprintPublishCheck,
    AuditEventPanel,
    DataHealthCard,
    ActionDialog,
    /// 1.1: an editor for an export destination's large mappings (attribute
    /// and value mappings per destination category), on the extension's
    /// export page.
    ExportMapping,
    /// An input control for a record field whose blueprint names it.
    AttributeEditor,
    /// An open record form, whose watched field changes a `form_assist`
    /// answers with proposed values.
    RecordForm,
}

impl UiOutlet {
    /// The blueprint view whose `extensions` list places this outlet's
    /// contributions; `None` for outlets every blueprint shares or that are
    /// already placed explicitly (cells, editors, field-note actions).
    pub const fn blueprint_view(&self) -> Option<ContributionView> {
        match self {
            Self::RecordAction | Self::RecordHeaderAction | Self::RecordTab | Self::RecordForm => {
                Some(ContributionView::Detail)
            }
            Self::ExplorerRowAction | Self::ExplorerBulkAction | Self::ExplorerAction => {
                Some(ContributionView::Table)
            }
            Self::Navigation
            | Self::BlueprintAttributeConfiguration
            | Self::ExplorerTableCell
            | Self::BlueprintDetailPanel
            | Self::RecordAttributeAction
            | Self::BlueprintPanel
            | Self::BlueprintPublishCheck
            | Self::AuditEventPanel
            | Self::DataHealthCard
            | Self::ActionDialog
            | Self::ExportMapping
            | Self::AttributeEditor => None,
        }
    }

    /// How an outlet's contributions may be drawn, when they run extension
    /// code. Host-rendered outlets (actions and cells) have none; route and
    /// embedded navigation stay frame-only.
    pub fn rendering_modes(&self) -> &'static [RenderingMode] {
        const FRAME: &[RenderingMode] = &[RenderingMode::Frame];
        const NATIVE: &[RenderingMode] = &[RenderingMode::Native];
        const BOTH: &[RenderingMode] = &[RenderingMode::Frame, RenderingMode::Native];
        match self {
            UiOutlet::RecordTab
            | UiOutlet::BlueprintAttributeConfiguration
            | UiOutlet::BlueprintDetailPanel
            | UiOutlet::BlueprintPanel
            | UiOutlet::DataHealthCard
            | UiOutlet::ExportMapping
            | UiOutlet::ActionDialog => BOTH,
            UiOutlet::AttributeEditor => NATIVE,
            UiOutlet::Navigation | UiOutlet::BlueprintPublishCheck | UiOutlet::AuditEventPanel => {
                FRAME
            }
            UiOutlet::RecordAction
            | UiOutlet::ExplorerRowAction
            | UiOutlet::ExplorerTableCell
            | UiOutlet::ExplorerAction
            | UiOutlet::ExplorerBulkAction
            | UiOutlet::RecordHeaderAction
            | UiOutlet::RecordAttributeAction
            | UiOutlet::RecordForm => &[],
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("manifest_version {0} is unsupported")]
    UnsupportedManifestVersion(u32),
    #[error("{0}")]
    Invalid(String),
}

/// Outlets that render host-owned action items rather than frames.
pub fn action_outlet(outlet: &UiOutlet) -> bool {
    matches!(
        outlet,
        UiOutlet::RecordAction
            | UiOutlet::RecordHeaderAction
            | UiOutlet::RecordAttributeAction
            | UiOutlet::ExplorerRowAction
            | UiOutlet::ExplorerAction
            | UiOutlet::ExplorerBulkAction
    )
}

pub fn valid_id(value: &str, label: &str) -> Result<(), ManifestError> {
    if value.is_empty()
        || value.len() > MAX_EXTENSION_IDENTIFIER_BYTES
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
    {
        Err(ManifestError::Invalid(format!(
            "{label} must contain only ASCII letters, numbers, '.', '_' or '-'"
        )))
    } else {
        Ok(())
    }
}

/// A validated selected release archive. Registry discovery supplies the bytes;
/// installation extracts only declared artifacts to Attricat object storage.
pub struct ExtensionPackage {
    manifest: Manifest,
    artifacts: BTreeMap<String, Vec<u8>>,
}

/// Rejects loopback, private, link-local, multicast, documentation, and other
/// non-public addresses after DNS resolution as an SSRF boundary.
pub fn is_public_destination(ip: IpAddr) -> bool {
    // An IPv4 address written in IPv6 form reaches the same host.
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_unspecified()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_broadcast()
                || ip.is_documentation()
                || octets[0] == 0
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
                // The retired 6to4 relay range.
                || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
                || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
                || octets[0] >= 240)
        }
        IpAddr::V6(ip) => {
            let segments = ip.segments();
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
                // Deprecated site-local, and IPv4-compatible `::a.b.c.d`.
                || (segments[0] & 0xffc0) == 0xfec0
                || segments[..6].iter().all(|segment| *segment == 0)
                // Teredo tunnels to an address this check cannot see.
                || (segments[0] == 0x2001 && segments[1] == 0)
                // NAT64 and 6to4 embed an IPv4 address this check cannot see.
                || (segments[0] == 0x0064 && segments[1] == 0xff9b)
                || segments[0] == 0x2002
                || (segments[0] == 0x2001 && segments[1] == 0x0db8))
        }
    }
}

pub fn validate_schema(schema: &Value, value: &Value) -> Result<(), ManifestError> {
    let object = schema
        .as_object()
        .ok_or_else(|| ManifestError::Invalid("configuration schema must be an object".into()))?;
    if let Some(kind) = object.get("type").and_then(Value::as_str) {
        let matches = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => {
                return Err(ManifestError::Invalid(format!(
                    "unsupported configuration schema type '{kind}'"
                )));
            }
        };
        if !matches {
            return Err(ManifestError::Invalid(format!(
                "configuration must be {kind}"
            )));
        }
    }
    if let Some(required) = object.get("required").and_then(Value::as_array) {
        let input = value
            .as_object()
            .ok_or_else(|| ManifestError::Invalid("configuration must be an object".into()))?;
        for key in required {
            let key = key.as_str().ok_or_else(|| {
                ManifestError::Invalid("configuration required entries must be strings".into())
            })?;
            if !input.contains_key(key) {
                return Err(ManifestError::Invalid(format!(
                    "configuration requires '{key}'"
                )));
            }
        }
    }
    if let (Some(properties), Some(input)) = (
        object.get("properties").and_then(Value::as_object),
        value.as_object(),
    ) {
        for (key, item) in input {
            if let Some(child) = properties.get(key) {
                validate_schema(child, item)?;
            } else if object.get("additionalProperties").and_then(Value::as_bool) == Some(false) {
                return Err(ManifestError::Invalid(format!(
                    "configuration field '{key}' is not allowed"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

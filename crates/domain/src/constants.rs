/// Defaults for bounded request expansion and pagination.
pub const DEFAULT_PREVIEW_RELATIONSHIP_DEPTH: u8 = 3;
pub const DEFAULT_PREVIEW_RELATIONSHIP_ITEMS: u32 = 10;
pub const DEFAULT_RECORD_PAGE_SIZE: u32 = 100;
pub const DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE: u32 = 50;
pub const DEFAULT_RELATIONSHIP_FACET_NODES: u32 = 100;
pub const DEFAULT_DATA_HEALTH_CACHE_TTL_SECONDS: u64 = 300;
pub const DEFAULT_PAGE_SIZE: u32 = 20;
pub const DEFAULT_LIST_PAGE_SIZE: u32 = 50;
pub const DEFAULT_STALE_AFTER_DAYS: u16 = 90;
pub const MAX_STALE_AFTER_DAYS: u16 = 3650;
pub const DEFAULT_FILE_UPLOAD_MAX_BYTES: usize = 50 * 1024 * 1024;
pub const DEFAULT_FILE_UPLOAD_MAX_FILES: usize = 10;
/// Kind of the file variant that holds a document's extracted text as JSON.
pub const TEXT_FILE_VARIANT: &str = "text";
pub const SECONDS_PER_HOUR: i64 = 60 * 60;

/// Code of the context every workspace starts with. Previews and record
/// labels key the default context's values by it.
pub const DEFAULT_CONTEXT_CODE: &str = "default";

pub const SESSION_COOKIE: &str = "attricat_session";
pub const CSRF_COOKIE: &str = "attricat_csrf";
pub const SESSION_LIFETIME_HOURS: i64 = 8;
/// How long a command-line login waits for its browser approval.
pub const CLI_LOGIN_REQUEST_LIFETIME_MINUTES: i64 = 10;
/// Seconds a command-line client waits between checks of a pending login.
pub const CLI_LOGIN_POLL_INTERVAL_SECONDS: u64 = 5;
/// Lifetime of the API token a command-line login issues. Signing in again
/// replaces it.
pub const CLI_LOGIN_TOKEN_LIFETIME_DAYS: i64 = 30;
/// How long renewal can keep a session alive after its user last signed in.
/// It bounds how long access outlives an account disabled at an external
/// identity provider, which Attricat is not told about.
pub const SESSION_MAX_AGE_HOURS: i64 = 24;
/// Conversation attachments are reclaimed unless a message claims them promptly.
pub const CONVERSATION_ATTACHMENT_LIFETIME_SECONDS: i64 = 15 * 60;
/// How long a file chosen for an extension action waits for a run to claim it.
pub const EXTENSION_INPUT_UPLOAD_LIFETIME_SECONDS: i64 = 60 * 60;
/// Files uploaded before their record exists are reclaimed unless creating
/// the record claims them within this window.
pub const STAGED_UPLOAD_LIFETIME_SECONDS: i64 = SECONDS_PER_HOUR;

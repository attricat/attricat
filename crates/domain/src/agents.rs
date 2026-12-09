//! Agent domain and product safety invariants.

/// Agent API and runner bounds. These are intentionally fixed product safety
/// limits rather than deployment settings.
pub const MAX_CONVERSATION_TITLE_BYTES: usize = 512;
pub const MAX_AGENT_MODEL_BYTES: usize = 512;
pub const MAX_CONVERSATION_MESSAGE_BYTES: usize = 32 * 1024;
pub const MAX_CONVERSATION_ATTACHMENTS: usize = 16;
pub const MAX_INLINE_ATTACHMENT_BYTES: i64 = 5 * 1024 * 1024;
pub const MAX_TOOL_RESULT_BYTES: usize = 64 * 1024;
/// The most one server-sent event of a streamed reply may take, including the
/// part of the next one still arriving.
pub const MAX_PROVIDER_FRAME_BUFFER_BYTES: usize = 64 * 1024;
pub const MAX_ASSISTANT_CONTENT_BYTES: usize = 32 * 1024;
pub const MAX_TOOL_CALL_ARGUMENT_BYTES: usize = 16 * 1024;
pub const MAX_TOOL_CALLS: usize = 32;

/// The most a run keeps of the opaque output items a provider needs sent back
/// with a reply's tool calls, such as its encrypted reasoning.
pub const MAX_PROVIDER_ITEMS_BYTES: usize = 1024 * 1024;

/// The most a provider reply may carry: its text and every tool call's
/// arguments at their limits.
pub const MAX_PROVIDER_REPLY_PAYLOAD_BYTES: usize =
    MAX_ASSISTANT_CONTENT_BYTES + MAX_TOOL_CALLS * MAX_TOOL_CALL_ARGUMENT_BYTES;
/// How much longer JSON escaping can make text: a control character becomes
/// the six bytes of `\u0000`. Tool arguments are JSON inside a JSON string, so
/// even their quotes are escaped.
const JSON_ESCAPE_FACTOR: usize = 6;
/// Room for the envelope around a reply's payload: IDs, model, usage, and
/// per-call fields.
const PROVIDER_BODY_ENVELOPE_BYTES: usize = 64 * 1024;
/// The most a non-streamed provider reply may take. One JSON body has no
/// per-token overhead, but it must hold a maximal valid reply even when all of
/// it is escaped. A streamed reply has no total limit: what it keeps is
/// bounded by the limits above and its duration by the request timeout.
pub const MAX_PROVIDER_BODY_BYTES: usize =
    MAX_PROVIDER_REPLY_PAYLOAD_BYTES * JSON_ESCAPE_FACTOR + PROVIDER_BODY_ENVELOPE_BYTES;

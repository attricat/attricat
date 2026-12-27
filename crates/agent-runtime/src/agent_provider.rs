//! Small client for OpenAI-compatible providers, spoken to with Chat
//! Completions or, when the deployment chooses it, the Responses API.
//!
//! Only normalized, bounded data crosses this boundary. In particular API keys
//! and arbitrary provider response bodies are never persisted as run events.

use futures_util::StreamExt;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use url::Url;

use crate::{
    agent_tools::ToolDefinition,
    agents::{AgentProviderConfig, MAX_PROVIDER_BODY_BYTES, MAX_PROVIDER_FRAME_BUFFER_BYTES},
};
use attricat_domain::states::AgentProviderApi;

mod responses;
mod stream;

use responses::{MAX_RESPONSES_EVENT_BYTES, Progress, RequestSettings, ResponsesReply};
use stream::{ReplyBuilder, SseReader};

#[derive(Clone)]
pub struct OpenAiCompatibleClient {
    client: Client,
    api: AgentProviderApi,
    base_url: Url,
    api_key: String,
    model: String,
    reasoning_effort: Option<String>,
    max_tool_rounds: u16,
    read_only: bool,
    /// Asks Chat Completions streams to end with the reply's token usage.
    stream_usage: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Opaque items the provider returned with these tool calls and needs
    /// back, such as encrypted reasoning. Only the Responses API uses them.
    #[serde(skip)]
    pub provider_items: Vec<Value>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ChatRequest {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    /// Agent approvals are sequential, so a response must contain at most one
    /// call. This prevents an unresolved call from invalidating the next turn.
    pub parallel_tool_calls: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<StreamOptions>,
}
/// Asks a Chat Completions stream to report its token usage in a last chunk.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct StreamOptions {
    include_usage: bool,
}
/// The tokens a provider reported for one reply. Chat Completions names them
/// `prompt_tokens` and `completion_tokens`, the Responses API
/// `input_tokens` and `output_tokens`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct TokenUsage {
    #[serde(default, alias = "prompt_tokens")]
    pub input_tokens: u64,
    #[serde(default, alias = "completion_tokens")]
    pub output_tokens: u64,
}
/// Makes the model call one named tool instead of answering in text.
#[derive(Clone, Debug, Serialize)]
pub struct ToolChoice {
    #[serde(rename = "type")]
    kind: &'static str,
    function: ToolChoiceFunction,
}
#[derive(Clone, Debug, Serialize)]
struct ToolChoiceFunction {
    name: &'static str,
}
impl ToolChoice {
    pub fn function(name: &'static str) -> Self {
        Self {
            kind: "function",
            function: ToolChoiceFunction { name },
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: ToolFunctionCall,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolFunctionCall {
    pub name: String,
    pub arguments: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct ChatCompletion {
    pub choices: Vec<Choice>,
    #[serde(default)]
    pub usage: Option<TokenUsage>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Choice {
    pub message: AssistantMessage,
    #[serde(default)]
    pub finish_reason: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct AssistantMessage {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// Opaque items to send back with the tool calls, kept with them but never
    /// shown to users or given to tools and extensions.
    #[serde(skip)]
    pub provider_items: Vec<Value>,
    /// The tokens the provider reported for the reply, if it did.
    #[serde(skip)]
    pub usage: Option<TokenUsage>,
}

/// How much of a refusal is read for its reason.
const MAX_REFUSAL_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("provider request timed out")]
    Timeout,
    #[error("provider is unavailable")]
    Unavailable,
    #[error("provider rejected the request")]
    Rejected,
    #[error("the conversation is too long for the model")]
    ConversationTooLong,
    #[error("provider returned malformed data")]
    Malformed,
    #[error("provider response exceeded the {0} limit")]
    TooLarge(ResponseLimit),
}

/// Which limit on what Attricat keeps of a provider reply it went over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseLimit {
    /// A non-streamed reply's body.
    Body,
    /// One server-sent event of a streamed reply.
    StreamEvent,
    AssistantContent,
    ToolCalls,
    ToolCallArguments,
    /// The opaque items a reply's tool calls need sent back.
    ProviderItems,
}

impl std::fmt::Display for ResponseLimit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Body => "response body",
            Self::StreamEvent => "stream event",
            Self::AssistantContent => "assistant text",
            Self::ToolCalls => "tool call count",
            Self::ToolCallArguments => "tool call arguments",
            Self::ProviderItems => "provider items",
        })
    }
}

impl OpenAiCompatibleClient {
    pub fn new(config: &AgentProviderConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(config.request_timeout)
            .build()
            .map_err(|_| ProviderError::Unavailable)?;
        Ok(Self {
            client,
            api: config.api,
            base_url: config.base_url.clone(),
            api_key: config.api_key().to_owned(),
            model: config.model.clone(),
            reasoning_effort: config.reasoning_effort.clone(),
            max_tool_rounds: config.max_tool_rounds,
            read_only: config.read_only,
            stream_usage: config.stream_usage,
        })
    }
    /// The model every request names, as usage is recorded under.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// Model and tool round trips a run may take between human approvals.
    pub fn max_tool_rounds(&self) -> u16 {
        self.max_tool_rounds
    }
    /// Whether runs on this client may only use read tools.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    /// This client, limited to read tools, for a workspace whose agent may
    /// only read: a demo, whose visitors share accounts.
    #[must_use]
    pub fn read_only_if(mut self, read_only: bool) -> Self {
        self.read_only |= read_only;
        self
    }
    pub async fn complete(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        tool_choice: Option<ToolChoice>,
    ) -> Result<ChatCompletion, ProviderError> {
        if self.api == AgentProviderApi::Responses {
            let body = self
                .read_body(self.responses_request(messages, tools, tool_choice, false))
                .await?;
            let body: Value =
                serde_json::from_slice(&body).map_err(|_| ProviderError::Malformed)?;
            let message = ResponsesReply::read(&body)?;
            return Ok(ChatCompletion {
                usage: message.usage,
                choices: vec![Choice {
                    message,
                    finish_reason: None,
                }],
            });
        }
        let request = self
            .client
            .post(api_url(&self.base_url, CHAT_COMPLETIONS_PATH))
            .bearer_auth(&self.api_key)
            .json(&ChatRequest {
                model: self.model.clone(),
                reasoning_effort: self.reasoning_effort.clone(),
                messages,
                tools,
                parallel_tool_calls: false,
                tool_choice,
                stream: false,
                stream_options: None,
            });
        let body = self.read_body(request).await?;
        serde_json::from_slice(&body).map_err(|_| ProviderError::Malformed)
    }

    /// Sends a request and reads its whole body, within the limit on a
    /// non-streamed reply.
    async fn read_body(&self, request: reqwest::RequestBuilder) -> Result<Vec<u8>, ProviderError> {
        let response = accepted(request.send().await.map_err(map_request_error)?).await?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PROVIDER_BODY_BYTES as u64)
        {
            return Err(ProviderError::TooLarge(ResponseLimit::Body));
        }
        let mut body = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(map_request_error)?;
            if body
                .len()
                .checked_add(chunk.len())
                .is_none_or(|size| size > MAX_PROVIDER_BODY_BYTES)
            {
                return Err(ProviderError::TooLarge(ResponseLimit::Body));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// A `POST /responses` request.
    fn responses_request(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        tool_choice: Option<ToolChoice>,
        stream: bool,
    ) -> reqwest::RequestBuilder {
        let settings = RequestSettings {
            model: &self.model,
            reasoning_effort: self.reasoning_effort.as_deref(),
        };
        self.client
            .post(api_url(&self.base_url, RESPONSES_PATH))
            .bearer_auth(&self.api_key)
            .json(&responses::request_body(
                &settings,
                messages,
                tools,
                tool_choice,
                stream,
            ))
    }

    /// Reads OpenAI SSE frames and invokes `on_delta` for each non-empty text
    /// delta. Tool calls are returned after the terminal frame.
    pub async fn stream(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        mut on_delta: impl FnMut(&str),
    ) -> Result<AssistantMessage, ProviderError> {
        if self.api == AgentProviderApi::Responses {
            return self.stream_responses(messages, tools, on_delta).await;
        }
        let response = self
            .client
            .post(api_url(&self.base_url, CHAT_COMPLETIONS_PATH))
            .bearer_auth(&self.api_key)
            .json(&ChatRequest {
                model: self.model.clone(),
                reasoning_effort: self.reasoning_effort.clone(),
                messages,
                tools,
                parallel_tool_calls: false,
                tool_choice: None,
                stream: true,
                stream_options: self.stream_usage.then_some(StreamOptions {
                    include_usage: true,
                }),
            })
            .send()
            .await
            .map_err(map_request_error)?;
        let response = accepted(response).await?;
        let mut stream = response.bytes_stream();
        let mut events = SseReader::new(MAX_PROVIDER_FRAME_BUFFER_BYTES);
        let mut reply = ReplyBuilder::default();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(map_request_error)?;
            for data in events.push(&chunk)? {
                if data == DONE_SENTINEL {
                    return reply.finish();
                }
                let event: StreamChunk =
                    serde_json::from_str(&data).map_err(|_| ProviderError::Malformed)?;
                // Some providers accept the request, then fail partway.
                if let Some(error) = event.error {
                    return Err(responses::failure(&error));
                }
                // Sent in the last chunk when asked for, and by some
                // providers unasked, sometimes running totals in each.
                if let Some(usage) = event.usage {
                    reply.usage = Some(usage);
                }
                for choice in event.choices {
                    if let Some(text) = choice.delta.content {
                        reply.push_text(&text)?;
                        on_delta(&text);
                    }
                    for call in choice.delta.tool_calls {
                        let slot = reply.call(call.index)?;
                        // Continuation chunks can repeat an empty ID.
                        if let Some(id) = call.id.filter(|id| !id.is_empty()) {
                            slot.id = id;
                        }
                        if let Some(kind) = call.kind {
                            slot.kind = kind;
                        }
                        if let Some(function) = call.function {
                            if let Some(name) = function.name {
                                slot.name = name;
                            }
                            if let Some(arguments) = function.arguments {
                                slot.push_arguments(&arguments)?;
                            }
                        }
                    }
                }
            }
        }
        Err(ProviderError::Malformed)
    }

    /// Streams a Responses API reply, which ends with its completed event.
    async fn stream_responses(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        mut on_delta: impl FnMut(&str),
    ) -> Result<AssistantMessage, ProviderError> {
        let response = self
            .responses_request(messages, tools, None, true)
            .send()
            .await
            .map_err(map_request_error)?;
        let response = accepted(response).await?;
        let mut stream = response.bytes_stream();
        let mut events = SseReader::new(MAX_RESPONSES_EVENT_BYTES);
        let mut reply = ResponsesReply::default();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(map_request_error)?;
            for data in events.push(&chunk)? {
                // Not sent by OpenAI, but some compatible providers add it
                // after the completed event, which alone ends the reply.
                if data == DONE_SENTINEL {
                    continue;
                }
                let event: Value =
                    serde_json::from_str(&data).map_err(|_| ProviderError::Malformed)?;
                if let Progress::Finished = reply.apply(&event, &mut on_delta)? {
                    return reply.finish();
                }
            }
        }
        Err(ProviderError::Malformed)
    }
}

/// The data of the event that ends a Chat Completions stream.
const DONE_SENTINEL: &str = "[DONE]";

const CHAT_COMPLETIONS_PATH: &str = "chat/completions";
const RESPONSES_PATH: &str = "responses";

/// The URL of an API at `path` under the provider's base URL, keeping its
/// version path, such as `/v1`.
fn api_url(base_url: &Url, path: &str) -> Url {
    let mut url = base_url.clone();
    url.set_path(&format!("{}/{path}", url.path().trim_end_matches('/')));
    url
}

/// How much of a provider's error message is logged.
const MAX_LOGGED_REASON_CHARS: usize = 500;

/// What an OpenAI-compatible provider says about a request it refused:
/// `{"error": {"message", "type", "code", "param"}}`. Anything else is logged
/// as its raw text.
#[derive(Debug, Default, PartialEq, Eq)]
struct RefusalReason {
    code: Option<String>,
    kind: Option<String>,
    param: Option<String>,
    message: Option<String>,
}

impl RefusalReason {
    fn parse(body: &[u8]) -> Self {
        #[derive(Deserialize)]
        struct Envelope {
            error: Detail,
        }
        #[derive(Deserialize)]
        struct Detail {
            #[serde(default)]
            message: Option<String>,
            #[serde(rename = "type", default)]
            kind: Option<String>,
            #[serde(default)]
            code: Option<serde_json::Value>,
            #[serde(default)]
            param: Option<String>,
        }
        match serde_json::from_slice::<Envelope>(body) {
            Ok(Envelope { error }) => Self::from_fields(
                error.code.as_ref(),
                error.kind.as_deref(),
                error.param.as_deref(),
                error.message.as_deref(),
            ),
            Err(_) => Self {
                message: logged_text(&String::from_utf8_lossy(body)),
                ..Self::default()
            },
        }
    }

    /// The reason from its fields, each trimmed and cut short for the log.
    fn from_fields(
        code: Option<&Value>,
        kind: Option<&str>,
        param: Option<&str>,
        message: Option<&str>,
    ) -> Self {
        Self {
            // Some providers send a numeric code.
            code: code.and_then(|code| match code {
                Value::String(code) => logged_text(code),
                Value::Number(code) => Some(code.to_string()),
                _ => None,
            }),
            kind: kind.and_then(logged_text),
            param: param.and_then(logged_text),
            message: message.and_then(logged_text),
        }
    }

    /// Whether the provider refused the request for its length.
    fn refuses_length(&self) -> bool {
        [&self.code, &self.message]
            .into_iter()
            .flatten()
            .any(|text| refuses_length(text.as_bytes()))
    }

    /// Logs why a reply the provider had accepted failed.
    fn log_failure(&self, summary: &'static str) {
        tracing::warn!(
            provider_code = self.code.as_deref(),
            provider_type = self.kind.as_deref(),
            provider_param = self.param.as_deref(),
            provider_message = self.message.as_deref(),
            "{summary}"
        );
    }

    fn log(&self, status: StatusCode, summary: &'static str) {
        tracing::warn!(
            %status,
            provider_code = self.code.as_deref(),
            provider_type = self.kind.as_deref(),
            provider_param = self.param.as_deref(),
            provider_message = self.message.as_deref(),
            "{summary}"
        );
    }
}

/// Text a provider sent about an error, trimmed and cut short for the log.
fn logged_text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.chars().take(MAX_LOGGED_REASON_CHARS).collect())
}

/// Reads at most `MAX_REFUSAL_BODY_BYTES` of a refusal's body.
async fn refusal_body(response: reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(Ok(chunk)) = stream.next().await {
        let room = MAX_REFUSAL_BODY_BYTES - body.len();
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if body.len() == MAX_REFUSAL_BODY_BYTES {
            break;
        }
    }
    body
}

/// Passes a successful response on, and logs why the provider refused any
/// other. A refusal because the request is too long has its own error, since
/// retrying the same conversation can never succeed.
async fn accepted(response: reqwest::Response) -> Result<reqwest::Response, ProviderError> {
    let code = response.status();
    if code.is_success() {
        return Ok(response);
    }
    let body = refusal_body(response).await;
    let reason = RefusalReason::parse(&body);
    if code == StatusCode::TOO_MANY_REQUESTS || code.is_server_error() {
        reason.log(code, "agent provider returned an unavailable status");
        return Err(ProviderError::Unavailable);
    }
    if (code == StatusCode::BAD_REQUEST || code == StatusCode::PAYLOAD_TOO_LARGE)
        && refuses_length(&body)
    {
        reason.log(code, "agent provider refused the conversation's length");
        return Err(ProviderError::ConversationTooLong);
    }
    reason.log(code, "agent provider rejected the request");
    Err(ProviderError::Rejected)
}

/// What OpenAI-compatible providers say when a request exceeds a model's limit.
fn refuses_length(body: &[u8]) -> bool {
    let body =
        String::from_utf8_lossy(&body[..body.len().min(MAX_REFUSAL_BODY_BYTES)]).to_lowercase();
    [
        "context_length_exceeded",
        "maximum context length",
        "prompt is too long",
        "too many tokens",
        "input is too long",
    ]
    .iter()
    .any(|phrase| body.contains(phrase))
}

fn map_request_error(error: reqwest::Error) -> ProviderError {
    tracing::warn!(error = %format!("{error:#}"), "agent provider HTTP request failed");
    if error.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::Unavailable
    }
}
#[derive(Deserialize)]
struct StreamChunk {
    #[serde(default, deserialize_with = "null_as_empty")]
    choices: Vec<StreamChoice>,
    #[serde(default)]
    usage: Option<TokenUsage>,
    #[serde(default)]
    error: Option<Value>,
}
#[derive(Deserialize)]
struct StreamChoice {
    delta: StreamDelta,
}
#[derive(Deserialize)]
struct StreamDelta {
    #[serde(default)]
    content: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    tool_calls: Vec<StreamToolCall>,
}
/// Some providers send `"tool_calls": null` rather than leaving the field out.
fn null_as_empty<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}
#[derive(Deserialize)]
struct StreamToolCall {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    function: Option<StreamFunction>,
}
#[derive(Deserialize)]
struct StreamFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}
#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_a_refusal_for_length() {
        for body in [
            r#"{"error":{"code":"context_length_exceeded"}}"#,
            "This model's maximum context length is 8192 tokens",
            r#"{"error":{"message":"prompt is too long: 300000 tokens"}}"#,
        ] {
            assert!(super::refuses_length(body.as_bytes()), "{body}");
        }
        assert!(!super::refuses_length(
            b"{\"error\":\"invalid tool schema\"}"
        ));
    }

    #[test]
    fn reads_why_a_provider_refused_a_request() {
        use super::RefusalReason;
        assert_eq!(
            RefusalReason::parse(
                br#"{"error":{"message":"The model `gpt-x` does not exist or you do not have access to it.","type":"invalid_request_error","param":"model","code":"model_not_found"}}"#
            ),
            RefusalReason {
                code: Some("model_not_found".into()),
                kind: Some("invalid_request_error".into()),
                param: Some("model".into()),
                message: Some(
                    "The model `gpt-x` does not exist or you do not have access to it.".into()
                ),
            }
        );
        assert_eq!(
            RefusalReason::parse(br#"{"error":{"message":"Bad","code":400,"param":null}}"#),
            RefusalReason {
                code: Some("400".into()),
                message: Some("Bad".into()),
                ..RefusalReason::default()
            }
        );
        // Text that is not the OpenAI error shape is logged as it is, cut short.
        let long = "x".repeat(super::MAX_LOGGED_REASON_CHARS + 10);
        assert_eq!(
            RefusalReason::parse(long.as_bytes())
                .message
                .map(|text| text.len()),
            Some(super::MAX_LOGGED_REASON_CHARS)
        );
        assert_eq!(RefusalReason::parse(b""), RefusalReason::default());
    }

    use super::{
        CHAT_COMPLETIONS_PATH, ChatMessage, ChatRequest, OpenAiCompatibleClient, ProviderError,
        RESPONSES_PATH, ResponseLimit, TokenUsage, ToolCall, ToolChoice, api_url,
        responses::tests::recording_client,
        stream::{PartialToolCall, finish_calls},
    };
    use crate::agents::{
        AgentProviderConfig, MAX_ASSISTANT_CONTENT_BYTES, MAX_PROVIDER_BODY_BYTES,
        MAX_PROVIDER_FRAME_BUFFER_BYTES, MAX_TOOL_CALL_ARGUMENT_BYTES, MAX_TOOL_CALLS,
    };
    use attricat_domain::states::AgentProviderApi;
    use axum::{
        Router,
        body::Body,
        http::{Response, header},
        routing::post,
    };
    use futures_util::StreamExt;
    use url::Url;

    use crate::agent_tools::{ToolDefinition, ToolFunction};

    async fn mock_client(body: String) -> (OpenAiCompatibleClient, tokio::task::JoinHandle<()>) {
        let frames = body
            .split_inclusive("\n\n")
            .map(|frame| bytes::Bytes::copy_from_slice(frame.as_bytes()))
            .collect::<Vec<_>>();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move || async move {
                Response::builder()
                    .header(header::CONTENT_TYPE, "text/event-stream")
                    .body(Body::from_stream(futures_util::stream::iter(
                        frames.into_iter().map(Ok::<_, std::convert::Infallible>),
                    )))
                    .unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let config = AgentProviderConfig::from_values(
            |name| match name {
                "LLM_BASE_URL" => Some(format!("http://{address}/v1")),
                _ => None,
            },
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap();
        (OpenAiCompatibleClient::new(&config).unwrap(), server)
    }

    #[test]
    fn preserves_the_provider_version_path_when_building_api_urls() {
        let base = Url::parse("http://provider.test/v1").unwrap();
        assert_eq!(
            api_url(&base, CHAT_COMPLETIONS_PATH).as_str(),
            "http://provider.test/v1/chat/completions"
        );
        assert_eq!(
            api_url(&base, RESPONSES_PATH).as_str(),
            "http://provider.test/v1/responses"
        );
    }

    /// The exact bytes a Chat Completions request sends when `LLM_API` is not
    /// set, so that adding the Responses API cannot change them. Kept items
    /// on a tool-call message are never sent here.
    #[test]
    fn sends_chat_completions_requests_unchanged_when_no_api_is_chosen() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (client, received, server) = recording_client(
                &[],
                "/v1/chat/completions",
                vec![(axum::http::StatusCode::OK, "data: {\"choices\":[{\"delta\":{\"content\":\"Done.\"}}]}\n\ndata: [DONE]\n\n".to_owned())],
            )
            .await;
            assert_eq!(client.api, AgentProviderApi::ChatCompletions);
            let call: ToolCall = serde_json::from_value(serde_json::json!({
                "id": "call_1",
                "type": "function",
                "function": {"name": "get_record", "arguments": "{\"id\":\"r1\"}"},
            }))
            .unwrap();
            let message = |role: &str, content: serde_json::Value| ChatMessage {
                role: role.into(),
                content,
                tool_call_id: None,
                tool_calls: None,
                provider_items: Vec::new(),
            };
            let messages = vec![
                message("system", serde_json::json!("Be brief.")),
                message("user", serde_json::json!("Show r1")),
                ChatMessage {
                    tool_calls: Some(vec![call]),
                    provider_items: vec![serde_json::json!({"type": "reasoning", "encrypted_content": "secret"})],
                    ..message("assistant", serde_json::Value::Null)
                },
                ChatMessage {
                    tool_call_id: Some("call_1".into()),
                    ..message("tool", serde_json::json!([{"type": "text", "text": "{}"}]))
                },
            ];
            let tools = vec![ToolDefinition {
                kind: "function",
                function: ToolFunction {
                    name: "get_record",
                    description: "Reads a record.",
                    parameters: serde_json::json!({"type": "object"}),
                },
            }];
            client.stream(messages, tools, |_| {}).await.unwrap();
            server.abort();
            let expected = format!(
                concat!(
                    r#"{{"model":"{}","messages":["#,
                    r#"{{"role":"system","content":"Be brief."}},"#,
                    r#"{{"role":"user","content":"Show r1"}},"#,
                    r#"{{"role":"assistant","content":null,"tool_calls":[{{"id":"call_1","type":"function","function":{{"name":"get_record","arguments":"{{\"id\":\"r1\"}}"}}}}]}},"#,
                    r#"{{"role":"tool","content":[{{"type":"text","text":"{{}}"}}],"tool_call_id":"call_1"}}],"#,
                    r#""tools":[{{"type":"function","function":{{"name":"get_record","description":"Reads a record.","parameters":{{"type":"object"}}}}}}],"#,
                    r#""parallel_tool_calls":false,"stream":true}}"#,
                ),
                client.model
            );
            assert_eq!(
                std::str::from_utf8(&received.lock().unwrap()[0]).unwrap(),
                expected
            );
        });
    }

    /// Chat Completions reports usage in the last chunk of a stream asked for
    /// it, and in a reply that is not streamed; the option is sent only when
    /// the deployment turns it on.
    #[test]
    fn reads_the_token_usage_chat_completions_reports() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let stream = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Done.\"}}],\"usage\":null}\n\n",
                "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":120,\"completion_tokens\":7,\"total_tokens\":127}}\n\n",
                "data: [DONE]\n\n",
            );
            let (client, received, server) = recording_client(
                &[("LLM_STREAM_USAGE", "true")],
                "/v1/chat/completions",
                vec![
                    (axum::http::StatusCode::OK, stream.to_owned()),
                    (
                        axum::http::StatusCode::OK,
                        r#"{"choices":[{"message":{"content":"Title"}}],"usage":{"prompt_tokens":30,"completion_tokens":2}}"#.to_owned(),
                    ),
                ],
            )
            .await;
            let reply = client.stream(vec![], vec![], |_| {}).await.unwrap();
            let completion = client.complete(vec![], vec![], None).await.unwrap();
            server.abort();
            assert_eq!(
                reply.usage,
                Some(TokenUsage {
                    input_tokens: 120,
                    output_tokens: 7
                })
            );
            let expected = Some(TokenUsage {
                input_tokens: 30,
                output_tokens: 2,
            });
            assert_eq!(completion.usage, expected);
            let received = received.lock().unwrap();
            let streamed: serde_json::Value = serde_json::from_slice(&received[0]).unwrap();
            assert_eq!(
                streamed["stream_options"],
                serde_json::json!({"include_usage": true})
            );
            let completed: serde_json::Value = serde_json::from_slice(&received[1]).unwrap();
            assert!(completed.get("stream_options").is_none());
        });
    }

    #[test]
    fn a_stream_without_usage_reports_none() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (client, server) = mock_client(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Done.\"}}]}\n\ndata: [DONE]\n\n"
                    .to_owned(),
            )
            .await;
            let reply = client.stream(vec![], vec![], |_| {}).await.unwrap();
            server.abort();
            assert_eq!(reply.usage, None);
        });
    }

    #[test]
    fn disables_parallel_tool_calls_in_provider_requests() {
        let request = ChatRequest {
            model: "test".into(),
            reasoning_effort: None,
            messages: vec![],
            tools: vec![],
            parallel_tool_calls: false,
            tool_choice: None,
            stream: true,
            stream_options: None,
        };
        let body = serde_json::to_value(request).unwrap();
        assert_eq!(body["parallel_tool_calls"], false);
        assert!(body.get("reasoning_effort").is_none());
        assert!(body.get("tool_choice").is_none());
    }

    #[test]
    fn names_a_required_tool_in_provider_requests() {
        let body = serde_json::to_value(ChatRequest {
            model: "test".into(),
            reasoning_effort: None,
            messages: vec![],
            tools: vec![],
            parallel_tool_calls: false,
            tool_choice: Some(ToolChoice::function("propose")),
            stream: false,
            stream_options: None,
        })
        .unwrap();
        assert_eq!(
            body["tool_choice"],
            serde_json::json!({"type": "function", "function": {"name": "propose"}})
        );
    }

    #[test]
    fn includes_configured_reasoning_effort() {
        let config = AgentProviderConfig::from_values(
            |name| match name {
                "LLM_REASONING_EFFORT" => Some("none".to_owned()),
                _ => None,
            },
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap();
        let client = OpenAiCompatibleClient::new(&config).unwrap();
        let body = serde_json::to_value(ChatRequest {
            model: client.model.clone(),
            reasoning_effort: client.reasoning_effort,
            messages: vec![],
            tools: vec![],
            parallel_tool_calls: false,
            tool_choice: None,
            stream: true,
            stream_options: None,
        })
        .unwrap();
        assert_eq!(body["reasoning_effort"], "none");
    }

    #[test]
    fn accepts_crlf_delimited_sse_frames() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n";
            let (client, server) = mock_client(body.to_owned()).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert_eq!(result.unwrap().content.as_deref(), Some("hello"));
        });
    }

    #[test]
    fn accepts_utf8_code_points_split_across_network_chunks() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let frame = "data: {\"choices\":[{\"delta\":{\"content\":\"café\"}}]}\n\n";
            let split = frame
                .as_bytes()
                .iter()
                .position(|byte| *byte == 0xc3)
                .unwrap()
                + 1;
            let chunks = vec![
                bytes::Bytes::copy_from_slice(&frame.as_bytes()[..split]),
                bytes::Bytes::copy_from_slice(&frame.as_bytes()[split..]),
                bytes::Bytes::from_static(b"data: [DONE]\n\n"),
            ];
            let app = Router::new().route(
                "/v1/chat/completions",
                post(move || async move {
                    let stream = futures_util::stream::iter(chunks).then(|chunk| async move {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                        Ok::<_, std::convert::Infallible>(chunk)
                    });
                    Response::builder()
                        .header(header::CONTENT_TYPE, "text/event-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let config = AgentProviderConfig::from_values(
                |name| match name {
                    "LLM_BASE_URL" => Some(format!("http://{address}/v1")),
                    _ => None,
                },
                Some(secrecy::SecretString::from("test-key")),
            )
            .unwrap()
            .unwrap();
            let client = OpenAiCompatibleClient::new(&config).unwrap();
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert_eq!(result.unwrap().content.as_deref(), Some("café"));
        });
    }

    #[test]
    fn ignores_large_reasoning_streams() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let frame = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"x\"}}]}\n\n";
            let body = format!(
                "{}data: [DONE]\n\n",
                frame.repeat(128 * 1024 / frame.len() + 1)
            );
            assert!(body.len() > 64 * 1024);
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(result.is_ok());
        });
    }

    #[test]
    fn rejects_oversized_unframed_completion_without_content_length() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (client, server) = mock_client("x".repeat(MAX_PROVIDER_BODY_BYTES + 1)).await;
            let result = client.complete(vec![], vec![], None).await;
            server.abort();
            assert!(matches!(
                result,
                Err(ProviderError::TooLarge(ResponseLimit::Body))
            ));
        });
    }

    /// A tool-call delta the way OpenAI streams it: one event per token, each
    /// repeating the response's envelope.
    fn enveloped_argument_delta(arguments: &str) -> String {
        let event = serde_json::json!({
            "id": "chatcmpl-0123456789abcdefghijklmnopqrs",
            "object": "chat.completion.chunk",
            "created": 1_765_290_000,
            "model": "provider-model-2026-01-01",
            "service_tier": "default",
            "system_fingerprint": "fp_0123456789",
            "choices": [{
                "index": 0,
                "delta": {"tool_calls": [{"index": 0, "function": {"arguments": arguments}}]},
                "logprobs": null,
                "finish_reason": null,
            }],
            "obfuscation": "q8Zk3vR",
        });
        format!("data: {event}\n\n")
    }

    #[test]
    fn assembles_tool_arguments_streamed_with_more_envelope_than_payload() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let value = "Markdown *text* with \"quotes\" and a line\n".repeat(300);
            let arguments = serde_json::json!({"values": {"notes": value}}).to_string();
            assert!(arguments.len() < MAX_TOOL_CALL_ARGUMENT_BYTES);
            let mut body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"update_record\",\"arguments\":\"\"}}]}}]}\n\n".to_owned();
            // About four bytes a token, so far more envelope than arguments.
            for piece in arguments.as_bytes().chunks(4) {
                body.push_str(&enveloped_argument_delta(std::str::from_utf8(piece).unwrap()));
            }
            body.push_str("data: [DONE]\n\n");
            assert!(body.len() > 1024 * 1024);
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            let calls = result.unwrap().tool_calls;
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].function.name, "update_record");
            assert_eq!(calls[0].function.arguments, arguments);
        });
    }

    #[test]
    fn rejects_a_stream_event_over_its_limit() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let text = "x".repeat(MAX_PROVIDER_FRAME_BUFFER_BYTES);
            let body = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\ndata: [DONE]\n\n"
            );
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(
                result,
                Err(ProviderError::TooLarge(ResponseLimit::StreamEvent))
            ));
        });
    }

    #[test]
    fn reports_malformed_streams_as_malformed() {
        let call_start = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"function\":{\"name\":\"get_record\"}}]}}]}\n\n";
        for body in [
            // A frame that is not JSON.
            "data: {\"choices\":[\n\ndata: [DONE]\n\n".to_owned(),
            // A stream that ends without its terminal frame.
            "data: {\"choices\":[{\"delta\":{\"content\":\"cut\"}}]}\n\n".to_owned(),
            // A tool call without a name, then without an ID.
            call_start.replace(",\"function\":{\"name\":\"get_record\"}", "") + "data: [DONE]\n\n",
            call_start.replace("\"id\":\"call_1\",", "") + "data: [DONE]\n\n",
        ] {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let (client, server) = mock_client(body.clone()).await;
                let result = client.stream(vec![], vec![], |_| {}).await;
                server.abort();
                assert!(matches!(result, Err(ProviderError::Malformed)), "{body}");
            });
        }
    }

    #[test]
    fn reports_an_error_sent_during_a_stream() {
        let text = "data: {\"choices\":[{\"delta\":{\"content\":\"cut\"}}]}\n\n";
        for (code, message, expected) in [
            ("server_error", "Overloaded.", ProviderError::Unavailable),
            (
                "context_length_exceeded",
                "Too long.",
                ProviderError::ConversationTooLong,
            ),
            ("invalid_prompt", "Invalid.", ProviderError::Rejected),
        ] {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let error = serde_json::json!({"error": {"code": code, "message": message}});
                let body = format!("{text}data: {error}\n\ndata: [DONE]\n\n");
                let (client, server) = mock_client(body).await;
                let result = client.stream(vec![], vec![], |_| {}).await;
                server.abort();
                assert_eq!(
                    result.unwrap_err().to_string(),
                    expected.to_string(),
                    "{code}"
                );
            });
        }
    }

    #[test]
    fn reports_a_stream_that_stalls_as_timed_out() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let app = Router::new().route(
                "/v1/chat/completions",
                post(|| async {
                    let start = bytes::Bytes::from_static(
                        b"data: {\"choices\":[{\"delta\":{\"content\":\"cut\"}}]}\n\n",
                    );
                    let stream =
                        futures_util::stream::iter([Ok::<_, std::convert::Infallible>(start)])
                            .chain(futures_util::stream::pending());
                    Response::builder()
                        .header(header::CONTENT_TYPE, "text/event-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let config = AgentProviderConfig::from_values(
                |name| match name {
                    "LLM_BASE_URL" => Some(format!("http://{address}/v1")),
                    "LLM_REQUEST_TIMEOUT_SECONDS" => Some("1".to_owned()),
                    _ => None,
                },
                Some(secrecy::SecretString::from("test-key")),
            )
            .unwrap()
            .unwrap();
            let client = OpenAiCompatibleClient::new(&config).unwrap();
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(result, Err(ProviderError::Timeout)), "{result:?}");
        });
    }

    #[test]
    fn rejects_oversized_fragmented_tool_arguments() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let mut body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_record\",\"arguments\":\"\"}}]}}]}\n\n".to_owned();
            let fragment = "x".repeat(1024);
            let frame = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"arguments\":\"{fragment}\"}}}}]}}}}]}}\n\n"
            );
            body.push_str(&frame.repeat(MAX_TOOL_CALL_ARGUMENT_BYTES / fragment.len() + 1));
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(
                result,
                Err(ProviderError::TooLarge(ResponseLimit::ToolCallArguments))
            ));
        });
    }

    #[test]
    fn rejects_too_many_tool_calls() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":INDEX}]}}]}\n\n"
                .replace("INDEX", &MAX_TOOL_CALLS.to_string());
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(
                result,
                Err(ProviderError::TooLarge(ResponseLimit::ToolCalls))
            ));
        });
    }

    #[test]
    fn rejects_oversized_accumulated_assistant_text() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let fragment = "x".repeat(1024);
            let frame =
                format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{fragment}\"}}}}]}}\n\n");
            let body = format!(
                "{}data: [DONE]\n\n",
                frame.repeat(MAX_ASSISTANT_CONTENT_BYTES / fragment.len() + 1)
            );
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(
                result,
                Err(ProviderError::TooLarge(ResponseLimit::AssistantContent))
            ));
        });
    }

    #[test]
    fn completes_fragmented_tool_calls_and_rejects_incomplete_ones() {
        let calls = finish_calls(vec![PartialToolCall {
            id: "call_1".into(),
            kind: String::new(),
            name: "get_record".into(),
            arguments: r#"{"record_id":"abc"}"#.into(),
        }])
        .unwrap();
        assert_eq!(calls[0].kind, "function");
        assert_eq!(calls[0].function.name, "get_record");
        assert!(matches!(
            finish_calls(vec![PartialToolCall::default()]),
            Err(ProviderError::Malformed)
        ));
    }
}

//! Small OpenAI-compatible Chat Completions client.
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
    agents::{
        AgentProviderConfig, MAX_ASSISTANT_CONTENT_BYTES, MAX_PROVIDER_BODY_BYTES,
        MAX_PROVIDER_FRAME_BUFFER_BYTES, MAX_TOOL_CALL_ARGUMENT_BYTES, MAX_TOOL_CALLS,
    },
};

#[derive(Clone)]
pub struct OpenAiCompatibleClient {
    client: Client,
    base_url: Url,
    api_key: String,
    model: String,
    reasoning_effort: Option<String>,
    max_tool_rounds: u16,
    read_only: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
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
}

impl OpenAiCompatibleClient {
    pub fn new(config: &AgentProviderConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(config.request_timeout)
            .build()
            .map_err(|_| ProviderError::Unavailable)?;
        Ok(Self {
            client,
            base_url: config.base_url.clone(),
            api_key: config.api_key().to_owned(),
            model: config.model.clone(),
            reasoning_effort: config.reasoning_effort.clone(),
            max_tool_rounds: config.max_tool_rounds,
            read_only: config.read_only,
        })
    }
    /// Model and tool round trips a run may take between human approvals.
    pub fn max_tool_rounds(&self) -> u16 {
        self.max_tool_rounds
    }
    /// Whether runs on this client may only use read tools.
    pub fn read_only(&self) -> bool {
        self.read_only
    }
    pub async fn complete(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        tool_choice: Option<ToolChoice>,
    ) -> Result<ChatCompletion, ProviderError> {
        let url = chat_completions_url(&self.base_url);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&ChatRequest {
                model: self.model.clone(),
                reasoning_effort: self.reasoning_effort.clone(),
                messages,
                tools,
                parallel_tool_calls: false,
                tool_choice,
                stream: false,
            })
            .send()
            .await
            .map_err(map_request_error)?;
        let response = accepted(response).await?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PROVIDER_BODY_BYTES as u64)
        {
            return Err(ProviderError::Malformed);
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
                return Err(ProviderError::Malformed);
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| ProviderError::Malformed)
    }
    /// Reads OpenAI SSE frames and invokes `on_delta` for each non-empty text
    /// delta. Tool calls are returned after the terminal frame.
    pub async fn stream(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ToolDefinition>,
        mut on_delta: impl FnMut(&str),
    ) -> Result<AssistantMessage, ProviderError> {
        let url = chat_completions_url(&self.base_url);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.api_key)
            .json(&ChatRequest {
                model: self.model.clone(),
                reasoning_effort: self.reasoning_effort.clone(),
                messages,
                tools,
                parallel_tool_calls: false,
                tool_choice: None,
                stream: true,
            })
            .send()
            .await
            .map_err(map_request_error)?;
        let response = accepted(response).await?;
        let mut stream = response.bytes_stream();
        let mut buffer = Vec::new();
        let mut received_bytes: usize = 0;
        let mut content = String::new();
        let mut calls: Vec<PartialToolCall> = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| {
                tracing::warn!(error = %error, "agent provider stream failed");
                ProviderError::Unavailable
            })?;
            received_bytes = received_bytes
                .checked_add(chunk.len())
                .filter(|bytes| *bytes <= MAX_PROVIDER_BODY_BYTES)
                .ok_or(ProviderError::Malformed)?;
            if buffer
                .len()
                .checked_add(chunk.len())
                .is_none_or(|bytes| bytes > MAX_PROVIDER_FRAME_BUFFER_BYTES)
            {
                return Err(ProviderError::Malformed);
            }
            // Network chunks may split a UTF-8 code point. Decode only after
            // the ASCII SSE frame delimiter has arrived.
            buffer.extend_from_slice(&chunk);
            while let Some((end, separator_length)) = sse_frame_end(&buffer) {
                let frame = std::str::from_utf8(&buffer[..end])
                    .map_err(|_| ProviderError::Malformed)?
                    .to_owned();
                buffer.drain(..end + separator_length);
                let data = frame
                    .lines()
                    .filter_map(|line| line.strip_prefix("data:"))
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n");
                if data.is_empty() {
                    continue;
                }
                if data == "[DONE]" {
                    return Ok(AssistantMessage {
                        content: (!content.is_empty()).then_some(content),
                        tool_calls: finish_calls(calls)?,
                    });
                }
                let event: StreamChunk =
                    serde_json::from_str(&data).map_err(|_| ProviderError::Malformed)?;
                for choice in event.choices {
                    if let Some(text) = choice.delta.content {
                        if content
                            .len()
                            .checked_add(text.len())
                            .is_none_or(|bytes| bytes > MAX_ASSISTANT_CONTENT_BYTES)
                        {
                            return Err(ProviderError::Malformed);
                        }
                        content.push_str(&text);
                        on_delta(&text);
                    }
                    for call in choice.delta.tool_calls {
                        if call.index >= MAX_TOOL_CALLS {
                            return Err(ProviderError::Malformed);
                        }
                        while calls.len() <= call.index {
                            calls.push(PartialToolCall::default());
                        }
                        let slot = &mut calls[call.index];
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
                            if let Some(args) = function.arguments {
                                if slot
                                    .arguments
                                    .len()
                                    .checked_add(args.len())
                                    .is_none_or(|bytes| bytes > MAX_TOOL_CALL_ARGUMENT_BYTES)
                                {
                                    return Err(ProviderError::Malformed);
                                }
                                slot.arguments.push_str(&args);
                            }
                        }
                    }
                }
            }
        }
        Err(ProviderError::Malformed)
    }
}
/// Where the first server-sent event frame in `buffer` ends, and the length
/// of the blank-line delimiter that ends it.
fn sse_frame_end(buffer: &[u8]) -> Option<(usize, usize)> {
    let find = |delimiter: &[u8]| {
        buffer
            .windows(delimiter.len())
            .position(|bytes| bytes == delimiter)
            .map(|index| (index, delimiter.len()))
    };
    match (find(b"\n\n"), find(b"\r\n\r\n")) {
        (Some(lf), Some(crlf)) => Some(if lf.0 < crlf.0 { lf } else { crlf }),
        (Some(frame), None) | (None, Some(frame)) => Some(frame),
        (None, None) => None,
    }
}

fn chat_completions_url(base_url: &Url) -> Url {
    let mut url = base_url.clone();
    url.set_path(&format!(
        "{}/chat/completions",
        url.path().trim_end_matches('/')
    ));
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
        let text = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.chars().take(MAX_LOGGED_REASON_CHARS).collect())
        };
        match serde_json::from_slice::<Envelope>(body) {
            Ok(Envelope { error }) => Self {
                // Some providers send a numeric code.
                code: error.code.and_then(|code| match code {
                    serde_json::Value::String(code) => text(&code),
                    serde_json::Value::Number(code) => Some(code.to_string()),
                    _ => None,
                }),
                kind: error.kind.as_deref().and_then(text),
                param: error.param.as_deref().and_then(text),
                message: error.message.as_deref().and_then(text),
            },
            Err(_) => Self {
                message: text(&String::from_utf8_lossy(body)),
                ..Self::default()
            },
        }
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
    choices: Vec<StreamChoice>,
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
#[derive(Default)]
struct PartialToolCall {
    id: String,
    kind: String,
    name: String,
    arguments: String,
}
fn finish_calls(calls: Vec<PartialToolCall>) -> Result<Vec<ToolCall>, ProviderError> {
    calls
        .into_iter()
        .map(|c| {
            if c.id.is_empty() || c.name.is_empty() {
                Err(ProviderError::Malformed)
            } else {
                Ok(ToolCall {
                    id: c.id,
                    kind: if c.kind.is_empty() {
                        "function".into()
                    } else {
                        c.kind
                    },
                    function: ToolFunctionCall {
                        name: c.name,
                        arguments: c.arguments,
                    },
                })
            }
        })
        .collect()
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
        ChatRequest, OpenAiCompatibleClient, PartialToolCall, ProviderError, ToolChoice,
        chat_completions_url, finish_calls,
    };
    use crate::agents::{
        AgentProviderConfig, MAX_ASSISTANT_CONTENT_BYTES, MAX_PROVIDER_BODY_BYTES,
        MAX_TOOL_CALL_ARGUMENT_BYTES, MAX_TOOL_CALLS,
    };
    use axum::{
        Router,
        body::Body,
        http::{Response, header},
        routing::post,
    };
    use futures_util::StreamExt;
    use url::Url;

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
    fn preserves_the_provider_version_path_when_building_chat_url() {
        assert_eq!(
            chat_completions_url(&Url::parse("http://provider.test/v1").unwrap()).as_str(),
            "http://provider.test/v1/chat/completions"
        );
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
    fn ignores_large_reasoning_streams_within_provider_byte_limit() {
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
            assert!(matches!(result, Err(ProviderError::Malformed)));
        });
    }

    #[test]
    fn rejects_many_small_frames_after_total_provider_byte_limit() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let frame = "data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\n";
            let body = frame.repeat(MAX_PROVIDER_BODY_BYTES / frame.len() + 1);
            let (client, server) = mock_client(body).await;
            let result = client.stream(vec![], vec![], |_| {}).await;
            server.abort();
            assert!(matches!(result, Err(ProviderError::Malformed)));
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
            assert!(matches!(result, Err(ProviderError::Malformed)));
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
            assert!(matches!(result, Err(ProviderError::Malformed)));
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
            assert!(matches!(result, Err(ProviderError::Malformed)));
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

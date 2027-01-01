//! The Responses API (`POST /responses`). Reasoning models that cannot turn
//! reasoning off call tools only here.
//!
//! Runs stay stateless: requests set `store: false` and never refer to an
//! earlier response, so a run never depends on what the provider kept. When a
//! reply carries reasoning, its reasoning and function-call items go back with
//! the tool results in the next request, as the provider returned them.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    AssistantMessage, ChatMessage, ProviderError, RefusalReason, ResponseLimit, TokenUsage,
    ToolChoice, stream::ReplyBuilder,
};
use crate::{
    agent_tools::ToolDefinition,
    agents::{MAX_PROVIDER_BODY_BYTES, MAX_PROVIDER_ITEMS_BYTES},
};

/// The most one streamed event may take. The terminal event repeats the whole
/// reply, its reasoning and the request's tools, so it may be as large as a
/// non-streamed reply with its kept items.
pub(super) const MAX_RESPONSES_EVENT_BYTES: usize =
    MAX_PROVIDER_BODY_BYTES + MAX_PROVIDER_ITEMS_BYTES;

/// The type of a function tool, and of a call to one.
const FUNCTION: &str = "function";
/// Provider error codes that mean it may succeed later.
const UNAVAILABLE_CODES: [&str; 3] = [
    "rate_limit_exceeded",
    "server_error",
    "server_is_overloaded",
];
/// Output item types.
const MESSAGE: &str = "message";
const FUNCTION_CALL: &str = "function_call";
const FUNCTION_CALL_OUTPUT: &str = "function_call_output";
const REASONING: &str = "reasoning";
/// Message content part types.
const OUTPUT_TEXT: &str = "output_text";
const REFUSAL: &str = "refusal";

/// The settings a request takes from the deployment.
pub(super) struct RequestSettings<'a> {
    pub(super) model: &'a str,
    pub(super) reasoning_effort: Option<&'a str>,
}

/// The body of a `POST /responses` request.
pub(super) fn request_body(
    settings: &RequestSettings<'_>,
    messages: Vec<ChatMessage>,
    tools: Vec<ToolDefinition>,
    tool_choice: Option<ToolChoice>,
    stream: bool,
) -> Value {
    let mut body = json!({
        "model": settings.model,
        "input": input_items(messages),
        "tools": tools.into_iter().map(tool).collect::<Vec<_>>(),
        // Approvals are sequential, so a reply may hold at most one call.
        "parallel_tool_calls": false,
        "store": false,
        "stream": stream,
    });
    if let Some(choice) = tool_choice {
        body["tool_choice"] = json!({"type": FUNCTION, "name": choice.function.name});
    }
    if let Some(effort) = settings.reasoning_effort {
        body["reasoning"] = json!({"effort": effort});
        // A stateless request gets its reasoning back only encrypted, and only
        // when asked; models that do not reason may refuse the request, so it
        // is asked for only when the deployment sets a reasoning effort.
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    body
}

/// A function tool, with its name and parameters at the top level. `strict`
/// stays off as in Chat Completions, where it is off by default: strict
/// schemas make every property required.
fn tool(definition: ToolDefinition) -> Value {
    json!({
        "type": FUNCTION,
        "name": definition.function.name,
        "description": definition.function.description,
        "parameters": definition.function.parameters,
        "strict": false,
    })
}

/// The conversation as input items: messages, the model's earlier function
/// calls with any items the provider needs back, and their outputs.
fn input_items(messages: Vec<ChatMessage>) -> Vec<Value> {
    let mut items = Vec::with_capacity(messages.len());
    for message in messages {
        match (
            message.role.as_str(),
            message.tool_calls,
            message.tool_call_id,
        ) {
            ("tool", _, Some(call_id)) => items.push(json!({
                "type": FUNCTION_CALL_OUTPUT,
                "call_id": call_id,
                "output": plain_text(&message.content),
            })),
            ("assistant", Some(calls), _) => {
                let replayed: Vec<&str> = message
                    .provider_items
                    .iter()
                    .filter(|item| item["type"] == FUNCTION_CALL)
                    .filter_map(|item| item["call_id"].as_str())
                    .collect();
                // A call the kept items leave out is rebuilt from the call.
                let rebuilt: Vec<Value> = calls
                    .iter()
                    .filter(|call| !replayed.contains(&call.id.as_str()))
                    .map(|call| {
                        json!({
                            "type": FUNCTION_CALL,
                            "call_id": call.id,
                            "name": call.function.name,
                            "arguments": call.function.arguments,
                        })
                    })
                    .collect();
                items.extend(message.provider_items);
                items.extend(rebuilt);
            }
            (role, _, _) => {
                if let Some(content) = message_content(role, message.content) {
                    items.push(json!({"type": MESSAGE, "role": role, "content": content}));
                }
            }
        }
    }
    items
}

/// A message's content in input form: text as it is, and parts as input text
/// and images. Earlier assistant text is plain text.
fn message_content(role: &str, content: Value) -> Option<Value> {
    match content {
        Value::Null => None,
        Value::String(text) => Some(Value::String(text)),
        Value::Array(parts) if role == "assistant" => {
            Some(Value::String(plain_text(&Value::Array(parts))))
        }
        Value::Array(parts) => Some(Value::Array(
            parts.into_iter().filter_map(input_part).collect(),
        )),
        other => Some(Value::String(other.to_string())),
    }
}

/// A Chat Completions content part as a Responses input part.
fn input_part(part: Value) -> Option<Value> {
    if let Some(text) = part.get("text").and_then(Value::as_str) {
        return Some(json!({"type": "input_text", "text": text}));
    }
    let url = part.pointer("/image_url/url").and_then(Value::as_str)?;
    Some(json!({"type": "input_image", "image_url": url}))
}

/// The text of content given as a string or as text parts.
fn plain_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A reply as its events or output items arrive.
#[derive(Default)]
pub(super) struct ResponsesReply {
    reply: ReplyBuilder,
    /// Each function call's position in the reply, by its output item ID.
    calls: HashMap<String, usize>,
    /// Reasoning and function-call items, to send back if there is reasoning.
    kept: Vec<Value>,
    kept_bytes: usize,
    reasoned: bool,
}

/// What an event means for the stream.
pub(super) enum Progress {
    Continue,
    Finished,
}

impl ResponsesReply {
    /// Applies one streamed event, passing new text to `on_delta`.
    pub(super) fn apply(
        &mut self,
        event: &Value,
        on_delta: &mut impl FnMut(&str),
    ) -> Result<Progress, ProviderError> {
        let text = |field: &str| event.get(field).and_then(Value::as_str);
        match text("type").ok_or(ProviderError::Malformed)? {
            "response.output_text.delta" | "response.refusal.delta" => {
                let delta = text("delta").ok_or(ProviderError::Malformed)?;
                self.reply.push_text(delta)?;
                on_delta(delta);
            }
            "response.output_item.added" => {
                let item = event.get("item").ok_or(ProviderError::Malformed)?;
                if item["type"] == FUNCTION_CALL {
                    self.call_item(item, false)?;
                }
            }
            "response.function_call_arguments.delta" => {
                let index = self.call_index(text("item_id"))?;
                let delta = text("delta").ok_or(ProviderError::Malformed)?;
                self.reply.call(index)?.push_arguments(delta)?;
            }
            "response.function_call_arguments.done" => {
                let index = self.call_index(text("item_id"))?;
                let arguments = text("arguments").ok_or(ProviderError::Malformed)?;
                self.reply.call(index)?.set_arguments(arguments)?;
            }
            "response.output_item.done" => {
                self.finished_item(event.get("item").ok_or(ProviderError::Malformed)?)?;
            }
            // A reply cut short, by its token limit for one, ends like a
            // Chat Completions reply that stops for its length.
            "response.completed" | "response.incomplete" => {
                self.read_usage(event.pointer("/response/usage"));
                return Ok(Progress::Finished);
            }
            "response.failed" => {
                let error = event.pointer("/response/error").unwrap_or(&Value::Null);
                return Err(failure(error));
            }
            "error" => return Err(failure(event)),
            _ => {}
        }
        Ok(Progress::Continue)
    }

    /// Reads a non-streamed reply.
    pub(super) fn read(body: &Value) -> Result<AssistantMessage, ProviderError> {
        if body["status"] == "failed" || !body["error"].is_null() {
            return Err(failure(&body["error"]));
        }
        let mut reply = Self::default();
        reply.read_usage(body.get("usage"));
        let output = body["output"].as_array().ok_or(ProviderError::Malformed)?;
        for item in output {
            if item["type"] == MESSAGE {
                for part in item["content"].as_array().into_iter().flatten() {
                    let text = match part["type"].as_str() {
                        Some(OUTPUT_TEXT) => part["text"].as_str(),
                        Some(REFUSAL) => part["refusal"].as_str(),
                        _ => None,
                    };
                    if let Some(text) = text {
                        reply.reply.push_text(text)?;
                    }
                }
            } else {
                reply.finished_item(item)?;
            }
        }
        reply.finish()
    }

    /// The reply, with the items to send back when it reasoned.
    pub(super) fn finish(self) -> Result<AssistantMessage, ProviderError> {
        let mut message = self.reply.finish()?;
        if self.reasoned {
            message.provider_items = self.kept;
        }
        Ok(message)
    }

    /// Keeps the token usage a reply reports, ignoring one it misreports.
    fn read_usage(&mut self, usage: Option<&Value>) {
        if let Some(usage) = usage.filter(|usage| !usage.is_null()) {
            self.reply.usage = serde_json::from_value::<TokenUsage>(usage.clone()).ok();
        }
    }

    /// Records a finished output item: a function call's final ID, name and
    /// arguments, and the items kept to send back.
    fn finished_item(&mut self, item: &Value) -> Result<(), ProviderError> {
        match item["type"].as_str() {
            Some(FUNCTION_CALL) => {
                self.call_item(item, true)?;
                self.keep(item)
            }
            Some(REASONING) => {
                self.reasoned = true;
                self.keep(item)
            }
            _ => Ok(()),
        }
    }

    /// Starts or completes the function call an output item describes. Only a
    /// finished item's arguments are taken, as the final ones.
    fn call_item(&mut self, item: &Value, finished: bool) -> Result<(), ProviderError> {
        let key = item["id"]
            .as_str()
            .or_else(|| item["call_id"].as_str())
            .ok_or(ProviderError::Malformed)?
            .to_owned();
        let next = self.calls.len();
        let index = *self.calls.entry(key).or_insert(next);
        let call = self.reply.call(index)?;
        if let Some(call_id) = item["call_id"].as_str().filter(|id| !id.is_empty()) {
            call_id.clone_into(&mut call.id);
        }
        if let Some(name) = item["name"].as_str().filter(|name| !name.is_empty()) {
            name.clone_into(&mut call.name);
        }
        FUNCTION.clone_into(&mut call.kind);
        if finished && let Some(arguments) = item["arguments"].as_str() {
            call.set_arguments(arguments)?;
        }
        Ok(())
    }

    fn call_index(&self, item_id: Option<&str>) -> Result<usize, ProviderError> {
        item_id
            .and_then(|id| self.calls.get(id))
            .copied()
            .ok_or(ProviderError::Malformed)
    }

    fn keep(&mut self, item: &Value) -> Result<(), ProviderError> {
        let bytes = item.to_string().len();
        self.kept_bytes = self
            .kept_bytes
            .checked_add(bytes)
            .filter(|bytes| *bytes <= MAX_PROVIDER_ITEMS_BYTES)
            .ok_or(ProviderError::TooLarge(ResponseLimit::ProviderItems))?;
        self.kept.push(item.clone());
        Ok(())
    }
}

/// The error a failed reply or an error event reports, logged and mapped like
/// a refused request.
pub(super) fn failure(error: &Value) -> ProviderError {
    let reason = RefusalReason::from_fields(
        error.get("code"),
        error.get("type").and_then(Value::as_str),
        error.get("param").and_then(Value::as_str),
        error.get("message").and_then(Value::as_str),
    );
    match reason.code.as_deref() {
        Some(code) if UNAVAILABLE_CODES.contains(&code) => {
            reason.log_failure("agent provider reply failed as unavailable");
            ProviderError::Unavailable
        }
        _ if reason.refuses_length() => {
            reason.log_failure("agent provider refused the conversation's length");
            ProviderError::ConversationTooLong
        }
        _ => {
            reason.log_failure("agent provider reply failed");
            ProviderError::Rejected
        }
    }
}

#[cfg(test)]
pub(in crate::agent_provider) mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{
        Router,
        body::{Body, Bytes},
        http::{Response, StatusCode, header},
        routing::post,
    };
    use serde_json::{Value, json};

    use super::super::{
        AssistantMessage, ChatMessage, OpenAiCompatibleClient, ProviderError, ResponseLimit,
        TokenUsage, ToolCall, ToolChoice,
    };
    use crate::{
        agent_tools::{ToolDefinition, ToolFunction},
        agents::{
            AgentProviderConfig, MAX_ASSISTANT_CONTENT_BYTES, MAX_PROVIDER_ITEMS_BYTES,
            MAX_TOOL_CALL_ARGUMENT_BYTES,
        },
    };

    /// The request bodies a mock provider received, in order.
    pub(in crate::agent_provider) type Received = Arc<Mutex<Vec<Bytes>>>;

    /// A provider at `path` that answers each request with the next reply, as
    /// a status and a body sent in its server-sent events' frames.
    pub(in crate::agent_provider) async fn recording_client(
        settings: &[(&str, &str)],
        path: &'static str,
        replies: Vec<(StatusCode, String)>,
    ) -> (
        OpenAiCompatibleClient,
        Received,
        tokio::task::JoinHandle<()>,
    ) {
        let received = Received::default();
        let replies = Arc::new(Mutex::new(replies.into_iter()));
        let recorded = received.clone();
        let app = Router::new().route(
            path,
            post(move |body: Bytes| async move {
                recorded.lock().unwrap().push(body);
                let (status, body) = replies.lock().unwrap().next().expect("an expected request");
                let frames = body
                    .split_inclusive("\n\n")
                    .map(|frame| Bytes::copy_from_slice(frame.as_bytes()))
                    .collect::<Vec<_>>();
                Response::builder()
                    .status(status)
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
        let base_url = format!("http://{address}/v1");
        let settings: Vec<(String, String)> = settings
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        let config = AgentProviderConfig::from_values(
            |name| match name {
                "LLM_BASE_URL" => Some(base_url.clone()),
                _ => settings
                    .iter()
                    .find(|(setting, _)| setting == name)
                    .map(|(_, value)| value.clone()),
            },
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap();
        (
            OpenAiCompatibleClient::new(&config).unwrap(),
            received,
            server,
        )
    }

    async fn responses_client(
        replies: Vec<(StatusCode, String)>,
    ) -> (
        OpenAiCompatibleClient,
        Received,
        tokio::task::JoinHandle<()>,
    ) {
        recording_client(
            &[("LLM_API", "responses"), ("LLM_REASONING_EFFORT", "low")],
            "/v1/responses",
            replies,
        )
        .await
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    /// One event as OpenAI streams it: named, then its data.
    fn event(data: Value) -> String {
        format!(
            "event: {}\ndata: {data}\n\n",
            data["type"].as_str().unwrap()
        )
    }

    fn stream_of(events: impl IntoIterator<Item = Value>) -> (StatusCode, String) {
        let mut body = event(json!({
            "type": "response.created",
            "sequence_number": 0,
            "response": {"id": "resp_1", "object": "response", "status": "in_progress", "output": []},
        }));
        for data in events {
            body.push_str(&event(data));
        }
        (StatusCode::OK, body)
    }

    fn completed() -> Value {
        json!({
            "type": "response.completed",
            "response": {"id": "resp_1", "object": "response", "status": "completed"},
        })
    }

    fn text_delta(delta: &str) -> Value {
        json!({
            "type": "response.output_text.delta",
            "item_id": "msg_1",
            "output_index": 0,
            "content_index": 0,
            "delta": delta,
            "obfuscation": "q8Zk3vR",
        })
    }

    fn reasoning() -> Value {
        json!({
            "id": "rs_1",
            "type": "reasoning",
            "summary": [],
            "encrypted_content": "gAAAAABencrypted",
        })
    }

    fn function_call(arguments: &str) -> Value {
        json!({
            "id": "fc_1",
            "type": "function_call",
            "status": "completed",
            "call_id": "call_1",
            "name": "update_record",
            "arguments": arguments,
        })
    }

    /// A reply that reasons and then calls one tool, its arguments streamed
    /// in `pieces`.
    fn tool_call_stream(pieces: &[&str], reasoned: bool) -> (StatusCode, String) {
        let mut events = Vec::new();
        if reasoned {
            events.push(json!({
                "type": "response.output_item.added",
                "output_index": 0,
                "item": {"id": "rs_1", "type": "reasoning", "summary": []},
            }));
            events.push(json!({"type": "response.output_item.done", "output_index": 0, "item": reasoning()}));
        }
        let mut started = function_call("");
        started["status"] = json!("in_progress");
        events.push(
            json!({"type": "response.output_item.added", "output_index": 1, "item": started}),
        );
        for piece in pieces {
            events.push(json!({
                "type": "response.function_call_arguments.delta",
                "item_id": "fc_1",
                "output_index": 1,
                "delta": piece,
            }));
        }
        let arguments = pieces.concat();
        events.push(json!({
            "type": "response.function_call_arguments.done",
            "item_id": "fc_1",
            "output_index": 1,
            "arguments": arguments,
        }));
        events.push(json!({"type": "response.output_item.done", "output_index": 1, "item": function_call(&arguments)}));
        events.push(completed());
        stream_of(events)
    }

    fn tools() -> Vec<ToolDefinition> {
        vec![ToolDefinition {
            kind: "function",
            function: ToolFunction {
                name: "update_record",
                description: "Updates a record.",
                parameters: json!({"type": "object", "properties": {"title": {"type": "string"}}}),
            },
        }]
    }

    fn message(role: &str, content: Value) -> ChatMessage {
        ChatMessage {
            role: role.into(),
            content,
            tool_call_id: None,
            tool_calls: None,
            provider_items: Vec::new(),
        }
    }

    fn body(received: &Received, index: usize) -> Value {
        serde_json::from_slice(&received.lock().unwrap()[index]).unwrap()
    }

    #[test]
    fn streams_plain_text() {
        run(async {
            let (client, received, server) = responses_client(vec![stream_of([
                text_delta("Hello"),
                text_delta(", world"),
                completed(),
            ])])
            .await;
            let mut deltas = Vec::new();
            let reply = client
                .stream(
                    vec![
                        message("system", json!("Be brief.")),
                        message("user", json!("Hi")),
                    ],
                    tools(),
                    |delta| deltas.push(delta.to_owned()),
                )
                .await;
            server.abort();
            let reply = reply.unwrap();
            assert_eq!(reply.content.as_deref(), Some("Hello, world"));
            assert!(reply.tool_calls.is_empty() && reply.provider_items.is_empty());
            assert_eq!(deltas, ["Hello", ", world"]);
            assert_eq!(
                body(&received, 0),
                json!({
                    "model": client.model,
                    "input": [
                        {"type": "message", "role": "system", "content": "Be brief."},
                        {"type": "message", "role": "user", "content": "Hi"},
                    ],
                    "tools": [{
                        "type": "function",
                        "name": "update_record",
                        "description": "Updates a record.",
                        "parameters": {"type": "object", "properties": {"title": {"type": "string"}}},
                        "strict": false,
                    }],
                    "parallel_tool_calls": false,
                    "store": false,
                    "stream": true,
                    "reasoning": {"effort": "low"},
                    "include": ["reasoning.encrypted_content"],
                })
            );
        });
    }

    #[test]
    fn assembles_a_tool_call_streamed_in_many_deltas() {
        run(async {
            let arguments =
                json!({"title": "A longer title, streamed a few bytes at a time"}).to_string();
            let pieces: Vec<&str> = arguments
                .as_bytes()
                .chunks(3)
                .map(|piece| std::str::from_utf8(piece).unwrap())
                .collect();
            let (client, _, server) =
                responses_client(vec![tool_call_stream(&pieces, false)]).await;
            let reply = client
                .stream(vec![message("user", json!("Rename it"))], tools(), |_| {})
                .await;
            server.abort();
            let reply = reply.unwrap();
            assert_eq!(reply.tool_calls.len(), 1);
            assert_eq!(reply.tool_calls[0].id, "call_1");
            assert_eq!(reply.tool_calls[0].kind, "function");
            assert_eq!(reply.tool_calls[0].function.name, "update_record");
            assert_eq!(reply.tool_calls[0].function.arguments, arguments);
            // Without reasoning, the calls themselves are enough to send back.
            assert!(reply.provider_items.is_empty());
        });
    }

    /// The runner's next request: the history, the reply's tool call, and its
    /// result.
    fn next_request(reply: AssistantMessage) -> Vec<ChatMessage> {
        let call: &ToolCall = &reply.tool_calls[0];
        let mut result = message(
            "tool",
            json!([{"type": "text", "text": "{\"updated\":true}"}]),
        );
        result.tool_call_id = Some(call.id.clone());
        vec![
            message("user", json!("Rename it")),
            ChatMessage {
                tool_calls: Some(reply.tool_calls.clone()),
                provider_items: reply.provider_items,
                ..message("assistant", Value::Null)
            },
            result,
        ]
    }

    #[test]
    fn sends_a_tool_round_trip_back_as_a_call_and_its_output() {
        run(async {
            let (client, received, server) = responses_client(vec![
                tool_call_stream(&[r#"{"title":"#, r#""New"}"#], false),
                stream_of([text_delta("Renamed."), completed()]),
            ])
            .await;
            let first = client
                .stream(vec![message("user", json!("Rename it"))], tools(), |_| {})
                .await
                .unwrap();
            let second = client.stream(next_request(first), tools(), |_| {}).await;
            server.abort();
            assert_eq!(second.unwrap().content.as_deref(), Some("Renamed."));
            assert_eq!(
                body(&received, 1)["input"],
                json!([
                    {"type": "message", "role": "user", "content": "Rename it"},
                    {"type": "function_call", "call_id": "call_1", "name": "update_record", "arguments": "{\"title\":\"New\"}"},
                    {"type": "function_call_output", "call_id": "call_1", "output": "{\"updated\":true}"},
                ])
            );
        });
    }

    #[test]
    fn carries_reasoning_into_the_next_request() {
        run(async {
            let (client, received, server) = responses_client(vec![
                tool_call_stream(&[r#"{"title":"New"}"#], true),
                stream_of([text_delta("Renamed."), completed()]),
            ])
            .await;
            let first = client
                .stream(vec![message("user", json!("Rename it"))], tools(), |_| {})
                .await
                .unwrap();
            assert_eq!(
                first.provider_items,
                [reasoning(), function_call(r#"{"title":"New"}"#)]
            );
            client
                .stream(next_request(first), tools(), |_| {})
                .await
                .unwrap();
            server.abort();
            assert_eq!(
                body(&received, 1)["input"],
                json!([
                    {"type": "message", "role": "user", "content": "Rename it"},
                    reasoning(),
                    function_call(r#"{"title":"New"}"#),
                    {"type": "function_call_output", "call_id": "call_1", "output": "{\"updated\":true}"},
                ])
            );
            assert!(body(&received, 1).get("previous_response_id").is_none());
        });
    }

    #[test]
    fn reads_the_usage_of_a_streamed_reply_from_its_completed_event() {
        run(async {
            let reported_completion = json!({
                "type": "response.completed",
                "response": {
                    "id": "resp_1", "object": "response", "status": "completed",
                    "usage": {"input_tokens": 900, "output_tokens": 12, "output_tokens_details": {"reasoning_tokens": 8}},
                },
            });
            let (client, _, server) = responses_client(vec![
                stream_of([text_delta("Hi."), reported_completion]),
                stream_of([text_delta("Hi."), completed()]),
            ])
            .await;
            let reported = client.stream(vec![], tools(), |_| {}).await.unwrap();
            let unreported = client.stream(vec![], tools(), |_| {}).await.unwrap();
            server.abort();
            assert_eq!(
                reported.usage,
                Some(TokenUsage {
                    input_tokens: 900,
                    output_tokens: 12
                })
            );
            assert_eq!(unreported.usage, None);
        });
    }

    #[test]
    fn reads_a_reply_that_is_not_streamed() {
        run(async {
            let reply = json!({
                "id": "resp_1",
                "object": "response",
                "status": "completed",
                "error": null,
                "output": [
                    reasoning(),
                    {"id": "msg_1", "type": "message", "role": "assistant", "content": [
                        {"type": "output_text", "text": "A title", "annotations": []},
                    ]},
                ],
                "usage": {"input_tokens": 40, "output_tokens": 3, "total_tokens": 43},
            });
            let (client, received, server) =
                responses_client(vec![(StatusCode::OK, reply.to_string())]).await;
            let result = client
                .complete(
                    vec![message("user", json!("Title this"))],
                    tools(),
                    Some(ToolChoice::function("update_record")),
                )
                .await;
            server.abort();
            let completion = result.unwrap();
            assert_eq!(
                completion.choices[0].message.content.as_deref(),
                Some("A title")
            );
            assert_eq!(
                completion.usage,
                Some(TokenUsage {
                    input_tokens: 40,
                    output_tokens: 3
                })
            );
            let request = body(&received, 0);
            assert_eq!(request["stream"], false);
            assert_eq!(
                request["tool_choice"],
                json!({"type": "function", "name": "update_record"})
            );
        });
    }

    #[test]
    fn maps_a_failed_response_to_a_provider_error() {
        for (code, message, expected) in [
            (
                "server_error",
                "The server had an error.",
                ProviderError::Unavailable,
            ),
            (
                "context_length_exceeded",
                "Your input exceeds the context window.",
                ProviderError::ConversationTooLong,
            ),
            ("invalid_prompt", "Invalid prompt.", ProviderError::Rejected),
        ] {
            let result = run(async {
                let (client, _, server) = responses_client(vec![stream_of([json!({
                    "type": "response.failed",
                    "response": {"id": "resp_1", "status": "failed", "error": {"code": code, "message": message}},
                })])])
                .await;
                let result = client.stream(vec![], tools(), |_| {}).await;
                server.abort();
                result
            });
            assert_eq!(
                result.unwrap_err().to_string(),
                expected.to_string(),
                "{code}"
            );
        }
        let result = run(async {
            let (client, _, server) = responses_client(vec![stream_of([json!({
                "type": "error",
                "code": "rate_limit_exceeded",
                "message": "Slow down.",
                "param": null,
            })])])
            .await;
            let result = client.stream(vec![], tools(), |_| {}).await;
            server.abort();
            result
        });
        assert!(matches!(result, Err(ProviderError::Unavailable)));
    }

    #[test]
    fn maps_an_error_status_like_chat_completions() {
        let refusal = json!({"error": {
            "message": "Unsupported value: 'reasoning.effort' does not support 'none' with this model.",
            "type": "invalid_request_error",
            "param": "reasoning.effort",
            "code": "unsupported_value",
        }});
        let result = run(async {
            let (client, _, server) =
                responses_client(vec![(StatusCode::BAD_REQUEST, refusal.to_string())]).await;
            let result = client.stream(vec![], tools(), |_| {}).await;
            server.abort();
            result
        });
        assert!(matches!(result, Err(ProviderError::Rejected)));
    }

    #[test]
    fn reports_a_stream_without_its_completed_event_as_malformed() {
        for (status, body) in [
            stream_of([text_delta("Hel")]),
            stream_of([
                json!({"type": "response.function_call_arguments.delta", "item_id": "fc_unknown", "delta": "{"}),
            ]),
            (StatusCode::OK, "data: {not json\n\n".to_owned()),
            {
                let (status, mut body) = stream_of([text_delta("Hel")]);
                body.push_str("data: [DONE]\n\n");
                (status, body)
            },
        ] {
            let result = run(async {
                let (client, _, server) = responses_client(vec![(status, body)]).await;
                let result = client.stream(vec![], tools(), |_| {}).await;
                server.abort();
                result
            });
            assert!(matches!(result, Err(ProviderError::Malformed)));
        }
    }

    #[test]
    fn applies_the_reply_limits() {
        let text = "x".repeat(1024);
        let too_much_text = stream_of(
            std::iter::repeat_n(
                text_delta(&text),
                MAX_ASSISTANT_CONTENT_BYTES / text.len() + 1,
            )
            .chain([completed()]),
        );
        let long_arguments = "a".repeat(MAX_TOOL_CALL_ARGUMENT_BYTES + 1);
        let too_long_arguments = tool_call_stream(&[&long_arguments], false);
        let mut huge_reasoning = reasoning();
        huge_reasoning["encrypted_content"] = json!("e".repeat(MAX_PROVIDER_ITEMS_BYTES));
        let too_much_reasoning = stream_of([
            json!({"type": "response.output_item.done", "output_index": 0, "item": huge_reasoning}),
            completed(),
        ]);
        for (reply, limit) in [
            (too_much_text, ResponseLimit::AssistantContent),
            (too_long_arguments, ResponseLimit::ToolCallArguments),
            (too_much_reasoning, ResponseLimit::ProviderItems),
        ] {
            let result = run(async {
                let (client, _, server) = responses_client(vec![reply]).await;
                let result = client.stream(vec![], tools(), |_| {}).await;
                server.abort();
                result
            });
            assert!(
                matches!(result, Err(ProviderError::TooLarge(hit)) if hit == limit),
                "{limit}"
            );
        }
    }

    #[test]
    fn accepts_a_long_stream_whose_envelope_outweighs_its_text() {
        run(async {
            let text = "Four";
            let count = MAX_ASSISTANT_CONTENT_BYTES / text.len();
            let reply =
                stream_of(std::iter::repeat_n(text_delta(text), count).chain([completed()]));
            assert!(reply.1.len() > 1024 * 1024);
            let (client, _, server) = responses_client(vec![reply]).await;
            let result = client.stream(vec![], tools(), |_| {}).await;
            server.abort();
            assert_eq!(
                result.unwrap().content.map(|content| content.len()),
                Some(count * text.len())
            );
        });
    }
}

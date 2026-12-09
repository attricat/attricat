//! Building provider messages from stored conversation messages.

use super::*;

const MAX_INLINE_TOOL_IMAGE_BYTES: i64 = 1024 * 1024;

const MAX_INLINE_TOOL_TEXT_BYTES: i64 = 64 * 1024;

/// The most encoded image data one provider request carries. The attachments of a
/// long conversation would otherwise all be held in memory and sent every round.
pub(super) const MAX_REQUEST_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// What stands in for an image left out of a request.
pub(super) const OMITTED_IMAGE_NOTE: &str = "An earlier image was left out to keep this request small. Use view_image with its file ID to see it again.";

/// The result given for a tool call whose run ended before it could answer.
pub(super) const UNANSWERED_TOOL_CALL_RESULT: &str = "This tool call did not finish because its run ended first. Check whether anything changed before trying again.";

/// Largest plain-text file `read_file` reads in windows.
const MAX_READ_TEXT_FILE_BYTES: i64 = 1024 * 1024;

/// Longest attached document included in a message in full; longer ones are
/// outlined and read with `read_file`.
const MAX_INLINE_DOCUMENT_CHARS: usize = 16_000;

/// Replaces the images of `message` that no longer fit in the request's budget
/// with a note, spending the budget on the ones that do.
pub(super) fn limit_inline_images(message: &mut ChatMessage, bytes_left: &mut usize) {
    let Value::Array(parts) = &mut message.content else {
        return;
    };
    for part in parts {
        let Some(url) = part.pointer("/image_url/url").and_then(Value::as_str) else {
            continue;
        };
        if url.len() <= *bytes_left {
            *bytes_left -= url.len();
        } else {
            *bytes_left = 0;
            *part = json!({"type":"text","text":OMITTED_IMAGE_NOTE});
        }
    }
}

/// Puts each tool result right after the call that asked for it, the order
/// providers require and reject a request without. History can break it: a run
/// that failed mid-way leaves calls unanswered, and a message sent during a run
/// lands between a call and its result. Without this, every later run in the
/// conversation would fail. Images go in a user message after the results,
/// because a tool message may only hold text.
pub(super) fn normalize_tool_messages(messages: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut results: HashMap<String, VecDeque<ChatMessage>> = HashMap::new();
    let mut others = Vec::with_capacity(messages.len());
    for message in messages {
        match (&message.role[..], &message.tool_call_id) {
            ("tool", Some(id)) => results.entry(id.clone()).or_default().push_back(message),
            _ => others.push(message),
        }
    }
    let mut ordered = Vec::with_capacity(others.len());
    for message in others {
        let calls = message.tool_calls.clone();
        ordered.push(message);
        let mut images = Vec::new();
        for call in calls.iter().flatten() {
            let mut result = results
                .get_mut(&call.id)
                .and_then(VecDeque::pop_front)
                .unwrap_or_else(|| ChatMessage {
                    role: "tool".into(),
                    content: Value::String(UNANSWERED_TOOL_CALL_RESULT.into()),
                    tool_call_id: Some(call.id.clone()),
                    tool_calls: None,
                    provider_items: Vec::new(),
                });
            if let Value::Array(parts) = &mut result.content {
                let (image_parts, text_parts) = std::mem::take(parts)
                    .into_iter()
                    .partition(|part| part.get("image_url").is_some());
                *parts = text_parts;
                images.extend::<Vec<Value>>(image_parts);
            }
            ordered.push(result);
        }
        if !images.is_empty() {
            ordered.push(ChatMessage {
                role: "user".into(),
                content: Value::Array(images),
                tool_call_id: None,
                tool_calls: None,
                provider_items: Vec::new(),
            });
        }
    }
    ordered
}

pub(super) async fn request_message(
    repository: &AttricatRepository,
    object_store: &Arc<dyn ObjectStore>,
    document_cache: &mut documents::DocumentCache,
    message: crate::repository::ConversationMessage,
    inline_images: bool,
) -> ChatMessage {
    if message.role == "assistant"
        && let Some(proposal) = message.content.get("draft_proposal")
    {
        return ChatMessage {
            role: message.role,
            content: Value::String(format!("Draft-only proposal (not saved): {proposal}")),
            tool_call_id: None,
            tool_calls: None,
            provider_items: Vec::new(),
        };
    }
    if message.role == "assistant"
        && let Some(tool_calls) = message.content.get("tool_calls")
        && let Ok(tool_calls) = serde_json::from_value::<Vec<ToolCall>>(tool_calls.clone())
    {
        return ChatMessage {
            role: message.role,
            content: Value::Null,
            tool_call_id: None,
            tool_calls: Some(tool_calls),
            provider_items: message.provider_items,
        };
    }
    if message.role == "tool"
        && let Some(tool_call_id) = message.content.get("tool_call_id").and_then(Value::as_str)
    {
        let content = message
            .content
            .get("result")
            .cloned()
            .unwrap_or(Value::Null);
        let mut parts = vec![json!({"type":"text","text":content.to_string()})];
        let tool_name = message.content.get("name").and_then(Value::as_str);
        for attachment in message.attachments {
            if attachment.mime_type.starts_with("image/") {
                if !inline_images {
                    parts.push(json!({"type":"text","text":OMITTED_IMAGE_NOTE}));
                    continue;
                }
                let file = match repository.file_object(attachment.id, Some("display")).await {
                    Ok(file) => file,
                    Err(_) => match repository.file_object(attachment.id, None).await {
                        Ok(file) => file,
                        Err(_) => continue,
                    },
                };
                if file.byte_size > MAX_INLINE_TOOL_IMAGE_BYTES {
                    continue;
                }
                if let Ok(object) = object_store.get(&file.object_key).await
                    && object.bytes.len() as i64 <= MAX_INLINE_TOOL_IMAGE_BYTES
                {
                    let data_url = format!(
                        "data:{};base64,{}",
                        file.mime_type,
                        STANDARD.encode(object.bytes),
                    );
                    parts.push(json!({"type":"image_url","image_url":{"url":data_url}}));
                }
            } else if tool_name == Some("read_file") {
                let Ok(file) = repository.file_object(attachment.id, None).await else {
                    continue;
                };
                let request = ReadFileRequest::from_result(&content);
                if let Some(text) = read_file_contents(
                    repository,
                    object_store,
                    document_cache,
                    attachment.id,
                    &file,
                    &request,
                )
                .await
                {
                    parts.push(json!({"type":"text","text":text}));
                }
            }
        }
        return ChatMessage {
            role: message.role,
            content: Value::Array(parts),
            tool_call_id: Some(tool_call_id.to_owned()),
            tool_calls: None,
            provider_items: Vec::new(),
        };
    }
    if message.attachments.is_empty() {
        return ChatMessage {
            role: message.role,
            content: message.content,
            tool_call_id: None,
            tool_calls: None,
            provider_items: Vec::new(),
        };
    }
    let mut parts = vec![json!({
        "type": "text",
        "text": message.content.as_str().unwrap_or_default(),
    })];
    for attachment in message.attachments {
        let note = format!(
            "Attached file: {} ({}) with file_id: {}",
            attachment.filename, attachment.mime_type, attachment.id
        );
        let Ok(file) = repository.file_object(attachment.id, None).await else {
            parts.push(json!({"type":"text","text":note}));
            continue;
        };
        if is_text_extraction_mime(&attachment.mime_type) {
            let text = match document_cache
                .load(repository, object_store.as_ref(), attachment.id, &file)
                .await
            {
                Ok(document) => {
                    let text = documents::render(&document.sections);
                    if text.chars().count() <= MAX_INLINE_DOCUMENT_CHARS {
                        format!("{note}\nContents of {}:\n{text}", attachment.filename)
                    } else {
                        format!(
                            "{note}\nThe document is too long to include here. Its sections: {}. Call read_file with this file_id, and a section or offset, to read it.",
                            documents::outline(&document)
                        )
                    }
                }
                Err(error) => format!("{note}\n{error}."),
            };
            parts.push(json!({"type":"text","text":text}));
        } else if inline_images
            && attachment.mime_type.starts_with("image/")
            && file.byte_size <= MAX_INLINE_ATTACHMENT_BYTES
        {
            match object_store.get(&file.object_key).await {
                Ok(object) if object.bytes.len() as i64 <= MAX_INLINE_ATTACHMENT_BYTES => {
                    let data_url = format!(
                        "data:{};base64,{}",
                        attachment.mime_type,
                        STANDARD.encode(object.bytes),
                    );
                    parts.push(json!({"type":"text","text":note}));
                    parts.push(json!({"type":"image_url","image_url":{"url":data_url}}));
                }
                _ => parts.push(json!({"type":"text","text":format!("{note} could not be read.")})),
            }
        } else {
            parts.push(json!({"type":"text","text":note}));
        }
    }
    ChatMessage {
        role: message.role,
        content: Value::Array(parts),
        tool_call_id: None,
        tool_calls: None,
        provider_items: Vec::new(),
    }
}

/// The part of a file a `read_file` call asked for, as its result records it.
struct ReadFileRequest {
    section: Option<String>,
    offset: usize,
    limit: usize,
}

impl ReadFileRequest {
    fn from_result(result: &Value) -> Self {
        let number = |key| {
            result
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        };
        Self {
            section: result
                .get("section")
                .and_then(Value::as_str)
                .map(str::to_owned),
            offset: number("offset").unwrap_or_default(),
            limit: number("limit")
                .unwrap_or(agent_tools::DEFAULT_READ_FILE_CHARS)
                .min(agent_tools::MAX_READ_FILE_CHARS),
        }
    }
}

/// The requested window of a text or document file, headed by where it sits
/// in the whole so the model can ask for the next part.
async fn read_file_contents(
    repository: &AttricatRepository,
    object_store: &Arc<dyn ObjectStore>,
    document_cache: &mut documents::DocumentCache,
    file_id: Uuid,
    file: &FileObject,
    request: &ReadFileRequest,
) -> Option<String> {
    let name = &file.display_filename;
    let text = if is_text_extraction_mime(&file.mime_type) {
        let document = match document_cache
            .load(repository, object_store.as_ref(), file_id, file)
            .await
        {
            Ok(document) => document,
            Err(error) => return Some(format!("{name}: {error}.")),
        };
        match &request.section {
            Some(selector) => match documents::select(&document, selector) {
                Ok(sections) => documents::render(sections),
                Err(message) => return Some(format!("{name}: {message}.")),
            },
            None => documents::render(&document.sections),
        }
    } else {
        if file.byte_size > MAX_READ_TEXT_FILE_BYTES {
            return Some(format!("{name} is too large to read."));
        }
        let object = object_store.get(&file.object_key).await.ok()?;
        String::from_utf8(object.bytes.to_vec()).ok()?
    };
    let window = documents::window(
        &text,
        request.offset,
        request.limit,
        MAX_INLINE_TOOL_TEXT_BYTES as usize,
    );
    let scope = request
        .section
        .as_ref()
        .map(|section| format!(", section {section}"))
        .unwrap_or_default();
    let more = if window.end < window.total {
        // An offset counts within the selected section, so the next call
        // must name it again.
        let section = request
            .section
            .as_ref()
            .map(|section| format!("section {section} and "))
            .unwrap_or_default();
        format!(
            "; call read_file with {section}offset {} for more",
            window.end
        )
    } else {
        String::new()
    };
    Some(format!(
        "Contents of {name}{scope} (characters {}-{} of {}{more}):\n{}",
        request.offset.min(window.total),
        window.end,
        window.total,
        window.text
    ))
}

//! What every streamed provider reply shares: splitting server-sent events,
//! and assembling the reply within the limits on what is kept.
//!
//! Only the payload is bounded, never the raw stream. Providers send about
//! one event per output token, each repeating hundreds of bytes of envelope,
//! so a byte limit on the stream would cap replies far below the payload
//! limits. Memory stays bounded by the event being read and the reply being
//! assembled; the request timeout bounds how long a stream may run.

use super::{
    AssistantMessage, ProviderError, ResponseLimit, TokenUsage, ToolCall, ToolFunctionCall,
};
use crate::agents::{MAX_ASSISTANT_CONTENT_BYTES, MAX_TOOL_CALL_ARGUMENT_BYTES, MAX_TOOL_CALLS};

/// Splits a server-sent event stream into the `data` of each event.
pub(super) struct SseReader {
    buffer: Vec<u8>,
    /// The most one event, or the part of one still arriving, may take.
    max_event_bytes: usize,
}

impl SseReader {
    pub(super) fn new(max_event_bytes: usize) -> Self {
        Self {
            buffer: Vec::new(),
            max_event_bytes,
        }
    }

    /// Adds a network chunk and returns the data of every event it completes,
    /// skipping events without data.
    pub(super) fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>, ProviderError> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        let mut start = 0;
        while let Some((end, separator_length)) = sse_frame_end(&self.buffer[start..]) {
            if end > self.max_event_bytes {
                return Err(ProviderError::TooLarge(ResponseLimit::StreamEvent));
            }
            // Network chunks may split a UTF-8 code point. Decode only after
            // the ASCII event delimiter has arrived.
            let frame = std::str::from_utf8(&self.buffer[start..start + end])
                .map_err(|_| ProviderError::Malformed)?;
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("\n");
            if !data.is_empty() {
                events.push(data);
            }
            start += end + separator_length;
        }
        self.buffer.drain(..start);
        if self.buffer.len() > self.max_event_bytes {
            return Err(ProviderError::TooLarge(ResponseLimit::StreamEvent));
        }
        Ok(events)
    }
}

/// Where the first server-sent event frame in `buffer` ends, and the length
/// of the blank-line delimiter that ends it.
fn sse_frame_end(buffer: &[u8]) -> Option<(usize, usize)> {
    (0..buffer.len()).find_map(|index| {
        let rest = &buffer[index..];
        [&b"\n\n"[..], b"\r\n\r\n"]
            .into_iter()
            .find(|delimiter| rest.starts_with(delimiter))
            .map(|delimiter| (index, delimiter.len()))
    })
}

/// A streamed reply as it arrives: its text, and its tool calls by position.
#[derive(Default)]
pub(super) struct ReplyBuilder {
    content: String,
    calls: Vec<PartialToolCall>,
    /// The tokens the provider reported, once it did.
    pub(super) usage: Option<TokenUsage>,
}

impl ReplyBuilder {
    pub(super) fn push_text(&mut self, text: &str) -> Result<(), ProviderError> {
        if self
            .content
            .len()
            .checked_add(text.len())
            .is_none_or(|bytes| bytes > MAX_ASSISTANT_CONTENT_BYTES)
        {
            return Err(ProviderError::TooLarge(ResponseLimit::AssistantContent));
        }
        self.content.push_str(text);
        Ok(())
    }

    /// The tool call at `index`, created with any before it.
    pub(super) fn call(&mut self, index: usize) -> Result<&mut PartialToolCall, ProviderError> {
        if index >= MAX_TOOL_CALLS {
            return Err(ProviderError::TooLarge(ResponseLimit::ToolCalls));
        }
        if self.calls.len() <= index {
            self.calls.resize_with(index + 1, PartialToolCall::default);
        }
        Ok(&mut self.calls[index])
    }

    /// The reply, once every tool call has an ID and a name.
    pub(super) fn finish(self) -> Result<AssistantMessage, ProviderError> {
        Ok(AssistantMessage {
            content: (!self.content.is_empty()).then_some(self.content),
            tool_calls: finish_calls(self.calls)?,
            provider_items: Vec::new(),
            usage: self.usage,
        })
    }
}

#[derive(Default)]
pub(super) struct PartialToolCall {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) name: String,
    pub(super) arguments: String,
}

impl PartialToolCall {
    pub(super) fn push_arguments(&mut self, arguments: &str) -> Result<(), ProviderError> {
        if self
            .arguments
            .len()
            .checked_add(arguments.len())
            .is_none_or(|bytes| bytes > MAX_TOOL_CALL_ARGUMENT_BYTES)
        {
            return Err(ProviderError::TooLarge(ResponseLimit::ToolCallArguments));
        }
        self.arguments.push_str(arguments);
        Ok(())
    }

    /// Replaces the arguments with their final value.
    pub(super) fn set_arguments(&mut self, arguments: &str) -> Result<(), ProviderError> {
        if arguments.len() > MAX_TOOL_CALL_ARGUMENT_BYTES {
            return Err(ProviderError::TooLarge(ResponseLimit::ToolCallArguments));
        }
        arguments.clone_into(&mut self.arguments);
        Ok(())
    }
}

pub(super) fn finish_calls(calls: Vec<PartialToolCall>) -> Result<Vec<ToolCall>, ProviderError> {
    calls
        .into_iter()
        .map(|call| {
            if call.id.is_empty() || call.name.is_empty() {
                Err(ProviderError::Malformed)
            } else {
                Ok(ToolCall {
                    id: call.id,
                    kind: if call.kind.is_empty() {
                        "function".into()
                    } else {
                        call.kind
                    },
                    function: ToolFunctionCall {
                        name: call.name,
                        arguments: call.arguments,
                    },
                })
            }
        })
        .collect()
}

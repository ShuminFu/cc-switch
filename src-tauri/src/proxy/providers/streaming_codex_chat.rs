//! OpenAI Chat Completions SSE → OpenAI Responses SSE conversion.
//!
//! REF-04: the Chat chunks are decoded into bridge IR [`StreamEvent`]s here
//! (Codex reading: any reasoning field or a leading `<think>` block is
//! reasoning, and every tool call carries the reasoning it was made with);
//! `bridge::openai_responses_stream::StreamEncoder` renders them.

use super::bridge::ir::{OutputItemIds, StreamBlock, StreamEvent, ToolCallExt};
use super::bridge::openai_responses_stream::{StreamEncoder, StreamOptions};
use super::bridge_common::openai_finish_reason_to_stop_reason;
use super::codex_chat_common::{
    extract_reasoning_field_text, split_leading_think_block, strip_leading_think_open_tag,
};
use super::transform_codex_chat::{chat_usage_to_responses_usage, CodexToolContext};
use crate::proxy::json_canonical::canonicalize_tool_arguments_str;
use crate::proxy::sse::{strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::Value;
use std::collections::BTreeMap;

/// A text or reasoning block: its IR index once opened, its text so far.
#[derive(Debug, Default)]
struct SimpleBlock {
    index: Option<u32>,
    text: String,
    done: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum InlineThinkMode {
    #[default]
    Detecting,
    Reasoning,
    Text,
}

/// Leading `<think>…</think>` detection on the content stream.
#[derive(Debug, Default)]
struct InlineThinkState {
    mode: InlineThinkMode,
    buffer: String,
}

#[derive(Debug, Default)]
struct ToolCallState {
    index: Option<u32>,
    call_id: String,
    name: String,
    arguments: String,
    reasoning_content: String,
    done: bool,
}

/// Decodes Chat Completions chunks into stream IR events.
#[derive(Debug, Default)]
struct ChatStreamDecoder {
    completed: bool,
    next_index: u32,
    text: SimpleBlock,
    reasoning: SimpleBlock,
    inline_think: InlineThinkState,
    /// By Chat `tool_calls[].index`.
    tools: BTreeMap<usize, ToolCallState>,
    next_tool_index_to_add: usize,
    /// Some block was closed (and so is part of the output).
    closed_any: bool,
    finish_reason: Option<String>,
}

impl ChatStreamDecoder {
    fn open(&mut self, block: StreamBlock, out: &mut Vec<StreamEvent>) -> u32 {
        let index = self.next_index;
        self.next_index += 1;
        out.push(StreamEvent::BlockStart { index, block });
        index
    }

    fn handle_chat_chunk(&mut self, chunk: &Value) -> Vec<StreamEvent> {
        let mut out = vec![StreamEvent::MessageUpdate {
            id: chunk.get("id").and_then(|v| v.as_str()).map(str::to_string),
            model: chunk
                .get("model")
                .and_then(|v| v.as_str())
                .filter(|model| !model.is_empty())
                .map(str::to_string),
            created_at: chunk.get("created").and_then(|v| v.as_u64()),
            usage: None,
        }];
        out.push(start());

        if let Some(usage) = chunk.get("usage").filter(|v| !v.is_null()) {
            out.push(StreamEvent::MessageUpdate {
                id: None,
                model: None,
                created_at: None,
                usage: Some(chat_usage_to_responses_usage(Some(usage))),
            });
        }

        let Some(choice) = chunk
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|choices| choices.first())
        else {
            return out;
        };

        if let Some(delta) = choice.get("delta") {
            if let Some(reasoning) = extract_reasoning_field_text(delta) {
                self.push_reasoning_delta(&reasoning, &mut out);
                self.append_reasoning_to_active_tools(&reasoning);
            }

            if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
                if !content.is_empty() {
                    self.push_content_delta(content, &mut out);
                }
            }

            if let Some(tool_calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                self.flush_inline_think_at_boundary(&mut out);
                let reasoning_for_tool_call = self.current_reasoning_text();
                self.finalize_reasoning(&mut out);
                for tool_call in tool_calls {
                    self.push_tool_call_delta(
                        tool_call,
                        reasoning_for_tool_call.as_deref(),
                        &mut out,
                    );
                }
            }
        }

        if let Some(finish_reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            self.finish_reason = Some(finish_reason.to_string());
        }

        out
    }

    fn push_content_delta(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        match self.inline_think.mode {
            InlineThinkMode::Text => {
                self.finalize_reasoning(out);
                self.push_text_delta(delta, out);
            }
            InlineThinkMode::Detecting => {
                self.inline_think.buffer.push_str(delta);
                match leading_think_prefix_decision(&self.inline_think.buffer) {
                    ThinkPrefixDecision::NeedMore => {}
                    ThinkPrefixDecision::Reasoning => {
                        self.inline_think.mode = InlineThinkMode::Reasoning;
                        self.drain_complete_inline_think(out);
                    }
                    ThinkPrefixDecision::Text => {
                        self.inline_think.mode = InlineThinkMode::Text;
                        let text = std::mem::take(&mut self.inline_think.buffer);
                        self.finalize_reasoning(out);
                        self.push_text_delta(&text, out);
                    }
                }
            }
            InlineThinkMode::Reasoning => {
                self.inline_think.buffer.push_str(delta);
                self.drain_complete_inline_think(out);
            }
        }
    }

    fn drain_complete_inline_think(&mut self, out: &mut Vec<StreamEvent>) {
        let Some((reasoning, answer)) = split_leading_think_block(&self.inline_think.buffer) else {
            return;
        };
        self.inline_think.mode = InlineThinkMode::Text;
        self.inline_think.buffer.clear();
        self.emit_think_split(&reasoning, &answer, out);
    }

    fn emit_think_split(&mut self, reasoning: &str, answer: &str, out: &mut Vec<StreamEvent>) {
        if !reasoning.is_empty() {
            self.push_reasoning_delta(reasoning, out);
            self.finalize_reasoning(out);
        }
        if !answer.is_empty() {
            self.push_text_delta(answer, out);
        }
    }

    /// Resolve buffered `<think>` detection before a tool call or the end.
    fn flush_inline_think_at_boundary(&mut self, out: &mut Vec<StreamEvent>) {
        match self.inline_think.mode {
            InlineThinkMode::Text => {}
            InlineThinkMode::Detecting => {
                self.inline_think.mode = InlineThinkMode::Text;
                let text = std::mem::take(&mut self.inline_think.buffer);
                if !text.is_empty() {
                    self.finalize_reasoning(out);
                    self.push_text_delta(&text, out);
                }
            }
            InlineThinkMode::Reasoning => {
                let buffered = std::mem::take(&mut self.inline_think.buffer);
                self.inline_think.mode = InlineThinkMode::Text;
                if let Some((reasoning, answer)) = split_leading_think_block(&buffered) {
                    self.emit_think_split(&reasoning, &answer, out);
                    return;
                }
                // An unclosed think block: all of it is reasoning.
                let reasoning = strip_leading_think_open_tag(&buffered).unwrap_or(buffered);
                if !reasoning.is_empty() {
                    self.push_reasoning_delta(&reasoning, out);
                    self.finalize_reasoning(out);
                }
            }
        }
    }

    fn push_reasoning_delta(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        let index = match self.reasoning.index {
            Some(index) => index,
            None => {
                let index = self.open(StreamBlock::Thinking { source: None }, out);
                self.reasoning.index = Some(index);
                index
            }
        };
        self.reasoning.text.push_str(delta);
        out.push(StreamEvent::ThinkingDelta {
            index,
            thinking: delta.to_string(),
        });
    }

    fn push_text_delta(&mut self, delta: &str, out: &mut Vec<StreamEvent>) {
        let index = match self.text.index {
            Some(index) => index,
            None => {
                let index = self.open(StreamBlock::Text, out);
                self.text.index = Some(index);
                index
            }
        };
        self.text.text.push_str(delta);
        out.push(StreamEvent::TextDelta {
            index,
            text: delta.to_string(),
        });
    }

    fn current_reasoning_text(&self) -> Option<String> {
        let reasoning = self.reasoning.text.trim();
        (!reasoning.is_empty()).then(|| reasoning.to_string())
    }

    fn push_tool_call_delta(
        &mut self,
        tool_call: &Value,
        reasoning: Option<&str>,
        out: &mut Vec<StreamEvent>,
    ) {
        let chat_index = tool_call.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let function = tool_call.get("function").unwrap_or(&Value::Null);
        let args_delta = function
            .get("arguments")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let state = self.tools.entry(chat_index).or_default();
        if let Some(id) = tool_call
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|id| !id.is_empty())
        {
            state.call_id = id.to_string();
        }
        if let Some(name) = function
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|name| !name.is_empty())
        {
            state.name = name.to_string();
        }
        state.arguments.push_str(args_delta);
        if state.reasoning_content.is_empty() {
            if let Some(reasoning) = reasoning.map(str::trim).filter(|value| !value.is_empty()) {
                state.reasoning_content = reasoning.to_string();
            }
        }
        if let (false, Some(index)) = (args_delta.is_empty(), state.index) {
            out.push(StreamEvent::InputJsonDelta {
                index,
                partial_json: args_delta.to_string(),
            });
        }

        self.flush_ready_tool_calls(out);
    }

    /// Open tool calls in Chat index order once their id and name are known,
    /// so late identity fragments cannot reorder calls.
    fn flush_ready_tool_calls(&mut self, out: &mut Vec<StreamEvent>) {
        loop {
            let key = self.next_tool_index_to_add;
            let Some(state) = self.tools.get(&key) else {
                break;
            };
            if state.index.is_some() || state.done {
                self.next_tool_index_to_add += 1;
                continue;
            }
            if state.call_id.is_empty() || state.name.is_empty() {
                break;
            }
            self.open_tool_call(key, out);
            let Some(state) = self.tools.get(&key) else {
                break;
            };
            if let (false, Some(index)) = (state.arguments.is_empty(), state.index) {
                out.push(StreamEvent::InputJsonDelta {
                    index,
                    partial_json: state.arguments.clone(),
                });
            }
            self.next_tool_index_to_add += 1;
        }
    }

    fn open_tool_call(&mut self, key: usize, out: &mut Vec<StreamEvent>) {
        let index = self.next_index;
        let Some(state) = self.tools.get_mut(&key) else {
            return;
        };
        self.next_index += 1;
        state.index = Some(index);
        out.push(StreamEvent::BlockStart {
            index,
            block: StreamBlock::ToolUse {
                id: state.call_id.clone(),
                name: state.name.clone(),
                empty_input: false,
                call: ToolCallExt {
                    reasoning: Some(state.reasoning_content.clone()),
                    ..ToolCallExt::default()
                },
            },
        });
    }

    fn append_reasoning_to_active_tools(&mut self, delta: &str) {
        if delta.trim().is_empty() {
            return;
        }
        for state in self.tools.values_mut().filter(|state| !state.done) {
            if state.reasoning_content.is_empty() {
                state.reasoning_content = delta.trim_start().to_string();
            } else {
                state.reasoning_content.push_str(delta);
            }
        }
    }

    fn has_substantive_output(&self) -> bool {
        !self.text.text.trim().is_empty()
            || !self.reasoning.text.trim().is_empty()
            || !self.inline_think.buffer.trim().is_empty()
            || self.closed_any
            || self.tools.values().any(|state| {
                state.index.is_some()
                    || !state.call_id.trim().is_empty()
                    || !state.name.trim().is_empty()
                    || !state.arguments.trim().is_empty()
                    || !state.reasoning_content.trim().is_empty()
            })
    }

    fn finalize(&mut self) -> Vec<StreamEvent> {
        if self.completed {
            return Vec::new();
        }
        let mut out = vec![start()];
        self.flush_inline_think_at_boundary(&mut out);
        self.finalize_reasoning(&mut out);
        self.finalize_text(&mut out);
        self.finalize_tools(&mut out);
        out.push(StreamEvent::MessageDelta {
            stop_reason: self
                .finish_reason
                .as_deref()
                .map(|reason| openai_finish_reason_to_stop_reason(reason, "Codex/Chat")),
            usage: Value::Null,
        });
        out.push(StreamEvent::MessageStop);
        self.completed = true;
        out
    }

    fn finalize_reasoning(&mut self, out: &mut Vec<StreamEvent>) {
        close_simple(&mut self.reasoning, &mut self.closed_any, out);
    }

    fn finalize_text(&mut self, out: &mut Vec<StreamEvent>) {
        close_simple(&mut self.text, &mut self.closed_any, out);
    }

    fn finalize_tools(&mut self, out: &mut Vec<StreamEvent>) {
        let keys: Vec<usize> = self.tools.keys().copied().collect();
        for key in keys {
            let Some(state) = self.tools.get_mut(&key).filter(|state| !state.done) else {
                continue;
            };
            // Some models stream tool-call deltas without a function name.
            if state.name.is_empty() {
                state.done = true;
                log::warn!("[Codex] Skipping streaming tool call with missing name");
                continue;
            }
            if state.index.is_none() {
                if state.call_id.is_empty() {
                    state.call_id = format!("call_{key}");
                }
                self.open_tool_call(key, out);
            }
            let Some(state) = self.tools.get_mut(&key) else {
                continue;
            };
            let index = state.index.unwrap_or_default();
            state.done = true;
            self.closed_any = true;
            out.push(StreamEvent::ToolCallDone {
                index,
                arguments: canonicalize_tool_arguments_str(&state.arguments),
                reasoning: Some(state.reasoning_content.clone()),
                incomplete: false,
            });
            out.push(StreamEvent::BlockStop { index });
        }
    }

    fn failed(&mut self, message: String, error_type: Option<String>) -> StreamEvent {
        self.completed = true;
        StreamEvent::Error {
            error_type: error_type.unwrap_or_default(),
            message,
        }
    }
}

/// "Start the response if it has not started" (the Responses encoder starts
/// once and ignores the empty fields).
fn start() -> StreamEvent {
    StreamEvent::MessageStart {
        id: String::new(),
        model: String::new(),
        usage: Value::Null,
    }
}

fn close_simple(block: &mut SimpleBlock, closed_any: &mut bool, out: &mut Vec<StreamEvent>) {
    if let (Some(index), false) = (block.index, block.done) {
        block.done = true;
        *closed_any = true;
        out.push(StreamEvent::BlockStop { index });
    }
}

enum ThinkPrefixDecision {
    NeedMore,
    Reasoning,
    Text,
}

fn leading_think_prefix_decision(buffer: &str) -> ThinkPrefixDecision {
    let trimmed = buffer.trim_start();
    if trimmed.is_empty() {
        return ThinkPrefixDecision::NeedMore;
    }
    if trimmed.starts_with("<think>") {
        return ThinkPrefixDecision::Reasoning;
    }
    if "<think>".starts_with(trimmed) {
        return ThinkPrefixDecision::NeedMore;
    }
    ThinkPrefixDecision::Text
}

/// Create a stream that converts Chat Completions SSE chunks into Responses SSE events.
#[allow(dead_code)]
pub fn create_responses_sse_stream_from_chat<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    create_responses_sse_stream_from_chat_with_context(stream, CodexToolContext::default())
}

/// Create a stream that converts Chat Completions SSE chunks into Responses SSE
/// events while restoring Codex tool namespace/custom/tool_search metadata.
pub fn create_responses_sse_stream_from_chat_with_context<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
    tool_context: CodexToolContext,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut decoder = ChatStreamDecoder::default();
        let mut encoder = StreamEncoder::new(
            StreamOptions {
                item_ids: OutputItemIds::PerResponse,
                custom_input_delta: true,
            },
            tool_context,
        );
        let mut stream_failed = false;

        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

                    while let Some(block) = take_sse_block(&mut buffer) {
                        if block.trim().is_empty() {
                            continue;
                        }

                        let mut event_name: Option<String> = None;
                        let mut data_parts: Vec<String> = Vec::new();
                        for line in block.lines() {
                            if let Some(event) = strip_sse_field(line, "event") {
                                event_name = Some(event.trim().to_string());
                            }
                            if let Some(data) = strip_sse_field(line, "data") {
                                data_parts.push(data.to_string());
                            }
                        }

                        if data_parts.is_empty() {
                            continue;
                        }

                        let data = data_parts.join("\n");
                        let events = if data.trim() == "[DONE]" {
                            decoder.finalize()
                        } else {
                            let Ok(chunk) = serde_json::from_str::<Value>(&data) else {
                                continue;
                            };
                            if event_name.as_deref() == Some("error") || chunk.get("error").is_some() {
                                let (message, error_type) = extract_chat_sse_error(&chunk);
                                for bytes in encoder.encode(&decoder.failed(message, error_type)) {
                                    yield Ok(bytes);
                                }
                                stream_failed = true;
                                break;
                            }
                            decoder.handle_chat_chunk(&chunk)
                        };
                        for event in &events {
                            for bytes in encoder.encode(event) {
                                yield Ok(bytes);
                            }
                        }
                    }

                    if stream_failed {
                        break;
                    }
                }
                Err(e) => {
                    let failed = decoder.failed(
                        format!("Stream error: {e}"),
                        Some("stream_error".to_string()),
                    );
                    for bytes in encoder.encode(&failed) {
                        yield Ok(bytes);
                    }
                    stream_failed = true;
                    break;
                }
            }
        }

        if !stream_failed {
            let events = if decoder.completed || decoder.finish_reason.is_some() {
                decoder.finalize()
            } else if decoder.has_substantive_output() {
                // Ended without finish_reason after producing output:
                // report it as incomplete rather than as a normal completion.
                decoder.finish_reason = Some("length".to_string());
                decoder.finalize()
            } else {
                vec![decoder.failed(
                    "Upstream Chat Completions stream ended before sending finish_reason"
                        .to_string(),
                    Some("stream_truncated".to_string()),
                )]
            };
            for event in &events {
                for bytes in encoder.encode(event) {
                    yield Ok(bytes);
                }
            }
        }
    }
}

fn extract_chat_sse_error(value: &Value) -> (String, Option<String>) {
    let error = value.get("error").unwrap_or(value);
    let message = error
        .as_str()
        .map(ToString::to_string)
        .or_else(|| {
            error
                .get("message")
                .or_else(|| error.get("detail"))
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| error.to_string());
    let error_type = error
        .get("type")
        .or_else(|| error.get("code"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    (message, error_type)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{stream, StreamExt};
    use serde_json::json;

    async fn collect(chunks: Vec<&str>) -> String {
        collect_with_context(chunks, CodexToolContext::default()).await
    }

    async fn collect_with_context(chunks: Vec<&str>, tool_context: CodexToolContext) -> String {
        let chunks: Vec<Result<Bytes, std::io::Error>> = chunks
            .into_iter()
            .map(|chunk| Ok(Bytes::copy_from_slice(chunk.as_bytes())))
            .collect();
        let upstream = stream::iter(chunks);
        let converted = create_responses_sse_stream_from_chat_with_context(upstream, tool_context);
        let bytes: Vec<Bytes> = converted.map(|item| item.unwrap()).collect().await;
        String::from_utf8(bytes.concat()).unwrap()
    }

    fn parse_sse_events(output: &str) -> Vec<Value> {
        output
            .split("\n\n")
            .filter_map(|block| {
                let data = block.lines().find_map(|line| line.strip_prefix("data: "))?;
                serde_json::from_str(data).ok()
            })
            .collect()
    }

    #[tokio::test]
    async fn converts_text_chat_sse_to_responses_sse() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_1\",\"created\":123,\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"created\":123,\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.created"));
        assert!(output.contains("event: response.output_text.delta"));
        assert!(output.contains("\"text\":\"Hello\""));
        assert!(output.contains("event: response.completed"));
        assert!(output.contains("\"input_tokens\":4"));
    }

    #[tokio::test]
    async fn converts_reasoning_content_chat_sse_to_responses_reasoning_events() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need context. \"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"reasoning\":\"Now answer. \"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_reason\",\"created\":123,\"model\":\"deepseek-reasoner\",\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":6,\"total_tokens\":10,\"completion_tokens_details\":{\"reasoning_tokens\":3}}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.reasoning_summary_part.added"));
        assert!(output.contains("event: response.reasoning_summary_text.delta"));
        assert!(output.contains("event: response.reasoning_summary_text.done"));
        assert!(output.contains("Need context. Now answer. "));
        assert!(output.contains("\"type\":\"reasoning\""));
        assert!(output.contains("\"text\":\"Done\""));
        assert!(output.contains("\"reasoning_tokens\":3"));

        let reasoning_pos = output.find("\"type\":\"reasoning\"").unwrap();
        let message_pos = output.find("\"type\":\"message\"").unwrap();
        assert!(reasoning_pos < message_pos);
    }

    #[tokio::test]
    async fn converts_inline_think_chat_sse_to_reasoning_without_leaking_tags() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"<think>\\nNeed\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[{\"delta\":{\"content\":\" context.</think>\\n\\npong\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"id\":\"chatcmpl_minimax\",\"created\":123,\"model\":\"MiniMax-M2.7\",\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":6,\"total_tokens\":10,\"completion_tokens_details\":{\"reasoning_tokens\":3}}}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.reasoning_summary_text.delta"));
        assert!(output.contains("Need context."));
        assert!(output.contains("\"text\":\"pong\""));
        assert!(output.contains("\"reasoning_tokens\":3"));
        assert!(!output.contains("<think>"));
        assert!(!output.contains("</think>"));
        assert!(output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn converts_tool_call_chat_sse_to_responses_sse() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"city\\\":\\\"Tokyo\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.function_call_arguments.delta"));
        assert!(output.contains("event: response.function_call_arguments.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"call_id\":\"call_1\""));
    }

    #[tokio::test]
    async fn preserves_tool_identity_across_empty_continuation_deltas() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_dashscope\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_dashscope\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_dashscope\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"\",\"type\":\"function\",\"function\":{\"name\":\"\",\"arguments\":\"\\\"cmd\\\":\\\"date\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let added = events
            .iter()
            .filter(|event| event["type"] == "response.output_item.added")
            .collect::<Vec<_>>();
        let done = events
            .iter()
            .find(|event| event["type"] == "response.output_item.done")
            .unwrap();
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();

        assert_eq!(added.len(), 1);
        for item in [&done["item"], &completed["response"]["output"][0]] {
            assert_eq!(item["type"], "function_call");
            assert_eq!(item["name"], "exec_command");
            assert_eq!(item["call_id"], "call_dashscope");
            assert_eq!(item["arguments"], r#"{"cmd":"date"}"#);
        }
        assert!(!output.contains(r#""name":"""#));
        assert!(!output.contains(r#""call_id":"""#));
    }

    #[tokio::test]
    async fn preserves_parallel_tool_order_when_earlier_name_arrives_late() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_first\",\"type\":\"function\",\"function\":{\"name\":\"\",\"arguments\":\"{\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_second\",\"type\":\"function\",\"function\":{\"name\":\"second_tool\",\"arguments\":\"{\\\"value\\\":2}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"first_tool\",\"arguments\":\"\\\"value\\\":1}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let added = events
            .iter()
            .filter(|event| event["type"] == "response.output_item.added")
            .collect::<Vec<_>>();
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(added.len(), 2);
        assert_eq!(added[0]["output_index"], 0);
        assert_eq!(added[0]["item"]["name"], "first_tool");
        assert_eq!(added[1]["output_index"], 1);
        assert_eq!(added[1]["item"]["name"], "second_tool");
        assert_eq!(items[0]["name"], "first_tool");
        assert_eq!(items[0]["call_id"], "call_first");
        assert_eq!(items[0]["arguments"], r#"{"value":1}"#);
        assert_eq!(items[1]["name"], "second_tool");
        assert_eq!(items[1]["call_id"], "call_second");
        assert_eq!(items[1]["arguments"], r#"{"value":2}"#);
    }

    #[tokio::test]
    async fn finalization_keeps_valid_call_after_unnamed_earlier_call() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_parallel_missing\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_missing\",\"type\":\"function\",\"function\":{\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_parallel_missing\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_valid\",\"type\":\"function\",\"function\":{\"name\":\"exec_command\",\"arguments\":\"{\\\"cmd\\\":\\\"date\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "exec_command");
        assert_eq!(items[0]["call_id"], "call_valid");
        assert_eq!(items[0]["arguments"], r#"{"cmd":"date"}"#);
        assert!(!output.contains("call_missing"));
    }

    #[tokio::test]
    async fn finalization_keeps_non_contiguous_tool_index() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_sparse\",\"model\":\"deepseek-v4-pro\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":2,\"id\":\"call_sparse\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;
        let events = parse_sse_events(&output);
        let completed = events
            .iter()
            .find(|event| event["type"] == "response.completed")
            .unwrap();
        let items = completed["response"]["output"].as_array().unwrap();

        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "read_file");
        assert_eq!(items[0]["call_id"], "call_sparse");
        assert_eq!(items[0]["arguments"], r#"{"path":"README.md"}"#);
    }

    #[tokio::test]
    async fn restores_custom_tool_input_stream_events() {
        let request = json!({
            "model": "gpt-5.4",
            "tools": [{ "type": "custom", "name": "exec" }]
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_custom\",\"type\":\"function\",\"function\":{\"name\":\"exec\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"input\\\":\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_custom\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"ls -la\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("event: response.custom_tool_call_input.delta"));
        assert!(output.contains("event: response.custom_tool_call_input.done"));
        assert!(!output.contains("event: response.function_call_arguments.delta"));
        assert!(!output.contains("event: response.function_call_arguments.done"));
        assert!(output.contains("\"id\":\"ctc_call_custom\""));
        assert!(output.contains("\"type\":\"custom_tool_call\""));
        assert!(output.contains("\"name\":\"exec\""));
        assert!(output.contains("\"input\":\"ls -la\""));
    }

    #[tokio::test]
    async fn canonicalizes_streamed_tool_call_arguments_on_done_events() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"lookup\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{ \\\"b\\\": 2,\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_args\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\" \\\"a\\\": 1 }\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains(r#""arguments":"{\"a\":1,\"b\":2}""#));
    }

    #[tokio::test]
    async fn preserves_reasoning_content_on_streamed_tool_call_items() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need file.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.output_item.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"reasoning_content\":\"Need file.\""));
    }

    #[tokio::test]
    async fn preserves_late_reasoning_content_on_streamed_tool_call_items() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"path\\\":\\\"README.md\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{\"reasoning_content\":\"Need file.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_tool_late_reasoning\",\"model\":\"deepseek-v4-flash\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.output_item.done"));
        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"reasoning_content\":\"Need file.\""));
    }

    #[tokio::test]
    async fn restores_namespace_on_streamed_tool_call_items() {
        let request = json!({
            "model": "gpt-5.4",
            "input": [{
                "type": "tool_search_output",
                "call_id": "call_tool_search_1",
                "tools": [{
                    "type": "namespace",
                    "name": "mcp__codex_apps__gmail",
                    "tools": [{
                        "type": "function",
                        "name": "_search_emails",
                        "description": "Search Gmail.",
                        "parameters": {"type": "object"}
                    }]
                }]
            }]
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_gmail\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_gmail\",\"type\":\"function\",\"function\":{\"name\":\"mcp__codex_apps__gmail___search_emails\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_gmail\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\":\\\"in:inbox\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("\"type\":\"function_call\""));
        assert!(output.contains("\"namespace\":\"mcp__codex_apps__gmail\""));
        assert!(output.contains("\"name\":\"_search_emails\""));
        assert!(output.contains(r#""arguments":"{\"query\":\"in:inbox\"}""#));
    }

    #[tokio::test]
    async fn restores_tool_search_on_streamed_tool_call_items() {
        let request = json!({
            "model": "gpt-5.4",
            "tools": [{"type": "tool_search"}],
            "input": "Search for Gmail tools."
        });
        let context =
            super::super::transform_codex_chat::build_codex_tool_context_from_request(&request);
        let output = collect_with_context(
            vec![
                "data: {\"id\":\"chatcmpl_tool_search\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_tool_search_1\",\"type\":\"function\",\"function\":{\"name\":\"tool_search\"}}]}}]}\n\n",
                "data: {\"id\":\"chatcmpl_tool_search\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\":\\\"Gmail search emails\\\",\\\"limit\\\":10}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
            context,
        )
        .await;

        assert!(output.contains("\"type\":\"tool_search_call\""));
        assert!(output.contains("\"execution\":\"client\""));
        assert!(output.contains("\"call_id\":\"call_tool_search_1\""));
        assert!(output.contains("\"query\":\"Gmail search emails\""));
    }

    #[tokio::test]
    async fn stream_error_emits_failed_without_completed() {
        let upstream = stream::iter(vec![Err::<Bytes, std::io::Error>(std::io::Error::other(
            "boom",
        ))]);
        let converted = create_responses_sse_stream_from_chat(upstream);
        let bytes: Vec<Bytes> = converted.map(|item| item.unwrap()).collect().await;
        let output = String::from_utf8(bytes.concat()).unwrap();

        assert!(output.contains("event: response.failed"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn stream_end_with_output_without_finish_reason_emits_incomplete_without_failed() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.completed"));
        assert!(output.contains("\"status\":\"incomplete\""));
        assert!(output.contains("\"incomplete_details\":{\"reason\":\"max_output_tokens\"}"));
        assert!(!output.contains("event: response.failed"));
    }

    #[tokio::test]
    async fn stream_end_without_output_or_finish_reason_emits_failed_without_completed() {
        let output = collect(vec![
            "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-5.4\",\"choices\":[{\"delta\":{}}]}\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("stream_truncated"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn chat_sse_error_event_emits_failed_without_completed() {
        let output = collect(vec![
            "event: error\ndata: {\"error\":{\"message\":\"bad request\",\"type\":\"invalid_request_error\"}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("bad request"));
        assert!(output.contains("invalid_request_error"));
        assert!(!output.contains("event: response.completed"));
    }

    #[tokio::test]
    async fn chat_sse_data_only_error_emits_failed_without_completed() {
        let output = collect(vec![
            "data: {\"error\":{\"message\":\"quota exceeded\",\"code\":\"rate_limit_exceeded\"}}\n\n",
            "data: [DONE]\n\n",
        ])
        .await;

        assert!(output.contains("event: response.failed"));
        assert!(output.contains("quota exceeded"));
        assert!(output.contains("rate_limit_exceeded"));
        assert!(!output.contains("event: response.completed"));
    }
}

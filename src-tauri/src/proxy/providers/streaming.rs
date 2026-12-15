//! 流式响应转换模块
//!
//! 实现 OpenAI SSE → Anthropic SSE 格式转换

use super::anthropic_sse::{error_event, AnthropicSseWriter};
use super::codex_chat_common::error_event_message;
use super::transform::{map_openai_finish_reason, openai_usage_to_anthropic};
use crate::proxy::error::UpstreamFailureKind;
#[cfg(test)]
use crate::proxy::sse::strip_sse_field;
use crate::proxy::sse::SseDecoder;
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;

/// OpenAI 流式响应数据结构。
///
/// Built leniently from a `serde_json::Value` (see [`OpenAIStreamChunk::from_value`])
/// instead of a strict serde derive: relays mix reasoning keys, omit
/// `tool_calls[].index` or `delta`, send object-valued reasoning or null usage
/// fields, and a strict parse would drop the whole chunk with its text.
#[derive(Debug, Default)]
struct OpenAIStreamChunk {
    id: String,
    model: String,
    choices: Vec<StreamChoice>,
    usage: Option<Value>,
}

#[derive(Debug, Default)]
struct StreamChoice {
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Debug, Default)]
struct Delta {
    content: Option<String>,
    /// OpenRouter/Kimi 用 reasoning，DeepSeek 用 reasoning_content，部分网关用
    /// reasoning_details 或对象形态；统一经 extract_reasoning_field_text 取一份。
    reasoning: Option<String>,
    /// delta.refusal：拒答文本，按普通文本输出，避免出现"成功但空白"的回复。
    refusal: Option<String>,
    tool_calls: Vec<DeltaToolCall>,
}

#[derive(Debug, Default)]
struct DeltaToolCall {
    index: usize,
    id: Option<String>,
    function: Option<DeltaFunction>,
}

#[derive(Debug, Default)]
struct DeltaFunction {
    name: Option<String>,
    arguments: Option<String>,
}

/// Synthetic id for a legacy `delta.function_call` (it carries no id).
const LEGACY_FUNCTION_CALL_ID: &str = "call_function_0";

fn non_empty_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// `content` as a string or as an array of content parts (text parts, refusal
/// parts), read the same way as the non-streaming aggregator
/// (`handlers::chat_sse_to_response_value`).
fn content_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter_map(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .or_else(|| part.get("refusal").and_then(Value::as_str))
                })
                .collect(),
        ),
        _ => None,
    }
}

impl DeltaFunction {
    fn from_value(value: &Value) -> Self {
        let arguments = match value.get("arguments") {
            Some(Value::String(args)) => Some(args.clone()),
            Some(v @ (Value::Object(_) | Value::Array(_))) => serde_json::to_string(v).ok(),
            _ => None,
        };
        Self {
            name: non_empty_str(value.get("name")),
            arguments,
        }
    }
}

impl Delta {
    fn from_value(value: &Value) -> Self {
        let mut tool_calls: Vec<DeltaToolCall> = value
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| {
                calls
                    .iter()
                    .enumerate()
                    .map(|(position, call)| DeltaToolCall {
                        // Missing index: fall back to the array position.
                        index: call
                            .get("index")
                            .and_then(Value::as_u64)
                            .map(|i| i as usize)
                            .unwrap_or(position),
                        id: non_empty_str(call.get("id")),
                        function: call.get("function").map(DeltaFunction::from_value),
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Legacy (pre-tools) streaming: delta.function_call → tool call #0.
        if tool_calls.is_empty() {
            if let Some(function_call) = value.get("function_call").filter(|v| v.is_object()) {
                tool_calls.push(DeltaToolCall {
                    index: 0,
                    id: Some(LEGACY_FUNCTION_CALL_ID.to_string()),
                    function: Some(DeltaFunction::from_value(function_call)),
                });
            }
        }
        Self {
            content: content_text(value.get("content")),
            reasoning: super::codex_chat_common::extract_reasoning_field_text(value),
            refusal: non_empty_str(value.get("refusal")),
            tool_calls,
        }
    }
}

impl StreamChoice {
    /// Payload choice, as in `handlers::chat_sse_to_response_value` and the Codex
    /// chat converter: a non-empty `delta` wins. Fake-stream relays wrap a whole
    /// chat.completion in one frame as `message`, sometimes next to an empty
    /// `delta: {}`; that snapshot is used while nothing has been streamed yet
    /// (`accept_message`). A snapshot arriving after streamed content is ignored:
    /// those events are already out and adopting it would repeat them. A choice
    /// without any payload still carries its finish_reason.
    fn from_value(choice: &Value, accept_message: bool) -> Self {
        let delta = choice.get("delta");
        let delta_nonempty = delta
            .and_then(Value::as_object)
            .is_some_and(|fields| !fields.is_empty());
        let payload = if delta_nonempty || !accept_message {
            delta
        } else {
            choice.get("message").or(delta)
        };
        Self {
            delta: payload.map(Delta::from_value).unwrap_or_default(),
            finish_reason: non_empty_str(choice.get("finish_reason")),
        }
    }
}

impl OpenAIStreamChunk {
    fn from_value(value: &Value, accept_message: bool) -> Self {
        let choices = value
            .get("choices")
            .and_then(Value::as_array)
            .map(|choices| {
                choices
                    .iter()
                    .map(|choice| StreamChoice::from_value(choice, accept_message))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id: non_empty_str(value.get("id")).unwrap_or_default(),
            model: non_empty_str(value.get("model")).unwrap_or_default(),
            choices,
            usage: value.get("usage").filter(|u| u.is_object()).cloned(),
        }
    }
}

#[derive(Debug, Clone)]
struct ToolBlockState {
    anthropic_index: u32,
    id: String,
    name: String,
    started: bool,
    pending_args: String,
    /// 连续空白字符计数 — 用于检测 Copilot 无限换行 bug
    /// 当 function call 参数中的连续空白字符达到阈值时，强制终止流
    consecutive_whitespace: usize,
    /// 是否已因无限空白 bug 被中止
    aborted: bool,
}

/// 无限空白 bug 的连续空白字符阈值
const INFINITE_WHITESPACE_THRESHOLD: usize = 500;

/// An upstream failure detected inside an otherwise successful (2xx) stream.
#[derive(Debug)]
pub(crate) struct StreamFailure {
    error_type: &'static str,
    message: String,
}

impl StreamFailure {
    pub(crate) fn new(error_type: &'static str, message: impl Into<String>) -> Self {
        Self {
            error_type,
            message: message.into(),
        }
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn from_error_value(error: &Value, fallback: &str) -> Self {
        let message = error_event_message(error).unwrap_or_else(|| fallback.to_string());
        let mut kind = UpstreamFailureKind::classify([
            error.get("type").and_then(Value::as_str),
            error.get("code").and_then(Value::as_str),
            error.get("status").and_then(Value::as_str),
        ]);
        if kind == UpstreamFailureKind::Unknown {
            if let Some(status) = error
                .get("code")
                .or_else(|| error.get("status"))
                .and_then(Value::as_u64)
            {
                kind = UpstreamFailureKind::from_status(status);
            }
        }
        Self {
            error_type: kind.error_type(),
            message,
        }
    }

    /// `event: error` frame: the event name marks the failure; the data may be
    /// `{"error":{...}}`, a bare error object, or plain text.
    fn from_error_event(data: &str) -> Self {
        const FALLBACK: &str = "upstream error event in SSE stream";
        match serde_json::from_str::<Value>(data) {
            Ok(value) => {
                let error = value
                    .get("error")
                    .filter(|error| error.is_object() || error.is_string())
                    .unwrap_or(&value);
                Self::from_error_value(error, FALLBACK)
            }
            Err(_) => Self {
                error_type: "api_error",
                message: Some(data.trim())
                    .filter(|text| !text.is_empty())
                    .unwrap_or(FALLBACK)
                    .to_string(),
            },
        }
    }

    /// In-band failure in a `data:` chunk: a reportable top-level `error`
    /// object (placeholder shapes such as `{}` / `null` are ignored, matching
    /// the non-streaming aggregator) or `finish_reason: "error"`.
    pub(crate) fn from_chunk(chunk: &Value) -> Option<Self> {
        let error = chunk.get("error").filter(|error| !error.is_null());
        if let Some(error) = error {
            if error_event_message(error).is_some() {
                return Some(Self::from_error_value(error, ""));
            }
        }
        let finished_with_error = chunk
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|choices| choices.first())
            .and_then(|choice| choice.get("finish_reason"))
            .and_then(Value::as_str)
            == Some("error");
        finished_with_error.then(|| {
            Self::from_error_value(
                error.unwrap_or(&Value::Null),
                "upstream stream finished with finish_reason \"error\"",
            )
        })
    }

    fn unfinished() -> Self {
        Self {
            error_type: "api_error",
            message: "upstream stream ended before a finish_reason was received".to_string(),
        }
    }

    pub(crate) fn to_sse(&self) -> Bytes {
        error_event(self.error_type, &self.message)
    }
}

/// What one `data:` payload of the OpenAI stream produced.
enum DataOutcome {
    /// Events to forward; the stream continues.
    Events(Vec<Bytes>),
    /// `[DONE]` closed the message with these final events.
    Done(Vec<Bytes>),
    /// The upstream reported a failure; emit it as the last event.
    Failed(StreamFailure),
}

/// OpenAI Chat Completions stream → Anthropic stream conversion state.
#[derive(Default)]
struct ChatToAnthropicState {
    writer: AnthropicSseWriter,
    message_id: Option<String>,
    current_model: Option<String>,
    // 某些上游 provider（如 OpenRouter 的 kimi-k2.6）会在 tool_use 后发送多个
    // 带 finish_reason 的 SSE chunk。Anthropic 协议要求每个消息流只能有一个
    // message_delta，重复会导致 Claude Code abort 连接。因此需要：
    // 1) has_emitted_message_delta: 去重，只处理第一个 finish_reason
    // 2) pending_message_delta: 缓存延迟到 [DONE] 发送，确保 usage 完整
    has_emitted_message_delta: bool,
    pending_message_delta: Option<(Option<String>, Option<Value>)>,
    latest_usage: Option<Value>,
    /// The open thinking/text block: its kind and index.
    non_tool_block: Option<(&'static str, u32)>,
    tool_blocks_by_index: HashMap<usize, ToolBlockState>,
    /// Text, thinking or tool-call content has been streamed: a later full
    /// `message` snapshot would repeat it and is ignored.
    streamed_content: bool,
    /// Non-JSON data frames skipped so far (logged, not silently dropped).
    unparseable_chunks: usize,
}

impl ChatToAnthropicState {
    fn on_data(&mut self, data: &str) -> DataOutcome {
        if data.trim() == "[DONE]" {
            log::debug!("[Claude/OpenRouter] <<< OpenAI SSE: [DONE]");
            return match self.finish() {
                Ok(events) => DataOutcome::Done(events),
                Err(failure) => DataOutcome::Failed(failure),
            };
        }
        let Ok(raw_chunk) = serde_json::from_str::<Value>(data) else {
            self.unparseable_chunks += 1;
            log::warn!(
                "[Claude/OpenRouter] skipped unparseable SSE chunk #{} ({} bytes)",
                self.unparseable_chunks,
                data.len()
            );
            return DataOutcome::Events(Vec::new());
        };
        if let Some(failure) = StreamFailure::from_chunk(&raw_chunk) {
            log::warn!(
                "[Claude/OpenRouter] upstream error in stream chunk: {}",
                failure.message
            );
            return DataOutcome::Failed(failure);
        }
        log::debug!("[Claude/OpenRouter] <<< SSE chunk received");
        let chunk = OpenAIStreamChunk::from_value(&raw_chunk, !self.streamed_content);
        DataOutcome::Events(self.on_chunk(chunk))
    }

    /// End of the message (`[DONE]` or end of stream): close open blocks and emit the
    /// cached message_delta (with the complete usage) and message_stop. Without a
    /// finish_reason the stream was truncated: an error, never a fake success.
    fn finish(&mut self) -> Result<Vec<Bytes>, StreamFailure> {
        let Some((stop_reason, usage_json)) = self.pending_message_delta.take() else {
            return Err(StreamFailure::unfinished());
        };
        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta + message_stop");
        Ok(self.writer.finish(stop_reason.as_deref(), usage_json))
    }

    fn close_non_tool_block(&mut self, out: &mut Vec<Bytes>) {
        if let Some((_, index)) = self.non_tool_block.take() {
            out.extend(self.writer.close(index));
        }
    }

    /// The open block of `kind`, opening it (and closing the other one) if needed.
    fn non_tool_block_index(&mut self, kind: &'static str, out: &mut Vec<Bytes>) -> u32 {
        if let Some((current, index)) = self.non_tool_block {
            if current == kind {
                return index;
            }
        }
        self.close_non_tool_block(out);
        let (index, event) = if kind == "thinking" {
            self.writer.open_thinking()
        } else {
            self.writer.open_text()
        };
        out.push(event);
        self.non_tool_block = Some((kind, index));
        index
    }

    fn on_chunk(&mut self, chunk: OpenAIStreamChunk) -> Vec<Bytes> {
        let mut out = Vec::new();
        if self.message_id.is_none() && !chunk.id.is_empty() {
            self.message_id = Some(chunk.id.clone());
        }
        if self.current_model.is_none() && !chunk.model.is_empty() {
            self.current_model = Some(chunk.model.clone());
        }

        let chunk_usage_json = chunk
            .usage
            .as_ref()
            .filter(|usage| usage.is_object())
            .map(openai_usage_to_anthropic);
        if let Some(usage_json) = &chunk_usage_json {
            self.latest_usage = Some(usage_json.clone());
            if let Some((_, pending_usage)) = self.pending_message_delta.as_mut() {
                *pending_usage = Some(usage_json.clone());
            }
        }

        let Some(choice) = chunk.choices.first() else {
            return out;
        };

        if !self.writer.has_started() {
            // Usage with cache tokens if the first chunk carries it; output starts at 0.
            let mut start_usage = chunk_usage_json.clone().unwrap_or_else(|| {
                json!({
                    "input_tokens": 0,
                    "output_tokens": 0
                })
            });
            start_usage["output_tokens"] = json!(0);
            let model = self.current_model.clone().unwrap_or_default();
            out.push(self.writer.start(&mut self.message_id, &model, start_usage));
        }

        // 处理 reasoning（thinking）
        if let Some(reasoning) = choice.delta.reasoning.as_deref().filter(|r| !r.is_empty()) {
            let index = self.non_tool_block_index("thinking", &mut out);
            out.push(self.writer.thinking_delta(index, reasoning));
            self.streamed_content = true;
        }

        // 处理文本内容
        for text in [&choice.delta.content, &choice.delta.refusal] {
            if let Some(text) = text.as_deref().filter(|c| !c.is_empty()) {
                let index = self.non_tool_block_index("text", &mut out);
                out.push(self.writer.text_delta(index, text));
                self.streamed_content = true;
            }
        }

        // 处理工具调用
        if !choice.delta.tool_calls.is_empty() {
            self.streamed_content = true;
            self.close_non_tool_block(&mut out);
            for tool_call in &choice.delta.tool_calls {
                self.on_tool_call_delta(tool_call, &mut out);
            }
        }

        // 处理 finish_reason。
        // 注意：OpenRouter 某些 provider 会发送多个带 finish_reason 的 chunk
        // （第一个 usage 为 null，后续才补全）。此处只做缓存，不立即发送，
        // 等到 [DONE] 或流末尾再统一发出，确保 usage 完整且只发一次。
        if let Some(finish_reason) = &choice.finish_reason {
            let stop_reason = map_stop_reason(Some(finish_reason));
            let usage_json = chunk_usage_json.or_else(|| self.latest_usage.clone());
            if self.has_emitted_message_delta {
                // 更新缓存的 message_delta usage（如果有更完整的 usage）
                if let (Some((_, usage)), Some(usage_json)) =
                    (&mut self.pending_message_delta, usage_json)
                {
                    *usage = Some(usage_json);
                }
                return out;
            }
            self.has_emitted_message_delta = true;
            self.close_non_tool_block(&mut out);
            self.start_late_tool_blocks(&mut out);
            out.extend(self.writer.close_open_blocks());
            // 缓存 message_delta，等到 [DONE] 时发送（以便收集完整的 usage）
            self.pending_message_delta = Some((stop_reason, usage_json));
        }
        out
    }

    fn on_tool_call_delta(&mut self, tool_call: &DeltaToolCall, out: &mut Vec<Bytes>) {
        let writer = &mut self.writer;
        let state = self
            .tool_blocks_by_index
            .entry(tool_call.index)
            .or_insert_with(|| ToolBlockState {
                anthropic_index: writer.allocate_index(),
                id: String::new(),
                name: String::new(),
                started: false,
                pending_args: String::new(),
                consecutive_whitespace: 0,
                aborted: false,
            });

        // 如果此 tool call 已被中止（无限空白 bug），跳过后续处理
        if state.aborted {
            return;
        }
        if let Some(id) = &tool_call.id {
            state.id = id.clone();
        }
        if let Some(name) = tool_call.function.as_ref().and_then(|f| f.name.as_ref()) {
            state.name = name.clone();
        }

        let should_start = !state.started && !state.id.is_empty() && !state.name.is_empty();
        if should_start {
            state.started = true;
        }
        let pending_after_start = (should_start && !state.pending_args.is_empty())
            .then(|| std::mem::take(&mut state.pending_args));
        let immediate_delta = match tool_call
            .function
            .as_ref()
            .and_then(|f| f.arguments.clone())
        {
            Some(args) => {
                // 无限空白 bug 检测：跟踪连续空白字符
                for ch in args.chars() {
                    if ch.is_whitespace() {
                        state.consecutive_whitespace += 1;
                    } else {
                        state.consecutive_whitespace = 0;
                    }
                }
                if state.consecutive_whitespace >= INFINITE_WHITESPACE_THRESHOLD {
                    log::warn!(
                        "[Copilot] 检测到无限空白 bug (tool: {}), 中止此 tool call 流",
                        state.name
                    );
                    state.aborted = true;
                    None
                } else if state.started {
                    Some(args)
                } else {
                    state.pending_args.push_str(&args);
                    None
                }
            }
            None => None,
        };

        let index = state.anthropic_index;
        if should_start {
            out.push(writer.start_tool(index, &state.id, &state.name));
        }
        for args in pending_after_start.into_iter().chain(immediate_delta) {
            out.push(writer.input_json_delta(index, &args));
        }
    }

    /// Late start for tool blocks that accumulated args before their id/name arrived.
    fn start_late_tool_blocks(&mut self, out: &mut Vec<Bytes>) {
        let mut late: Vec<(u32, String, String, String)> = Vec::new();
        for (tool_idx, state) in self.tool_blocks_by_index.iter_mut() {
            let has_payload =
                !state.pending_args.is_empty() || !state.id.is_empty() || !state.name.is_empty();
            if state.started || !has_payload {
                continue;
            }
            let id = if state.id.is_empty() {
                format!("tool_call_{tool_idx}")
            } else {
                state.id.clone()
            };
            let name = if state.name.is_empty() {
                "unknown_tool".to_string()
            } else {
                state.name.clone()
            };
            state.started = true;
            late.push((
                state.anthropic_index,
                id,
                name,
                std::mem::take(&mut state.pending_args),
            ));
        }
        late.sort_unstable_by_key(|(index, _, _, _)| *index);
        for (index, id, name, pending) in late {
            out.push(self.writer.start_tool(index, &id, &name));
            if !pending.is_empty() {
                out.push(self.writer.input_json_delta(index, &pending));
            }
        }
    }
}

/// 创建 Anthropic SSE 流
pub fn create_anthropic_sse_stream<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let converted = async_stream::stream! {
        let mut decoder = SseDecoder::new();
        let mut state = ChatToAnthropicState::default();
        // message_stop or error already written: nothing else may follow.
        let mut terminated = false;

        tokio::pin!(stream);

        'outer: while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(bytes) => bytes,
                Err(e) => {
                    log::error!("Stream error: {e}");
                    yield Ok(error_event("stream_error", &format!("Stream error: {e}")));
                    terminated = true;
                    break;
                }
            };
            decoder.push(&bytes);

            while let Some(event) = decoder.next_event() {
                // `event: error` frames carry the failure in the event
                // name; the data may not have an `error` key at all.
                if event.is_named("error") {
                    let failure = StreamFailure::from_error_event(&event.data().unwrap_or_default());
                    log::warn!("[Claude/OpenRouter] upstream error event: {}", failure.message);
                    yield Ok(failure.to_sse());
                    terminated = true;
                    break 'outer;
                }
                for data in &event.data_lines {
                    match state.on_data(data) {
                        DataOutcome::Events(events) => {
                            for event in events {
                                yield Ok(event);
                            }
                        }
                        DataOutcome::Done(events) => {
                            for event in events {
                                yield Ok(event);
                            }
                            terminated = true;
                            break 'outer;
                        }
                        DataOutcome::Failed(failure) => {
                            yield Ok(failure.to_sse());
                            terminated = true;
                            break 'outer;
                        }
                    }
                }
            }
        }

        // 流自然结束但未收到 [DONE] 时：若已收到 finish_reason，补发 message_delta 和
        // message_stop；否则只发 error（截断不能伪装成成功）。
        // 若上游已显式报错，则只保留 error 事件，避免把失败伪装成成功完成。
        if !terminated {
            match state.finish() {
                Ok(events) => {
                    for event in events {
                        yield Ok(event);
                    }
                }
                Err(failure) => {
                    log::warn!("[Claude/OpenRouter] stream ended without finish_reason");
                    yield Ok(failure.to_sse());
                }
            }
        }
    };
    #[cfg(test)]
    let converted = super::anthropic_sse::check_anthropic_sse_stream(converted);
    converted
}

/// 映射停止原因（与非流式转换共用 [`map_openai_finish_reason`]）
fn map_stop_reason(finish_reason: Option<&str>) -> Option<String> {
    finish_reason.map(|reason| map_openai_finish_reason(reason).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;
    use futures::StreamExt;
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};

    async fn collect_anthropic_events(input: &str) -> Vec<Value> {
        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect()
    }

    fn event_type(event: &Value) -> Option<&str> {
        event.get("type").and_then(|v| v.as_str())
    }

    fn deltas_of<'a>(events: &'a [Value], delta_type: &str) -> Vec<&'a Value> {
        events
            .iter()
            .filter(|e| {
                event_type(e) == Some("content_block_delta")
                    && e.pointer("/delta/type").and_then(Value::as_str) == Some(delta_type)
            })
            .collect()
    }

    fn block_starts<'a>(events: &'a [Value], block_type: &str) -> Vec<&'a Value> {
        events
            .iter()
            .filter(|e| {
                event_type(e) == Some("content_block_start")
                    && e.pointer("/content_block/type").and_then(Value::as_str) == Some(block_type)
            })
            .collect()
    }

    fn stop_reason(events: &[Value]) -> Option<&str> {
        events
            .iter()
            .find(|e| event_type(e) == Some("message_delta"))
            .and_then(|e| e.pointer("/delta/stop_reason"))
            .and_then(Value::as_str)
    }

    #[tokio::test]
    async fn legacy_function_call_delta_becomes_tool_use() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"function_call\":{\"name\":\"get_weather\",\"arguments\":\"\"}}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"function_call\":{\"arguments\":\"{\\\"city\\\":\"}}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"function_call\":{\"arguments\":\"\\\"Oslo\\\"}\"}}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"function_call\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let starts = block_starts(&events, "tool_use");
        assert_eq!(starts.len(), 1);
        assert_eq!(
            starts[0]
                .pointer("/content_block/name")
                .and_then(Value::as_str),
            Some("get_weather")
        );
        let args: String = deltas_of(&events, "input_json_delta")
            .iter()
            .filter_map(|e| e.pointer("/delta/partial_json").and_then(Value::as_str))
            .collect();
        assert_eq!(args, "{\"city\":\"Oslo\"}");
        assert_eq!(stop_reason(&events), Some("tool_use"));
    }

    #[tokio::test]
    async fn mixed_reasoning_keys_yield_one_thinking_delta_and_keep_content() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning\":\"think\",\"reasoning_content\":\"think\",\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"more\"}],\"content\":\" there\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":null}}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let thinking: Vec<&str> = deltas_of(&events, "thinking_delta")
            .iter()
            .filter_map(|e| e.pointer("/delta/thinking").and_then(Value::as_str))
            .collect();
        assert_eq!(thinking, vec!["think", "more"]);
        let text: String = deltas_of(&events, "text_delta")
            .iter()
            .filter_map(|e| e.pointer("/delta/text").and_then(Value::as_str))
            .collect();
        assert_eq!(text, "hi there");
        assert_eq!(stop_reason(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn tool_calls_without_index_use_array_position() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"function\":{\"name\":\"a\",\"arguments\":\"{}\"}},{\"id\":\"call_b\",\"function\":{\"name\":\"b\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let names: Vec<&str> = block_starts(&events, "tool_use")
            .iter()
            .filter_map(|e| e.pointer("/content_block/name").and_then(Value::as_str))
            .collect();
        assert_eq!(names, vec!["a", "b"]);
        // A choice without delta still delivers its finish_reason.
        assert_eq!(stop_reason(&events), Some("tool_use"));
    }

    #[tokio::test]
    async fn empty_reasoning_opens_no_thinking_block_and_refusal_is_text() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning\":\"\",\"content\":\"a\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning\":\"\",\"content\":\"b\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"refusal\":\"I can't help with that.\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert!(block_starts(&events, "thinking").is_empty());
        assert_eq!(block_starts(&events, "text").len(), 1);
        let text: String = deltas_of(&events, "text_delta")
            .iter()
            .filter_map(|e| e.pointer("/delta/text").and_then(Value::as_str))
            .collect();
        assert_eq!(text, "abI can't help with that.");
    }

    fn streamed_text(events: &[Value]) -> String {
        deltas_of(events, "text_delta")
            .iter()
            .filter_map(|e| e.pointer("/delta/text").and_then(Value::as_str))
            .collect()
    }

    #[tokio::test]
    async fn full_message_wins_over_empty_delta() {
        // Fake-stream relay: the whole chat.completion in one frame, next to an
        // empty `delta: {}` (CCS-203).
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"message\":{\"role\":\"assistant\",\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(streamed_text(&events), "hi");
        assert_eq!(stop_reason(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn content_part_arrays_are_streamed() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":[{\"type\":\"text\",\"text\":\"Hel\"},{\"type\":\"text\",\"text\":\"lo\"}]}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":[{\"type\":\"refusal\",\"refusal\":\" no\"}]},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(streamed_text(&events), "Hello no");

        // A message snapshot with content parts.
        let input = concat!(
            "data: {\"id\":\"c2\",\"model\":\"m\",\"choices\":[{\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"part one, \"},{\"type\":\"text\",\"text\":\"part two\"}]},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(streamed_text(&events), "part one, part two");
    }

    #[tokio::test]
    async fn message_snapshot_after_streamed_deltas_is_not_repeated() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"message\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_eq!(streamed_text(&events), "hi");
        assert_eq!(stop_reason(&events), Some("end_turn"));
    }

    #[test]
    fn test_map_stop_reason_legacy_and_filtered_values() {
        assert_eq!(
            map_stop_reason(Some("function_call")),
            Some("tool_use".to_string())
        );
        assert_eq!(
            map_stop_reason(Some("content_filter")),
            Some("end_turn".to_string())
        );
    }

    #[tokio::test]
    async fn test_streaming_tool_calls_routed_by_index() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"first_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"second_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"b\\\":2}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":1}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_1\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":8,\"completion_tokens\":4}}\n\n",
            "data: [DONE]\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect();

        let mut tool_index_by_call: HashMap<String, u64> = HashMap::new();
        for event in &events {
            if event.get("type").and_then(|v| v.as_str()) == Some("content_block_start")
                && event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
                    == Some("tool_use")
            {
                if let (Some(call_id), Some(index)) = (
                    event.pointer("/content_block/id").and_then(|v| v.as_str()),
                    event.get("index").and_then(|v| v.as_u64()),
                ) {
                    tool_index_by_call.insert(call_id.to_string(), index);
                }
            }
        }

        assert_eq!(tool_index_by_call.len(), 2);
        assert_ne!(
            tool_index_by_call.get("call_0"),
            tool_index_by_call.get("call_1")
        );

        let deltas: Vec<(u64, String)> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str())
                        == Some("input_json_delta")
            })
            .filter_map(|event| {
                let index = event.get("index").and_then(|v| v.as_u64())?;
                let partial_json = event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())?
                    .to_string();
                Some((index, partial_json))
            })
            .collect();

        assert_eq!(deltas.len(), 2);
        let second_idx = deltas
            .iter()
            .find_map(|(index, payload)| (payload == "{\"b\":2}").then_some(*index))
            .unwrap();
        let first_idx = deltas
            .iter()
            .find_map(|(index, payload)| (payload == "{\"a\":1}").then_some(*index))
            .unwrap();

        assert_eq!(second_idx, *tool_index_by_call.get("call_1").unwrap());
        assert_eq!(first_idx, *tool_index_by_call.get("call_0").unwrap());

        assert!(events.iter().any(|event| {
            event.get("type").and_then(|v| v.as_str()) == Some("message_delta")
                && event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("tool_use")
        }));
    }

    #[tokio::test]
    async fn test_streaming_delays_tool_start_until_id_and_name_ready() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"first_tool\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"1}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_2\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":6,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;
        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect();

        let starts: Vec<&Value> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_start")
                    && event
                        .pointer("/content_block/type")
                        .and_then(|v| v.as_str())
                        == Some("tool_use")
            })
            .collect();
        assert_eq!(starts.len(), 1);
        assert_eq!(
            starts[0]
                .pointer("/content_block/id")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "call_0"
        );
        assert_eq!(
            starts[0]
                .pointer("/content_block/name")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            "first_tool"
        );

        let deltas: Vec<&str> = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(|v| v.as_str()) == Some("content_block_delta")
                    && event.pointer("/delta/type").and_then(|v| v.as_str())
                        == Some("input_json_delta")
            })
            .filter_map(|event| {
                event
                    .pointer("/delta/partial_json")
                    .and_then(|v| v.as_str())
            })
            .collect();
        assert!(deltas.contains(&"{\"a\":"));
        assert!(deltas.contains(&"1}"));
    }

    #[tokio::test]
    async fn test_streaming_chinese_split_across_chunks_no_replacement_chars() {
        // "你好" split across two TCP chunks inside a streaming text delta.
        // Before the fix, from_utf8_lossy would produce U+FFFD for each half.
        let full = concat!(
            "data: {\"id\":\"chatcmpl_3\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_3\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );
        let bytes = full.as_bytes();

        // Find "你" in the byte stream and split inside it
        let ni_start = bytes.windows(3).position(|w| w == "你".as_bytes()).unwrap();
        let split_point = ni_start + 1; // split after first byte of "你"

        let chunk1 = Bytes::from(bytes[..split_point].to_vec());
        let chunk2 = Bytes::from(bytes[split_point..].to_vec());

        let upstream = stream::iter(vec![
            Ok::<_, std::io::Error>(chunk1),
            Ok::<_, std::io::Error>(chunk2),
        ]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        // Must contain the original Chinese characters, not replacement chars
        assert!(
            merged.contains("你好"),
            "expected '你好' in output, got replacement chars (U+FFFD)"
        );
        assert!(
            !merged.contains('\u{FFFD}'),
            "output must not contain U+FFFD replacement characters"
        );
    }

    #[tokio::test]
    async fn test_duplicate_finish_reason_emits_only_one_message_delta() {
        // Simulates OpenRouter behavior where two chunks carry finish_reason:
        // first with null usage, second with populated usage.
        let input = concat!(
            "data: {\"id\":\"chatcmpl_dup\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"id\":\"chatcmpl_dup\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\n\n",
            "data: [DONE]\n\n"
        );

        let upstream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(
            input.as_bytes().to_vec(),
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect();

        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_delta"))
            .collect();

        assert_eq!(
            message_deltas.len(),
            1,
            "duplicate finish_reason chunks must produce exactly one message_delta, got {}: {:?}",
            message_deltas.len(),
            message_deltas
        );

        assert_eq!(message_deltas[0]["usage"]["input_tokens"], 10);
        assert_eq!(message_deltas[0]["usage"]["output_tokens"], 5);

        let message_stops = events
            .iter()
            .filter(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_stop"))
            .count();
        assert_eq!(message_stops, 1, "message_stop must only be emitted once");
    }

    #[tokio::test]
    async fn test_usage_only_chunk_after_finish_reason_updates_message_delta_usage() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_split\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-0924\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_split\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":13312,\"completion_tokens\":79,\"prompt_tokens_details\":{\"cached_tokens\":100}}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_delta"))
            .collect();
        let message_stops = events
            .iter()
            .filter(|event| event_type(event) == Some("message_stop"))
            .count();

        assert_eq!(message_deltas.len(), 1);
        assert_eq!(message_stops, 1);

        let message_delta = message_deltas[0];
        assert_eq!(
            message_delta
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(13212)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(79)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(100)
        );
    }

    #[tokio::test]
    async fn test_usage_chunk_subtracts_cache_read_and_creation_from_input() {
        // prompt_tokens(1000) 含 cache_read(600) 与 cache_creation(300)；转 Anthropic 后
        // input 应为 fresh，守恒：input(100) + cache_read(600) + cache_creation(300) == prompt(1000)。
        let input = concat!(
            "data: {\"id\":\"chatcmpl_cc\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_cc\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":50,\"prompt_tokens_details\":{\"cached_tokens\":600,\"cache_write_tokens\":300}}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .expect("should emit message_delta with usage");

        // fresh input = 1000 - 600 - 300 = 100
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(100)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(600)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_creation_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(300)
        );
    }

    #[tokio::test]
    async fn test_usage_chunk_clamps_input_to_zero_when_cache_exceeds_prompt() {
        // prompt(100) < cache_read(80)+cache_creation(50)=130：saturating 钳到 0，防下溢。
        // 钉桩：阻止未来把 saturating_sub 误改成普通减法(debug panic / release wrap)。
        let input = concat!(
            "data: {\"id\":\"chatcmpl_uf\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tool-1\",\"type\":\"function\",\"function\":{\"name\":\"Bash\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_uf\",\"model\":\"glm-5.1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":50,\"prompt_tokens_details\":{\"cached_tokens\":80},\"cache_creation_input_tokens\":50}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .expect("should emit message_delta with usage");

        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_read_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(80)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/cache_creation_input_tokens")
                .and_then(|v| v.as_u64()),
            Some(50)
        );
    }

    #[tokio::test]
    async fn test_message_delta_includes_zero_usage_when_stream_has_no_usage() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_no_usage\",\"model\":\"gpt-5.5\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"get_time\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_no_usage\",\"model\":\"gpt-5.5\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let message_deltas: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_delta"))
            .collect();

        assert_eq!(message_deltas.len(), 1);
        let message_delta = message_deltas[0];
        assert_eq!(
            message_delta
                .pointer("/delta/stop_reason")
                .and_then(|v| v.as_str()),
            Some("tool_use")
        );
        assert_eq!(
            message_delta
                .pointer("/usage/input_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
        assert_eq!(
            message_delta
                .pointer("/usage/output_tokens")
                .and_then(|v| v.as_u64()),
            Some(0)
        );
    }

    #[tokio::test]
    async fn test_streaming_finalizes_after_finish_when_done_is_missing() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_no_done\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_no_done\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert!(events.iter().any(|event| {
            event_type(event) == Some("message_delta")
                && event.pointer("/delta/stop_reason").and_then(|v| v.as_str()) == Some("end_turn")
        }));
        assert_eq!(
            events.last().and_then(|event| event_type(event)),
            Some("message_stop")
        );
    }

    #[tokio::test]
    async fn test_stream_end_without_finish_reason_does_not_emit_success_terminal_events() {
        let input = "data: {\"id\":\"chatcmpl_truncated\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n";

        let events = collect_anthropic_events(input).await;

        assert!(!events
            .iter()
            .any(|event| event_type(event) == Some("message_delta")));
        assert!(!events
            .iter()
            .any(|event| event_type(event) == Some("message_stop")));
    }

    fn assert_no_success_terminal_events(events: &[Value]) {
        assert!(!events
            .iter()
            .any(|event| event_type(event) == Some("message_delta")));
        assert!(!events
            .iter()
            .any(|event| event_type(event) == Some("message_stop")));
    }

    fn error_events(events: &[Value]) -> Vec<&Value> {
        events
            .iter()
            .filter(|event| event_type(event) == Some("error"))
            .collect()
    }

    /// Every converted stream: message_stop only after message_start, and
    /// every content_block_start closed before message_delta.
    fn assert_well_formed(events: &[Value]) {
        let mut seen_start = false;
        let mut open = HashSet::new();
        for event in events {
            match event_type(event) {
                Some("message_start") => seen_start = true,
                Some("content_block_start") => {
                    open.insert(event["index"].as_u64().unwrap());
                }
                Some("content_block_stop") => {
                    open.remove(&event["index"].as_u64().unwrap());
                }
                Some("message_delta") => assert!(open.is_empty(), "open blocks: {open:?}"),
                Some("message_stop") => assert!(seen_start),
                _ => {}
            }
        }
    }

    #[tokio::test]
    async fn test_openrouter_mid_stream_error_chunk_emits_error_event() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"error\":{\"code\":502,\"message\":\"Provider disconnected\"},\"choices\":[{\"delta\":{\"content\":\"\"},\"finish_reason\":\"error\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_no_success_terminal_events(&events);
        let errors = error_events(&events);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["error"]["message"], "Provider disconnected");
        assert_eq!(errors[0]["error"]["type"], "api_error");
    }

    #[tokio::test]
    async fn test_finish_reason_error_without_error_object_emits_error_event() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"error\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_no_success_terminal_events(&events);
        assert_eq!(error_events(&events).len(), 1);
    }

    #[tokio::test]
    async fn test_rate_limit_error_chunk_maps_to_rate_limit_error() {
        let input = "data: {\"error\":{\"code\":429,\"message\":\"slow down\"}}\n\n";
        let events = collect_anthropic_events(input).await;
        assert_no_success_terminal_events(&events);
        let errors = error_events(&events);
        assert_eq!(errors[0]["error"]["type"], "rate_limit_error");
        assert_eq!(errors[0]["error"]["message"], "slow down");
    }

    #[tokio::test]
    async fn test_placeholder_error_object_does_not_fail_stream() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"error\":{},\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"error\":null,\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert!(error_events(&events).is_empty());
        assert!(events
            .iter()
            .any(|event| event_type(event) == Some("message_stop")));
        assert_well_formed(&events);
    }

    #[tokio::test]
    async fn test_event_error_frame_emits_error_event_with_upstream_message() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "event: error\ndata: {\"message\":\"quota exceeded\",\"type\":\"insufficient_quota\"}\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_no_success_terminal_events(&events);
        let errors = error_events(&events);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0]["error"]["message"], "quota exceeded");
        assert_eq!(errors[0]["error"]["type"], "rate_limit_error");
    }

    #[tokio::test]
    async fn test_done_without_finish_reason_emits_error_not_success() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_no_success_terminal_events(&events);
        assert_eq!(error_events(&events).len(), 1);
    }

    #[tokio::test]
    async fn test_done_without_any_chunk_has_no_bare_message_stop() {
        let events = collect_anthropic_events("data: [DONE]\n\n").await;
        assert_no_success_terminal_events(&events);
        assert_eq!(error_events(&events).len(), 1);
        assert!(!events
            .iter()
            .any(|event| event_type(event) == Some("message_start")));
    }

    #[tokio::test]
    async fn test_blocks_opened_after_finish_are_closed_before_message_delta() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"a\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"late\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        assert_well_formed(&events);
        assert_eq!(
            events
                .iter()
                .filter(|event| event_type(event) == Some("message_stop"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn test_stream_error_does_not_emit_success_terminal_events() {
        let upstream = stream::iter(vec![Err::<Bytes, _>(std::io::Error::other(
            "upstream disconnected",
        ))]);
        let converted = create_anthropic_sse_stream(upstream);
        let chunks: Vec<_> = converted.collect().await;

        let merged = chunks
            .into_iter()
            .map(|chunk| String::from_utf8_lossy(chunk.unwrap().as_ref()).to_string())
            .collect::<String>();

        let events: Vec<Value> = merged
            .split("\n\n")
            .filter_map(|block| {
                let data = block
                    .lines()
                    .find_map(|line| strip_sse_field(line, "data"))?;
                serde_json::from_str::<Value>(data).ok()
            })
            .collect();

        assert!(events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("error")));
        assert!(!events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_delta")));
        assert!(!events
            .iter()
            .any(|e| e.get("type").and_then(|v| v.as_str()) == Some("message_stop")));
    }

    #[tokio::test]
    async fn test_missing_upstream_id_synthesizes_stable_message_id() {
        let input = concat!(
            "data: {\"id\":\"\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            "data: {\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;
        let starts: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_start"))
            .collect();
        assert_eq!(starts.len(), 1);
        let id = starts[0]["message"]["id"].as_str().unwrap().to_string();
        assert!(id.starts_with("msg_"), "{id}");

        let usage = crate::proxy::usage::parser::TokenUsage::from_claude_stream_events(&events)
            .expect("usage");
        assert_eq!(usage.message_id.as_deref(), Some(id.as_str()));

        // 下一次响应得到不同 id，usage 行不会互相覆盖
        let again = collect_anthropic_events(input).await;
        let other = again
            .iter()
            .find(|event| event_type(event) == Some("message_start"))
            .unwrap()["message"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(id, other);
    }
}

//! 流式响应转换模块
//!
//! 实现 OpenAI SSE → Anthropic SSE 格式转换

use super::bridge::anthropic::encode_stream_event;
use super::bridge::ir::{StreamBlock, StreamEvent};
use super::bridge_common::StopReason;
use crate::proxy::sse::{Codec, SseFrame};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// OpenAI 流式响应数据结构
#[derive(Debug, Deserialize)]
struct OpenAIStreamChunk {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    choices: Vec<StreamChoice>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
struct StreamChoice {
    delta: Delta,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    // OpenRouter/Kimi/其它 使用 reasoning，DeepSeek 使用 reasoning_content
    #[serde(default, alias = "reasoning_content")]
    reasoning: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<DeltaToolCall>>,
}

#[derive(Debug, Deserialize, Serialize)]
struct DeltaToolCall {
    index: usize,
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "type", default)]
    call_type: Option<String>,
    #[serde(default)]
    function: Option<DeltaFunction>,
}

#[derive(Debug, Deserialize, Serialize)]
struct DeltaFunction {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    arguments: Option<String>,
}

/// OpenAI 流式响应的 usage 信息（完整版）
#[derive(Debug, Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
    #[serde(default)]
    prompt_tokens_details: Option<PromptTokensDetails>,
    /// Some compatible servers return Anthropic-style cache fields directly
    #[serde(default)]
    cache_read_input_tokens: Option<u32>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u32>,
}

/// Nested token details from OpenAI format
#[derive(Debug, Deserialize)]
struct PromptTokensDetails {
    #[serde(default)]
    cached_tokens: u32,
    #[serde(default)]
    cache_write_tokens: u32,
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

fn build_anthropic_usage_json(usage: &Usage) -> Value {
    // OpenAI prompt_tokens 含缓存，Anthropic input_tokens 不含，需减去 cache_read 与 cache_creation
    // （三桶互斥，恒等 input + cache_read + cache_creation == prompt_tokens）。
    super::bridge_common::TokenCounts::from_openai_inclusive(
        u64::from(usage.prompt_tokens),
        u64::from(extract_cache_read_tokens(usage).unwrap_or(0)),
        u64::from(extract_cache_write_tokens(usage).unwrap_or(0)),
        u64::from(usage.completion_tokens),
    )
    .to_anthropic_json()
}

fn default_anthropic_usage_json() -> Value {
    super::bridge_common::TokenCounts::default().to_anthropic_json()
}

fn build_message_delta_event(
    stop_reason: Option<StopReason>,
    usage_json: Option<Value>,
) -> StreamEvent {
    let usage = usage_json
        .filter(|usage| usage.is_object())
        .unwrap_or_else(default_anthropic_usage_json);
    StreamEvent::MessageDelta { stop_reason, usage }
}

/// Decoder state for one OpenAI Chat SSE stream (REF-03 / REF-04): each
/// `data:` payload becomes bridge IR [`StreamEvent`]s, which the generator
/// encodes as Anthropic SSE (`bridge::anthropic::encode_stream_event`).
#[derive(Default)]
struct ChatToAnthropicStream {
    message_id: Option<String>,
    current_model: Option<String>,
    next_content_index: u32,
    has_sent_message_start: bool,
    // 某些上游 provider（如 OpenRouter 的 kimi-k2.6）会在 tool_use 后发送多个
    // 带 finish_reason 的 SSE chunk。Anthropic 协议要求每个消息流只能有一个
    // message_delta，重复会导致 Claude Code abort 连接。因此需要：
    // 1) has_emitted_message_delta: 去重，只处理第一个 finish_reason
    // 2) pending_message_delta: 缓存延迟到 [DONE] 发送，确保 usage 完整
    has_emitted_message_delta: bool,
    pending_message_delta: Option<(Option<StopReason>, Option<Value>)>,
    has_sent_message_stop: bool,
    latest_usage: Option<Value>,
    current_non_tool_block_type: Option<&'static str>,
    current_non_tool_block_index: Option<u32>,
    tool_blocks_by_index: HashMap<usize, ToolBlockState>,
    open_tool_block_indices: HashSet<u32>,
}

impl ChatToAnthropicStream {
    /// `data: [DONE]`: flush the cached message_delta and stop the message.
    fn on_done(&mut self, out: &mut Vec<StreamEvent>) {
        log::debug!("[Claude/OpenRouter] <<< OpenAI SSE: [DONE]");

        // 流正常结束，发出缓存的 message_delta（含完整 usage）。
        if let Some((stop_reason, usage_json)) = self.pending_message_delta.take() {
            log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (from pending)");
            out.push(build_message_delta_event(stop_reason, usage_json));
        }

        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_stop");
        out.push(StreamEvent::MessageStop);
        self.has_sent_message_stop = true;
    }

    /// One parsed `chat.completion.chunk`.
    fn on_chunk(&mut self, chunk: &OpenAIStreamChunk, out: &mut Vec<StreamEvent>) {
        log::debug!("[Claude/OpenRouter] <<< SSE chunk received");

        if self.message_id.is_none() && !chunk.id.is_empty() {
            self.message_id = Some(chunk.id.clone());
        }
        if self.current_model.is_none() && !chunk.model.is_empty() {
            self.current_model = Some(chunk.model.clone());
        }

        let chunk_usage_json = chunk.usage.as_ref().map(build_anthropic_usage_json);
        if let Some(usage_json) = &chunk_usage_json {
            self.latest_usage = Some(usage_json.clone());
            if let Some((_, pending_usage)) = self.pending_message_delta.as_mut() {
                *pending_usage = Some(usage_json.clone());
            }
        }

        let Some(choice) = chunk.choices.first() else {
            return;
        };
        if !self.has_sent_message_start {
            out.push(self.message_start(chunk.usage.as_ref()));
            self.has_sent_message_start = true;
        }

        // 处理 reasoning（thinking）
        if let Some(reasoning) = &choice.delta.reasoning {
            self.push_non_tool_delta("thinking", reasoning, out);
        }

        // 处理文本内容
        if let Some(content) = &choice.delta.content {
            if !content.is_empty() {
                self.push_non_tool_delta("text", content, out);
            }
        }

        // 处理工具调用
        if let Some(tool_calls) = &choice.delta.tool_calls {
            if !tool_calls.is_empty() {
                self.close_non_tool_block(out);
                for tool_call in tool_calls {
                    self.on_tool_call_delta(tool_call, out);
                }
            }
        }

        // 处理 finish_reason。
        // 注意：OpenRouter 某些 provider 会发送多个带 finish_reason 的 chunk
        // （第一个 usage 为 null，后续才补全）。此处只做缓存，不立即发送，
        // 等到 [DONE] 或流末尾再统一发出，确保 usage 完整且只发一次。
        if let Some(finish_reason) = &choice.finish_reason {
            self.on_finish_reason(finish_reason, chunk_usage_json, out);
        }
    }

    fn message_start(&self, usage: Option<&Usage>) -> StreamEvent {
        // Build usage with cache tokens if available from first chunk
        let mut start_usage = json!({
            "input_tokens": 0,
            "output_tokens": 0
        });
        if let Some(u) = usage {
            let cached = extract_cache_read_tokens(u).unwrap_or(0);
            let cache_creation = extract_cache_write_tokens(u).unwrap_or(0);
            let input = u
                .prompt_tokens
                .saturating_sub(cached)
                .saturating_sub(cache_creation);
            start_usage["input_tokens"] = json!(input);
            if cached > 0 {
                start_usage["cache_read_input_tokens"] = json!(cached);
            }
            if cache_creation > 0 {
                start_usage["cache_creation_input_tokens"] = json!(cache_creation);
            }
        }

        StreamEvent::MessageStart {
            id: self.message_id.clone().unwrap_or_default(),
            model: self.current_model.clone().unwrap_or_default(),
            usage: start_usage,
        }
    }

    /// Close the open text / thinking block, if any.
    fn close_non_tool_block(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some(index) = self.current_non_tool_block_index.take() {
            out.push(StreamEvent::BlockStop { index });
        }
        self.current_non_tool_block_type = None;
    }

    /// Append to the current `kind` ("thinking" / "text") block, switching
    /// blocks when the kind changes.
    fn push_non_tool_delta(&mut self, kind: &'static str, text: &str, out: &mut Vec<StreamEvent>) {
        if self.current_non_tool_block_type != Some(kind) {
            self.close_non_tool_block(out);
            let index = self.next_content_index;
            self.next_content_index += 1;
            let block = if kind == "thinking" {
                StreamBlock::Thinking { source: None }
            } else {
                StreamBlock::Text
            };
            out.push(StreamEvent::BlockStart { index, block });
            self.current_non_tool_block_type = Some(kind);
            self.current_non_tool_block_index = Some(index);
        }

        if let Some(index) = self.current_non_tool_block_index {
            out.push(if kind == "thinking" {
                StreamEvent::ThinkingDelta {
                    index,
                    thinking: text.to_string(),
                }
            } else {
                StreamEvent::TextDelta {
                    index,
                    text: text.to_string(),
                }
            });
        }
    }

    fn on_tool_call_delta(&mut self, tool_call: &DeltaToolCall, out: &mut Vec<StreamEvent>) {
        let next_content_index = &mut self.next_content_index;
        let state = self
            .tool_blocks_by_index
            .entry(tool_call.index)
            .or_insert_with(|| {
                let index = *next_content_index;
                *next_content_index += 1;
                ToolBlockState {
                    anthropic_index: index,
                    id: String::new(),
                    name: String::new(),
                    started: false,
                    pending_args: String::new(),
                    consecutive_whitespace: 0,
                    aborted: false,
                }
            });

        // 如果此 tool call 已被中止（无限空白 bug），跳过后续处理
        if state.aborted {
            return;
        }

        if let Some(id) = &tool_call.id {
            state.id = id.clone();
        }
        if let Some(function) = &tool_call.function {
            if let Some(name) = &function.name {
                state.name = name.clone();
            }
        }

        let should_start = !state.started && !state.id.is_empty() && !state.name.is_empty();
        if should_start {
            state.started = true;
        }
        let pending_after_start = if should_start && !state.pending_args.is_empty() {
            Some(std::mem::take(&mut state.pending_args))
        } else {
            None
        };
        let args_delta = tool_call
            .function
            .as_ref()
            .and_then(|f| f.arguments.clone());
        let immediate_delta = if let Some(args) = args_delta {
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
        } else {
            None
        };
        let anthropic_index = state.anthropic_index;

        if should_start {
            out.push(StreamEvent::BlockStart {
                index: anthropic_index,
                block: StreamBlock::ToolUse {
                    id: state.id.clone(),
                    name: state.name.clone(),
                    empty_input: false,
                    call: Default::default(),
                },
            });
            self.open_tool_block_indices.insert(anthropic_index);
        }

        for args in [pending_after_start, immediate_delta].into_iter().flatten() {
            out.push(input_json_delta(anthropic_index, &args));
        }
    }

    fn on_finish_reason(
        &mut self,
        finish_reason: &str,
        chunk_usage_json: Option<Value>,
        out: &mut Vec<StreamEvent>,
    ) {
        let stop_reason = map_stop_reason(Some(finish_reason));
        let usage_json = chunk_usage_json.or_else(|| self.latest_usage.clone());

        if self.has_emitted_message_delta {
            // 更新缓存的 message_delta usage（如果有更完整的 usage）
            if let (Some((_, ref mut usage)), Some(uj)) =
                (&mut self.pending_message_delta, usage_json)
            {
                *usage = Some(uj);
            }
            return;
        }
        self.has_emitted_message_delta = true;

        self.close_non_tool_block(out);
        self.start_late_tool_blocks(out);

        if !self.open_tool_block_indices.is_empty() {
            let mut tool_indices: Vec<u32> = self.open_tool_block_indices.iter().copied().collect();
            tool_indices.sort_unstable();
            for index in tool_indices {
                out.push(StreamEvent::BlockStop { index });
            }
            self.open_tool_block_indices.clear();
        }

        // 缓存 message_delta，等到 [DONE] 时发送（以便收集完整的 usage）
        self.pending_message_delta = Some((stop_reason, usage_json));
    }

    /// Late start for blocks that accumulated args before id/name arrived.
    fn start_late_tool_blocks(&mut self, out: &mut Vec<StreamEvent>) {
        let mut late_tool_starts: Vec<(u32, String, String, String)> = Vec::new();
        for (tool_idx, state) in self.tool_blocks_by_index.iter_mut() {
            if state.started {
                continue;
            }
            let has_payload =
                !state.pending_args.is_empty() || !state.id.is_empty() || !state.name.is_empty();
            if !has_payload {
                continue;
            }
            let fallback_id = if state.id.is_empty() {
                format!("tool_call_{tool_idx}")
            } else {
                state.id.clone()
            };
            let fallback_name = if state.name.is_empty() {
                "unknown_tool".to_string()
            } else {
                state.name.clone()
            };
            state.started = true;
            let pending = std::mem::take(&mut state.pending_args);
            late_tool_starts.push((state.anthropic_index, fallback_id, fallback_name, pending));
        }
        late_tool_starts.sort_unstable_by_key(|(index, _, _, _)| *index);
        for (index, id, name, pending) in late_tool_starts {
            out.push(StreamEvent::BlockStart {
                index,
                block: StreamBlock::ToolUse {
                    id,
                    name,
                    empty_input: false,
                    call: Default::default(),
                },
            });
            self.open_tool_block_indices.insert(index);
            if !pending.is_empty() {
                out.push(input_json_delta(index, &pending));
            }
        }
    }

    /// 流自然结束但未收到 [DONE] 时，确保发送缓存的 message_delta 和 message_stop。
    fn finish(&mut self, out: &mut Vec<StreamEvent>) {
        let Some((stop_reason, usage_json)) = self.pending_message_delta.take() else {
            return;
        };
        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (at stream end)");
        out.push(build_message_delta_event(stop_reason, usage_json));

        if !self.has_sent_message_stop {
            log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_stop (at stream end)");
            out.push(StreamEvent::MessageStop);
        }
    }
}

fn input_json_delta(index: u32, partial_json: &str) -> StreamEvent {
    StreamEvent::InputJsonDelta {
        index,
        partial_json: partial_json.to_string(),
    }
}

/// 创建 Anthropic SSE 流（OpenAI Chat Completions SSE → Anthropic SSE）
pub fn create_anthropic_sse_stream<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut codec = Codec::default();
        let mut state = ChatToAnthropicStream::default();
        let mut stream_ended_with_error = false;

        tokio::pin!(stream);

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    codec.push(&bytes);

                    while let Some(block) = codec.next_block() {
                        if block.trim().is_empty() {
                            continue;
                        }

                        let mut out = Vec::new();
                        // Each `data:` line is a payload of its own here.
                        for data in SseFrame::parse(&block).data_lines {
                            let data = data.as_str();
                            if data.trim() == "[DONE]" {
                                state.on_done(&mut out);
                            } else if let Ok(chunk) = serde_json::from_str::<OpenAIStreamChunk>(data) {
                                state.on_chunk(&chunk, &mut out);
                            }
                        }
                        for event in &out {
                            yield Ok(encode_stream_event(event));
                        }
                    }
                }
                Err(e) => {
                    log::error!("Stream error: {e}");
                    stream_ended_with_error = true;
                    yield Ok(encode_stream_event(&StreamEvent::Error {
                        error_type: "stream_error".to_string(),
                        message: format!("Stream error: {e}"),
                    }));
                    break;
                }
            }
        }

        // 若上游已显式报错，则只保留 error 事件，避免把失败伪装成成功完成。
        if !stream_ended_with_error {
            let mut out = Vec::new();
            state.finish(&mut out);
            for event in &out {
                yield Ok(encode_stream_event(event));
            }
        }
    }
}

/// Extract cache_read tokens from Usage, checking both direct field and nested details
fn extract_cache_read_tokens(usage: &Usage) -> Option<u32> {
    // Direct field takes priority (compatible servers)
    if let Some(v) = usage.cache_read_input_tokens {
        return Some(v);
    }
    // OpenAI standard: prompt_tokens_details.cached_tokens
    usage
        .prompt_tokens_details
        .as_ref()
        .map(|d| d.cached_tokens)
        .filter(|&v| v > 0)
}

/// Extract cache-write tokens from direct compatibility fields or OpenAI details.
fn extract_cache_write_tokens(usage: &Usage) -> Option<u32> {
    if let Some(value) = usage.cache_creation_input_tokens {
        return Some(value);
    }
    usage
        .prompt_tokens_details
        .as_ref()
        .map(|details| details.cache_write_tokens)
        .filter(|value| *value > 0)
}

/// 映射停止原因
fn map_stop_reason(finish_reason: Option<&str>) -> Option<StopReason> {
    finish_reason.map(|r| {
        super::bridge_common::openai_finish_reason_to_stop_reason(r, "Claude/OpenRouter streaming")
    })
}

#[cfg(test)]
mod tests;

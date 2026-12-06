//! 流式响应转换模块
//!
//! 实现 OpenAI SSE → Anthropic SSE 格式转换

use super::codex_chat_common::{
    chat_error_type, chat_sse_error, chat_tool_arguments_text, extract_reasoning_from_fields,
    CHAT_SSE_ERROR_FALLBACK_MESSAGE,
};
use crate::proxy::sse::{strip_sse_field, take_sse_block};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde::{Deserialize, Deserializer, Serialize};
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
    /// 缺失或为 null 时为 None（部分上游的收尾 chunk 只带 finish_reason）
    #[serde(default)]
    delta: Option<Delta>,
    /// 假流式中转把完整 chat.completion 包成单个事件，choice 带 message 而非 delta
    #[serde(default)]
    message: Option<Delta>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Delta {
    #[serde(default)]
    content: Option<String>,
    // DeepSeek 使用 reasoning_content，OpenRouter/Kimi 使用 reasoning（字符串或对象），
    // MiMo/OpenRouter 还可能只发 reasoning_details；分字段接收，避免同时出现时
    // serde alias 报 duplicate field 而丢掉整个 chunk。
    #[serde(default)]
    reasoning_content: Option<Value>,
    #[serde(default)]
    reasoning: Option<Value>,
    #[serde(default)]
    reasoning_details: Option<Value>,
    #[serde(default)]
    tool_calls: Option<Vec<DeltaToolCall>>,
}

fn delta_reasoning_text(delta: &Delta) -> Option<String> {
    extract_reasoning_from_fields(
        delta.reasoning_content.as_ref(),
        delta.reasoning.as_ref(),
        delta.reasoning_details.as_ref(),
    )
}

fn delta_is_empty(delta: &Delta) -> bool {
    delta.content.as_deref().is_none_or(str::is_empty)
        && delta.tool_calls.as_ref().is_none_or(Vec::is_empty)
        && delta_reasoning_text(delta).is_none()
}

#[derive(Debug, Deserialize, Serialize)]
struct DeltaToolCall {
    /// 部分中转省略 index，由 resolve_tool_slot 按 id / 位置推断
    #[serde(default)]
    index: Option<usize>,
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
    /// 假流式 message 快照常把 arguments 作 JSON 对象回传；宽松解析，避免整个
    /// chunk 解码失败丢掉整轮回复（C16）
    #[serde(default, deserialize_with = "de_lenient_tool_arguments")]
    arguments: Option<String>,
}

fn de_lenient_tool_arguments<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(chat_tool_arguments_text(&Value::deserialize(deserializer)?))
}

/// OpenAI 流式响应的 usage 信息（完整版）
///
/// 计数字段宽松解析：兼容网关会发 `null`、浮点（`12.0`）或负数，严格的 u32
/// 会让整个 chunk（通常还带 finish_reason）解码失败。
#[derive(Debug, Deserialize)]
struct Usage {
    #[serde(default, deserialize_with = "de_lenient_u32")]
    prompt_tokens: u32,
    #[serde(default, deserialize_with = "de_lenient_u32")]
    completion_tokens: u32,
    #[serde(default)]
    prompt_tokens_details: Option<PromptTokensDetails>,
    /// Some compatible servers return Anthropic-style cache fields directly
    #[serde(default, deserialize_with = "de_lenient_opt_u32")]
    cache_read_input_tokens: Option<u32>,
    #[serde(default, deserialize_with = "de_lenient_opt_u32")]
    cache_creation_input_tokens: Option<u32>,
}

/// Nested token details from OpenAI format
#[derive(Debug, Deserialize)]
struct PromptTokensDetails {
    #[serde(default, deserialize_with = "de_lenient_u32")]
    cached_tokens: u32,
    #[serde(default, deserialize_with = "de_lenient_u32")]
    cache_write_tokens: u32,
}

/// Token counter as u32: integers are clamped to `0..=u32::MAX`, finite
/// floats truncated and clamped; any other JSON value yields `None`.
fn lenient_u32(value: &Value) -> Option<u32> {
    let Value::Number(number) = value else {
        return None;
    };
    if let Some(unsigned) = number.as_u64() {
        return Some(u32::try_from(unsigned).unwrap_or(u32::MAX));
    }
    if let Some(signed) = number.as_i64() {
        return Some(u32::try_from(signed.max(0)).unwrap_or(u32::MAX));
    }
    number
        .as_f64()
        .filter(|float| float.is_finite())
        .map(|float| float.trunc().clamp(0.0, f64::from(u32::MAX)) as u32)
}

fn de_lenient_u32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    Ok(lenient_u32(&Value::deserialize(deserializer)?).unwrap_or(0))
}

fn de_lenient_opt_u32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    Ok(lenient_u32(&Value::deserialize(deserializer)?))
}

#[derive(Debug, Clone)]
struct ToolBlockState {
    anthropic_index: u32,
    id: String,
    name: String,
    started: bool,
    pending_args: String,
    /// 参数中 JSON 字符串外的连续空白 — 用于检测 Copilot 无限换行 bug，
    /// 达到阈值时强制终止流
    ws_scan: JsonWsScan,
}

/// Incremental scan of streamed tool-call arguments (JSON text) tracking the
/// current run of whitespace outside string literals. Inside a string only raw
/// `\n`/`\r` count (never valid there unescaped); any other string content
/// resets the run, so indented code inside a JSON string value is not mistaken
/// for the infinite-whitespace bug.
#[derive(Debug, Default, Clone)]
struct JsonWsScan {
    in_string: bool,
    escape: bool,
    run: usize,
}

fn advance_json_ws_scan(scan: &mut JsonWsScan, fragment: &str) {
    for ch in fragment.chars() {
        if scan.in_string {
            if scan.escape {
                scan.escape = false;
                scan.run = 0;
            } else if ch == '\\' {
                scan.escape = true;
                scan.run = 0;
            } else if ch == '"' {
                scan.in_string = false;
                scan.run = 0;
            } else if ch == '\n' || ch == '\r' {
                scan.run += 1;
            } else {
                scan.run = 0;
            }
        } else if ch.is_whitespace() {
            scan.run += 1;
        } else {
            scan.in_string = ch == '"';
            scan.run = 0;
        }
    }
}

/// 无限空白 bug 的连续空白字符阈值
const INFINITE_WHITESPACE_THRESHOLD: usize = 500;

/// Picks the tool slot (key of `tool_blocks_by_index`) for a Chat tool-call
/// delta. An explicit `index` always wins. Without one: an id already seen
/// reuses its slot, and otherwise the entry opens the next free slot, except
/// that the first entry of a `tool_calls` array (`position` 0) may continue
/// the last touched slot: an id-less entry extends it, a new id claims it if
/// it only holds id-less arguments. Later entries of the same array are
/// always distinct calls.
fn resolve_tool_slot(
    tool_blocks_by_index: &HashMap<usize, ToolBlockState>,
    index: Option<usize>,
    id: Option<&str>,
    position: usize,
    last_touched: Option<usize>,
) -> usize {
    if let Some(index) = index {
        return index;
    }
    let continued = last_touched.filter(|_| position == 0);
    let next_free_slot = || {
        tool_blocks_by_index
            .keys()
            .max()
            .map_or(0, |max| max.saturating_add(1))
    };
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return continued.unwrap_or_else(next_free_slot);
    };
    if let Some((&slot, _)) = tool_blocks_by_index
        .iter()
        .find(|(_, state)| state.id == id)
    {
        return slot;
    }
    continued
        .filter(|slot| {
            tool_blocks_by_index
                .get(slot)
                .is_some_and(|state| state.id.is_empty())
        })
        .unwrap_or_else(next_free_slot)
}

fn build_anthropic_usage_json(usage: &Usage) -> Value {
    // OpenAI prompt_tokens 含缓存，Anthropic input_tokens 不含，需减去 cache_read 与 cache_creation
    // （三桶互斥，恒等 input + cache_read + cache_creation == prompt_tokens）。
    let cached = extract_cache_read_tokens(usage).unwrap_or(0);
    let cache_creation = extract_cache_write_tokens(usage).unwrap_or(0);
    let input_tokens = usage
        .prompt_tokens
        .saturating_sub(cached)
        .saturating_sub(cache_creation);
    let mut usage_json = json!({
        "input_tokens": input_tokens,
        "output_tokens": usage.completion_tokens
    });
    if cached > 0 {
        usage_json["cache_read_input_tokens"] = json!(cached);
    }
    if cache_creation > 0 {
        usage_json["cache_creation_input_tokens"] = json!(cache_creation);
    }
    usage_json
}

fn default_anthropic_usage_json() -> Value {
    json!({
        "input_tokens": 0,
        "output_tokens": 0
    })
}

fn build_message_delta_event(stop_reason: Option<String>, usage_json: Option<Value>) -> Value {
    let usage = usage_json
        .filter(|usage| usage.is_object())
        .unwrap_or_else(default_anthropic_usage_json);

    json!({
        "type": "message_delta",
        "delta": {
            "stop_reason": stop_reason,
            "stop_sequence": null
        },
        "usage": usage
    })
}

fn sse_event_bytes(event: &str, data: &Value) -> Bytes {
    Bytes::from(format!(
        "event: {event}\ndata: {}\n\n",
        serde_json::to_string(data).unwrap_or_default()
    ))
}

fn message_start_bytes(id: &str, model: &str, usage: Value) -> Bytes {
    sse_event_bytes(
        "message_start",
        &json!({
            "type": "message_start",
            "message": {
                "id": id,
                "type": "message",
                "role": "assistant",
                "model": model,
                "usage": usage
            }
        }),
    )
}

fn message_delta_bytes(stop_reason: Option<String>, usage_json: Option<Value>) -> Bytes {
    sse_event_bytes(
        "message_delta",
        &build_message_delta_event(stop_reason, usage_json),
    )
}

fn message_stop_bytes() -> Bytes {
    sse_event_bytes("message_stop", &json!({"type": "message_stop"}))
}

fn content_block_stop_bytes(index: u32) -> Bytes {
    sse_event_bytes(
        "content_block_stop",
        &json!({"type": "content_block_stop", "index": index}),
    )
}

fn anthropic_error_bytes(error_type: &str, message: &str) -> Bytes {
    sse_event_bytes(
        "error",
        &json!({
            "type": "error",
            "error": {"type": error_type, "message": message}
        }),
    )
}

/// Maps an upstream Chat error `type`/`code` onto an Anthropic error type.
fn anthropic_error_type(upstream: Option<&str>) -> &'static str {
    const ANTHROPIC_ERROR_TYPES: [&str; 7] = [
        "invalid_request_error",
        "authentication_error",
        "permission_error",
        "not_found_error",
        "rate_limit_error",
        "api_error",
        "overloaded_error",
    ];

    let upstream = upstream.unwrap_or_default().trim().to_ascii_lowercase();
    if let Some(known) = ANTHROPIC_ERROR_TYPES
        .into_iter()
        .find(|known| *known == upstream)
    {
        return known;
    }
    if upstream.contains("rate_limit") || upstream == "429" {
        "rate_limit_error"
    } else if upstream.contains("overloaded") || matches!(upstream.as_str(), "503" | "529") {
        "overloaded_error"
    } else {
        "api_error"
    }
}

/// Longest prefix of `text` with at most `max_chars` characters.
fn truncate_chars(text: &str, max_chars: usize) -> &str {
    text.char_indices()
        .nth(max_chars)
        .map_or(text, |(end, _)| &text[..end])
}

const ERROR_EXCERPT_MAX_CHARS: usize = 200;

/// Detects an upstream failure in one Chat SSE `data:` payload: an
/// `event: error` block, an `error` carrying a reportable message (the
/// `null`/`{}`/empty-message placeholders some gateways attach to every chunk
/// are ignored) or `finish_reason: "error"`. Returns the message and the
/// upstream error type or code.
fn chat_chunk_error(event_name: Option<&str>, data: &str) -> Option<(String, Option<String>)> {
    let is_error_event = event_name.is_some_and(|name| name.eq_ignore_ascii_case("error"));
    // `"error"` also matches `"finish_reason":"error"`, so ordinary chunks skip parsing.
    if !is_error_event && !data.contains("\"error\"") {
        return None;
    }

    let Ok(chunk) = serde_json::from_str::<Value>(data) else {
        if !is_error_event {
            return None;
        }
        let excerpt = truncate_chars(data.trim(), ERROR_EXCERPT_MAX_CHARS);
        let message = if excerpt.is_empty() {
            CHAT_SSE_ERROR_FALLBACK_MESSAGE
        } else {
            excerpt
        };
        return Some((message.to_string(), None));
    };

    if let Some(error) = chat_sse_error(event_name, &chunk) {
        return Some(error);
    }

    let finish_reason = chunk
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str);
    (finish_reason == Some("error")).then(|| {
        (
            "Upstream stream finished with finish_reason=error".to_string(),
            chunk.get("error").and_then(chat_error_type),
        )
    })
}

/// Closes the open text/thinking block, late-starts tool blocks that buffered
/// arguments before their id/name arrived (fallback id/name, in Anthropic index
/// order) and closes every open tool block.
fn finalize_open_blocks(
    current_non_tool_block_type: &mut Option<&'static str>,
    current_non_tool_block_index: &mut Option<u32>,
    tool_blocks_by_index: &mut HashMap<usize, ToolBlockState>,
    open_tool_block_indices: &mut HashSet<u32>,
) -> Vec<Bytes> {
    let mut events = Vec::new();

    if let Some(index) = current_non_tool_block_index.take() {
        events.push(content_block_stop_bytes(index));
    }
    *current_non_tool_block_type = None;

    let mut late_tool_starts: Vec<(u32, String, String, String)> = Vec::new();
    for (tool_idx, state) in tool_blocks_by_index.iter_mut() {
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
        events.push(sse_event_bytes(
            "content_block_start",
            &json!({
                "type": "content_block_start",
                "index": index,
                "content_block": {
                    "type": "tool_use",
                    "id": id,
                    "name": name
                }
            }),
        ));
        open_tool_block_indices.insert(index);
        if !pending.is_empty() {
            events.push(sse_event_bytes(
                "content_block_delta",
                &json!({
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {
                        "type": "input_json_delta",
                        "partial_json": pending
                    }
                }),
            ));
        }
    }

    let mut tool_indices: Vec<u32> = open_tool_block_indices.drain().collect();
    tool_indices.sort_unstable();
    events.extend(tool_indices.into_iter().map(content_block_stop_bytes));

    events
}

/// 创建 Anthropic SSE 流
pub fn create_anthropic_sse_stream<E: std::error::Error + Send + 'static>(
    stream: impl Stream<Item = Result<Bytes, E>> + Send + 'static,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    async_stream::stream! {
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut message_id = None;
        let mut current_model = None;
        let mut next_content_index: u32 = 0;
        let mut has_sent_message_start = false;
        // 某些上游 provider（如 OpenRouter 的 kimi-k2.6）会在 tool_use 后发送多个
        // 带 finish_reason 的 SSE chunk。Anthropic 协议要求每个消息流只能有一个
        // message_delta，重复会导致 Claude Code abort 连接。因此需要：
        // 1) has_emitted_message_delta: 去重，只处理第一个 finish_reason
        // 2) pending_message_delta: 缓存延迟到 [DONE] 发送，确保 usage 完整
        let mut has_emitted_message_delta = false;
        let mut pending_message_delta: Option<(Option<String>, Option<Value>)> = None;
        let mut has_sent_message_stop = false;
        let mut stream_ended_with_error = false;
        let mut latest_usage: Option<Value> = None;
        let mut current_non_tool_block_type: Option<&'static str> = None;
        let mut current_non_tool_block_index: Option<u32> = None;
        let mut tool_blocks_by_index: HashMap<usize, ToolBlockState> = HashMap::new();
        let mut open_tool_block_indices: HashSet<u32> = HashSet::new();
        let mut last_touched_tool_slot: Option<usize> = None;
        let mut decode_failure_logged = false;

        tokio::pin!(stream);

        'read: while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

                    while let Some(line) = take_sse_block(&mut buffer) {
                        if line.trim().is_empty() {
                            continue;
                        }

                        let event_name = line
                            .lines()
                            .find_map(|l| strip_sse_field(l, "event"))
                            .map(str::trim);

                        for l in line.lines() {
                            if let Some(data) = strip_sse_field(l, "data") {
                                if data.trim() == "[DONE]" {
                                    log::debug!("[Claude/OpenRouter] <<< OpenAI SSE: [DONE]");

                                    // 流正常结束，发出缓存的 message_delta（含完整 usage）。
                                    if let Some((stop_reason, usage_json)) = pending_message_delta.take() {
                                        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (from pending)");
                                        yield Ok(message_delta_bytes(stop_reason, usage_json));
                                    } else if !has_emitted_message_delta {
                                        // [DONE] 前没有 finish_reason：有过 choice 时按正常完成收尾
                                        // （与非流式 fallback 一致），否则视为失败，避免空回合伪装成功。
                                        if !has_sent_message_start {
                                            yield Ok(anthropic_error_bytes(
                                                "api_error",
                                                "Upstream Chat Completions stream ended without any choices",
                                            ));
                                            stream_ended_with_error = true;
                                            break 'read;
                                        }
                                        for event in finalize_open_blocks(
                                            &mut current_non_tool_block_type,
                                            &mut current_non_tool_block_index,
                                            &mut tool_blocks_by_index,
                                            &mut open_tool_block_indices,
                                        ) {
                                            yield Ok(event);
                                        }
                                        let stop_reason = if tool_blocks_by_index.values().any(|state| state.started) {
                                            "tool_use"
                                        } else {
                                            "end_turn"
                                        };
                                        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (at [DONE] without finish_reason)");
                                        yield Ok(message_delta_bytes(Some(stop_reason.to_string()), latest_usage.clone()));
                                        has_emitted_message_delta = true;
                                    }

                                    if !has_sent_message_stop {
                                        log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_stop");
                                        yield Ok(message_stop_bytes());
                                        has_sent_message_stop = true;
                                    }
                                    continue;
                                }

                                if let Some((message, upstream_type)) = chat_chunk_error(event_name, data) {
                                    let error_type = anthropic_error_type(upstream_type.as_deref());
                                    log::warn!("[Claude/OpenRouter] Upstream error in Chat SSE stream ({error_type}): {message}");
                                    yield Ok(anthropic_error_bytes(error_type, &message));
                                    stream_ended_with_error = true;
                                    break 'read;
                                }

                                let parsed = serde_json::from_str::<OpenAIStreamChunk>(data);
                                if let Err(err) = &parsed {
                                    if !data.trim().is_empty() {
                                        let excerpt = truncate_chars(data, ERROR_EXCERPT_MAX_CHARS);
                                        if decode_failure_logged {
                                            log::debug!("[Claude/OpenRouter] Skipping undecodable Chat SSE chunk ({err}): {excerpt}");
                                        } else {
                                            log::warn!("[Claude/OpenRouter] Skipping undecodable Chat SSE chunk ({err}): {excerpt}");
                                            decode_failure_logged = true;
                                        }
                                    }
                                }
                                if let Ok(chunk) = parsed {
                                    log::debug!("[Claude/OpenRouter] <<< SSE chunk received");

                                    if message_id.is_none() && !chunk.id.is_empty() {
                                        message_id = Some(chunk.id.clone());
                                    }
                                    if current_model.is_none() && !chunk.model.is_empty() {
                                        current_model = Some(chunk.model.clone());
                                    }

                                    let chunk_usage_json =
                                        chunk.usage.as_ref().map(build_anthropic_usage_json);
                                    if let Some(usage_json) = &chunk_usage_json {
                                        latest_usage = Some(usage_json.clone());
                                        if let Some((_, pending_usage)) = pending_message_delta.as_mut() {
                                            *pending_usage = Some(usage_json.clone());
                                        }
                                    }

                                    if let Some(choice) = chunk.choices.first() {
                                        if !has_sent_message_start {
                                            // Build usage with cache tokens if available from first chunk
                                            let mut start_usage = json!({
                                                "input_tokens": 0,
                                                "output_tokens": 0
                                            });
                                            if let Some(u) = &chunk.usage {
                                                let cached = extract_cache_read_tokens(u).unwrap_or(0);
                                                let cache_creation =
                                                    extract_cache_write_tokens(u).unwrap_or(0);
                                                let input = u
                                                    .prompt_tokens
                                                    .saturating_sub(cached)
                                                    .saturating_sub(cache_creation);
                                                start_usage["input_tokens"] = json!(input);
                                                if cached > 0 {
                                                    start_usage["cache_read_input_tokens"] = json!(cached);
                                                }
                                                if cache_creation > 0 {
                                                    start_usage["cache_creation_input_tokens"] =
                                                        json!(cache_creation);
                                                }
                                            }

                                            yield Ok(message_start_bytes(
                                                message_id.as_deref().unwrap_or_default(),
                                                current_model.as_deref().unwrap_or_default(),
                                                start_usage,
                                            ));
                                            has_sent_message_start = true;
                                        }

                                        // 有效增量：优先 delta；delta 缺失/为空且本轮尚未输出任何块时，
                                        // 把假流式中转的 message 快照当作唯一增量。已输出增量后到达的
                                        // 快照会被忽略（流式无法撤回已发出的内容）。
                                        let use_message_snapshot = next_content_index == 0
                                            && choice.message.is_some()
                                            && choice.delta.as_ref().is_none_or(delta_is_empty);
                                        let empty_delta = Delta::default();
                                        let delta = if use_message_snapshot {
                                            choice.message.as_ref()
                                        } else {
                                            choice.delta.as_ref()
                                        }
                                        .unwrap_or(&empty_delta);

                                        // 处理 reasoning（thinking）
                                        if let Some(reasoning) = delta_reasoning_text(delta) {
                                            if current_non_tool_block_type != Some("thinking") {
                                                if let Some(index) = current_non_tool_block_index.take() {
                                                    let event = json!({
                                                        "type": "content_block_stop",
                                                        "index": index
                                                    });
                                                    let sse_data = format!("event: content_block_stop\ndata: {}\n\n",
                                                        serde_json::to_string(&event).unwrap_or_default());
                                                    yield Ok(Bytes::from(sse_data));
                                                }
                                                let index = next_content_index;
                                                next_content_index += 1;
                                                let event = json!({
                                                    "type": "content_block_start",
                                                    "index": index,
                                                    "content_block": {
                                                        "type": "thinking",
                                                        "thinking": ""
                                                    }
                                                });
                                                let sse_data = format!("event: content_block_start\ndata: {}\n\n",
                                                    serde_json::to_string(&event).unwrap_or_default());
                                                yield Ok(Bytes::from(sse_data));
                                                current_non_tool_block_type = Some("thinking");
                                                current_non_tool_block_index = Some(index);
                                            }

                                            if let Some(index) = current_non_tool_block_index {
                                                let event = json!({
                                                    "type": "content_block_delta",
                                                    "index": index,
                                                    "delta": {
                                                        "type": "thinking_delta",
                                                        "thinking": reasoning
                                                    }
                                                });
                                                let sse_data = format!("event: content_block_delta\ndata: {}\n\n",
                                                    serde_json::to_string(&event).unwrap_or_default());
                                                yield Ok(Bytes::from(sse_data));
                                            }
                                        }

                                        // 处理文本内容
                                        if let Some(content) = &delta.content {
                                            if !content.is_empty() {
                                                if current_non_tool_block_type != Some("text") {
                                                    if let Some(index) = current_non_tool_block_index.take() {
                                                        let event = json!({
                                                            "type": "content_block_stop",
                                                            "index": index
                                                        });
                                                        let sse_data = format!("event: content_block_stop\ndata: {}\n\n",
                                                            serde_json::to_string(&event).unwrap_or_default());
                                                        yield Ok(Bytes::from(sse_data));
                                                    }

                                                    let index = next_content_index;
                                                    next_content_index += 1;
                                                    let event = json!({
                                                        "type": "content_block_start",
                                                        "index": index,
                                                        "content_block": {
                                                            "type": "text",
                                                            "text": ""
                                                        }
                                                    });
                                                    let sse_data = format!("event: content_block_start\ndata: {}\n\n",
                                                        serde_json::to_string(&event).unwrap_or_default());
                                                    yield Ok(Bytes::from(sse_data));
                                                    current_non_tool_block_type = Some("text");
                                                    current_non_tool_block_index = Some(index);
                                                }

                                                if let Some(index) = current_non_tool_block_index {
                                                    let event = json!({
                                                        "type": "content_block_delta",
                                                        "index": index,
                                                        "delta": {
                                                            "type": "text_delta",
                                                            "text": content
                                                        }
                                                    });
                                                    let sse_data = format!("event: content_block_delta\ndata: {}\n\n",
                                                        serde_json::to_string(&event).unwrap_or_default());
                                                    yield Ok(Bytes::from(sse_data));
                                                }
                                            }
                                        }

                                        // 处理工具调用
                                        if let Some(tool_calls) = &delta.tool_calls {
                                            if !tool_calls.is_empty() {
                                                if let Some(index) = current_non_tool_block_index.take() {
                                                    let event = json!({
                                                        "type": "content_block_stop",
                                                        "index": index
                                                    });
                                                    let sse_data = format!("event: content_block_stop\ndata: {}\n\n",
                                                        serde_json::to_string(&event).unwrap_or_default());
                                                    yield Ok(Bytes::from(sse_data));
                                                }
                                                current_non_tool_block_type = None;

                                                for (position, tool_call) in tool_calls.iter().enumerate() {
                                                    let slot = resolve_tool_slot(
                                                        &tool_blocks_by_index,
                                                        tool_call.index,
                                                        tool_call.id.as_deref(),
                                                        position,
                                                        if use_message_snapshot { None } else { last_touched_tool_slot },
                                                    );
                                                    last_touched_tool_slot = Some(slot);
                                                    let (
                                                        anthropic_index,
                                                        id,
                                                        name,
                                                        should_start,
                                                        pending_after_start,
                                                        immediate_delta,
                                                        whitespace_runaway,
                                                    ) = {
                                                        let state = tool_blocks_by_index
                                                            .entry(slot)
                                                            .or_insert_with(|| {
                                                                let index = next_content_index;
                                                                next_content_index += 1;
                                                                ToolBlockState {
                                                                    anthropic_index: index,
                                                                    id: String::new(),
                                                                    name: String::new(),
                                                                    started: false,
                                                                    pending_args: String::new(),
                                                                    ws_scan: JsonWsScan::default(),
                                                                }
                                                            });

                                                        if let Some(id) = tool_call.id.as_deref().filter(|id| !id.is_empty()) {
                                                            state.id = id.to_string();
                                                        }
                                                        if let Some(function) = &tool_call.function {
                                                            if let Some(name) = function.name.as_deref().filter(|name| !name.is_empty()) {
                                                                state.name = name.to_string();
                                                            }
                                                        }

                                                        let should_start =
                                                            !state.started
                                                                && !state.id.is_empty()
                                                                && !state.name.is_empty();
                                                        if should_start {
                                                            state.started = true;
                                                        }
                                                        let pending_after_start = if should_start
                                                            && !state.pending_args.is_empty()
                                                        {
                                                            Some(std::mem::take(&mut state.pending_args))
                                                        } else {
                                                            None
                                                        };
                                                        let args_delta = tool_call
                                                            .function
                                                            .as_ref()
                                                            .and_then(|f| f.arguments.clone());
                                                        let mut whitespace_runaway = false;
                                                        let immediate_delta = if let Some(args) = args_delta {
                                                            // 无限空白 bug 检测：跟踪 JSON 字符串外的连续空白
                                                            advance_json_ws_scan(&mut state.ws_scan, &args);
                                                            if state.ws_scan.run >= INFINITE_WHITESPACE_THRESHOLD {
                                                                whitespace_runaway = true;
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
                                                        (
                                                            state.anthropic_index,
                                                            state.id.clone(),
                                                            state.name.clone(),
                                                            should_start,
                                                            pending_after_start,
                                                            immediate_delta,
                                                            whitespace_runaway,
                                                        )
                                                    };

                                                    if should_start {
                                                        let event = json!({
                                                            "type": "content_block_start",
                                                            "index": anthropic_index,
                                                            "content_block": {
                                                                "type": "tool_use",
                                                                "id": id,
                                                                "name": name
                                                            }
                                                        });
                                                        let sse_data = format!("event: content_block_start\ndata: {}\n\n",
                                                            serde_json::to_string(&event).unwrap_or_default());
                                                        yield Ok(Bytes::from(sse_data));
                                                        open_tool_block_indices.insert(anthropic_index);
                                                    }

                                                    if let Some(args) = pending_after_start {
                                                        let event = json!({
                                                            "type": "content_block_delta",
                                                            "index": anthropic_index,
                                                            "delta": {
                                                                "type": "input_json_delta",
                                                                "partial_json": args
                                                            }
                                                        });
                                                        let sse_data = format!("event: content_block_delta\ndata: {}\n\n",
                                                            serde_json::to_string(&event).unwrap_or_default());
                                                        yield Ok(Bytes::from(sse_data));
                                                    }

                                                    if let Some(args) = immediate_delta {
                                                        let event = json!({
                                                            "type": "content_block_delta",
                                                            "index": anthropic_index,
                                                            "delta": {
                                                                "type": "input_json_delta",
                                                                "partial_json": args
                                                            }
                                                        });
                                                        let sse_data = format!("event: content_block_delta\ndata: {}\n\n",
                                                            serde_json::to_string(&event).unwrap_or_default());
                                                        yield Ok(Bytes::from(sse_data));
                                                    }

                                                    // 上游陷入无限空白输出时立即结束整个流并释放上游连接，
                                                    // 而不是继续消费空白直到 max_tokens。
                                                    if whitespace_runaway {
                                                        log::warn!("[Copilot] 检测到无限空白 bug (tool: {name}), 终止流");
                                                        for event in finalize_open_blocks(
                                                            &mut current_non_tool_block_type,
                                                            &mut current_non_tool_block_index,
                                                            &mut tool_blocks_by_index,
                                                            &mut open_tool_block_indices,
                                                        ) {
                                                            yield Ok(event);
                                                        }
                                                        if !has_sent_message_stop {
                                                            yield Ok(message_delta_bytes(Some("tool_use".to_string()), latest_usage.clone()));
                                                            yield Ok(message_stop_bytes());
                                                        }
                                                        // 终止事件已发出：清空缓存，流末尾不再补发 message_delta/message_stop
                                                        pending_message_delta = None;
                                                        has_sent_message_stop = true;
                                                        break 'read;
                                                    }
                                                }
                                            }
                                        }

                                        // 处理 finish_reason。
                                        // 注意：OpenRouter 某些 provider 会发送多个带 finish_reason 的 chunk
                                        // （第一个 usage 为 null，后续才补全）。此处只做缓存，不立即发送，
                                        // 等到 [DONE] 或流末尾再统一发出，确保 usage 完整且只发一次。
                                        if let Some(finish_reason) = &choice.finish_reason {
                                            let stop_reason = map_stop_reason(Some(finish_reason));
                                            let usage_json =
                                                chunk_usage_json.clone().or_else(|| latest_usage.clone());

                                            if has_emitted_message_delta {
                                                // 更新缓存的 message_delta usage（如果有更完整的 usage）
                                                if let (Some((_, ref mut usage)), Some(uj)) = (&mut pending_message_delta, usage_json) {
                                                    *usage = Some(uj);
                                                }
                                                continue;
                                            }
                                            has_emitted_message_delta = true;

                                            for event in finalize_open_blocks(
                                                &mut current_non_tool_block_type,
                                                &mut current_non_tool_block_index,
                                                &mut tool_blocks_by_index,
                                                &mut open_tool_block_indices,
                                            ) {
                                                yield Ok(event);
                                            }

                                            // 缓存 message_delta，等到 [DONE] 时发送（以便收集完整的 usage）
                                            pending_message_delta = Some((stop_reason, usage_json));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    log::error!("Stream error: {e}");
                    stream_ended_with_error = true;
                    let error_event = json!({
                        "type": "error",
                        "error": {
                            "type": "stream_error",
                            "message": format!("Stream error: {e}")
                        }
                    });
                    let sse_data = format!("event: error\ndata: {}\n\n",
                        serde_json::to_string(&error_event).unwrap_or_default());
                    yield Ok(Bytes::from(sse_data));
                    break;
                }
            }
        }

        // 流自然结束但未收到 [DONE] 时，确保发送缓存的 message_delta 和 message_stop。
        // 若上游已显式报错，则只保留 error 事件，避免把失败伪装成成功完成。
        if !stream_ended_with_error {
            let emitted_pending_message_delta = if let Some((stop_reason, usage_json)) =
                pending_message_delta.take()
            {
                let event = build_message_delta_event(stop_reason, usage_json);
                let sse_data = format!("event: message_delta\ndata: {}\n\n",
                    serde_json::to_string(&event).unwrap_or_default());
                log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_delta (at stream end)");
                yield Ok(Bytes::from(sse_data));
                true
            } else {
                false
            };

            if emitted_pending_message_delta && !has_sent_message_stop {
                let event = json!({"type": "message_stop"});
                let sse_data = format!("event: message_stop\ndata: {}\n\n",
                    serde_json::to_string(&event).unwrap_or_default());
                log::debug!("[Claude/OpenRouter] >>> Anthropic SSE: message_stop (at stream end)");
                yield Ok(Bytes::from(sse_data));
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
fn map_stop_reason(finish_reason: Option<&str>) -> Option<String> {
    finish_reason.map(|r| {
        match r {
            "tool_calls" | "function_call" => "tool_use",
            "stop" => "end_turn",
            "length" => "max_tokens",
            "content_filter" => "end_turn",
            other => {
                log::warn!("[Claude/OpenRouter] Unknown finish_reason in streaming: {other}");
                "end_turn"
            }
        }
        .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream;
    use futures::StreamExt;
    use serde_json::Value;
    use std::collections::HashMap;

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

    fn count_events(events: &[Value], kind: &str) -> usize {
        events
            .iter()
            .filter(|event| event_type(event) == Some(kind))
            .count()
    }

    /// Asserts the stream ended with exactly one Anthropic error event and no
    /// success terminal events, returning `(error.type, error.message)`.
    fn assert_single_error_terminal(events: &[Value]) -> (String, String) {
        assert_eq!(count_events(events, "error"), 1, "{events:?}");
        assert_eq!(count_events(events, "message_delta"), 0, "{events:?}");
        assert_eq!(count_events(events, "message_stop"), 0, "{events:?}");
        let error = events.last().expect("events");
        assert_eq!(event_type(error), Some("error"), "{events:?}");
        (
            error["error"]["type"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            error["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }

    fn streamed_text(events: &[Value]) -> String {
        events
            .iter()
            .filter(|event| {
                event.pointer("/delta/type").and_then(|v| v.as_str()) == Some("text_delta")
            })
            .filter_map(|event| event.pointer("/delta/text").and_then(|v| v.as_str()))
            .collect()
    }

    #[test]
    fn test_anthropic_error_type_mapping() {
        for (upstream, expected) in [
            (None, "api_error"),
            (Some(""), "api_error"),
            (Some("server_error"), "api_error"),
            (Some("invalid_request_error"), "invalid_request_error"),
            (Some("authentication_error"), "authentication_error"),
            (Some("permission_error"), "permission_error"),
            (Some("not_found_error"), "not_found_error"),
            (Some("rate_limit_error"), "rate_limit_error"),
            (Some("api_error"), "api_error"),
            (Some("overloaded_error"), "overloaded_error"),
            (Some("rate_limit_exceeded"), "rate_limit_error"),
            (Some("429"), "rate_limit_error"),
            (Some("model_overloaded"), "overloaded_error"),
            (Some("503"), "overloaded_error"),
            (Some("529"), "overloaded_error"),
            (Some("500"), "api_error"),
        ] {
            assert_eq!(anthropic_error_type(upstream), expected, "{upstream:?}");
        }
    }

    #[tokio::test]
    async fn test_data_only_error_chunk_emits_error_event() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_err\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"error\":{\"message\":\"boom\"}}\n\n",
            "data: {\"id\":\"chatcmpl_err\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(streamed_text(&events), "partial");
        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "api_error");
        assert_eq!(message, "boom");
    }

    #[tokio::test]
    async fn test_finish_reason_error_emits_error_event() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_err\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_err\",\"error\":{\"code\":429,\"message\":\"slow down\"},\"choices\":[{\"delta\":{\"content\":\"\"},\"finish_reason\":\"error\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "rate_limit_error");
        assert_eq!(message, "slow down");
    }

    #[tokio::test]
    async fn test_finish_reason_error_without_error_object() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_err\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_err\",\"choices\":[{\"delta\":{},\"finish_reason\":\"error\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "api_error");
        assert!(message.contains("finish_reason=error"), "{message}");
    }

    #[tokio::test]
    async fn test_named_error_event_without_error_key_emits_error_event() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_err\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            "event: error\n",
            "data: {\"message\":\"insufficient_user_quota\",\"code\":429}\n\n",
            "data: [DONE]\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "rate_limit_error");
        assert_eq!(message, "insufficient_user_quota");

        let input = concat!(
            "event: error\n",
            "data: {\"error\":{\"type\":\"overloaded_error\",\"message\":\"x\"}}\n\n"
        );
        let events = collect_anthropic_events(input).await;
        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "overloaded_error");
        assert_eq!(message, "x");
    }

    #[tokio::test]
    async fn test_named_error_event_with_non_json_data_uses_raw_text() {
        let long_tail = "é".repeat(300);
        let input = format!("event: error\ndata: upstream gateway timeout {long_tail}\n\n");

        let events = collect_anthropic_events(&input).await;

        let (error_type, message) = assert_single_error_terminal(&events);
        assert_eq!(error_type, "api_error");
        assert!(message.starts_with("upstream gateway timeout "));
        assert_eq!(message.chars().count(), 200);
    }

    #[tokio::test]
    async fn test_error_placeholders_do_not_abort_stream() {
        for placeholder in ["null", "{}", "{\"message\":\"\"}"] {
            let input = format!(
                concat!(
                    "data: {{\"id\":\"chatcmpl_ph\",\"model\":\"gpt-4o\",\"error\":{p},\"choices\":[{{\"delta\":{{\"content\":\"Hel\"}}}}]}}\n\n",
                    "data: {{\"id\":\"chatcmpl_ph\",\"model\":\"gpt-4o\",\"error\":{p},\"choices\":[{{\"delta\":{{\"content\":\"lo\"}}}}]}}\n\n",
                    "data: {{\"id\":\"chatcmpl_ph\",\"model\":\"gpt-4o\",\"error\":{p},\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n",
                    "data: [DONE]\n\n"
                ),
                p = placeholder
            );

            let events = collect_anthropic_events(&input).await;

            assert_eq!(
                count_events(&events, "error"),
                0,
                "{placeholder}: {events:?}"
            );
            assert_eq!(streamed_text(&events), "Hello", "{placeholder}");
            assert_eq!(count_events(&events, "message_delta"), 1, "{placeholder}");
            assert_eq!(
                events.last().and_then(|event| event_type(event)),
                Some("message_stop"),
                "{placeholder}"
            );
        }
    }

    #[tokio::test]
    async fn test_done_without_finish_reason_closes_text_block() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_nf\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_nf\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"lo\"}}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let kinds: Vec<&str> = events.iter().filter_map(event_type).collect();
        assert_eq!(
            kinds,
            vec![
                "message_start",
                "content_block_start",
                "content_block_delta",
                "content_block_delta",
                "content_block_stop",
                "message_delta",
                "message_stop",
            ]
        );
        let message_delta = &events[5];
        assert_eq!(message_delta["delta"]["stop_reason"], "end_turn");
        assert_eq!(message_delta["usage"]["input_tokens"], 7);
        assert_eq!(message_delta["usage"]["output_tokens"], 2);
    }

    #[tokio::test]
    async fn test_done_without_finish_reason_after_tool_calls_uses_tool_use() {
        let input = concat!(
            "data: {\"id\":\"chatcmpl_nft\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"content\":\"Let me check.\"}}]}\n\n",
            "data: {\"id\":\"chatcmpl_nft\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_0\",\"type\":\"function\",\"function\":{\"name\":\"first\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"id\":\"chatcmpl_nft\",\"model\":\"gpt-4o\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"function\":{\"arguments\":\"{\\\"a\\\":1}\"}}]}}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        let started: Vec<u64> = events
            .iter()
            .filter(|event| event_type(event) == Some("content_block_start"))
            .filter_map(|event| event["index"].as_u64())
            .collect();
        let mut stopped: Vec<u64> = events
            .iter()
            .filter(|event| event_type(event) == Some("content_block_stop"))
            .filter_map(|event| event["index"].as_u64())
            .collect();
        stopped.sort_unstable();
        assert_eq!(started, vec![0, 1, 2]);
        assert_eq!(stopped, vec![0, 1, 2]);

        let late_start = events
            .iter()
            .find(|event| event_type(event) == Some("content_block_start") && event["index"] == 2)
            .unwrap();
        assert_eq!(late_start["content_block"]["id"], "tool_call_1");

        assert_eq!(count_events(&events, "message_delta"), 1);
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .unwrap();
        assert_eq!(message_delta["delta"]["stop_reason"], "tool_use");
        assert_eq!(
            events.last().and_then(|event| event_type(event)),
            Some("message_stop")
        );
    }

    #[tokio::test]
    async fn test_choiceless_done_emits_error() {
        for input in [
            "data: [DONE]\n\n",
            concat!(
                "data: {\"id\":\"chatcmpl_u\",\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":0}}\n\n",
                "data: [DONE]\n\n"
            ),
        ] {
            let events = collect_anthropic_events(input).await;

            let (error_type, message) = assert_single_error_terminal(&events);
            assert_eq!(error_type, "api_error");
            assert!(message.contains("without any choices"), "{message}");
            assert_eq!(count_events(&events, "message_start"), 0);
        }
    }

    /// `(id, name, concatenated partial_json)` per tool_use block, in start order.
    fn tool_uses(events: &[Value]) -> Vec<(String, String, String)> {
        events
            .iter()
            .filter(|event| {
                event_type(event) == Some("content_block_start")
                    && event
                        .pointer("/content_block/type")
                        .and_then(|v| v.as_str())
                        == Some("tool_use")
            })
            .map(|start| {
                let index = start["index"].as_u64();
                let args: String = events
                    .iter()
                    .filter(|event| {
                        event_type(event) == Some("content_block_delta")
                            && event["index"].as_u64() == index
                    })
                    .filter_map(|event| {
                        event
                            .pointer("/delta/partial_json")
                            .and_then(|v| v.as_str())
                    })
                    .collect();
                (
                    start["content_block"]["id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    start["content_block"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    args,
                )
            })
            .collect()
    }

    fn thinking_text(events: &[Value]) -> String {
        events
            .iter()
            .filter(|event| {
                event.pointer("/delta/type").and_then(|v| v.as_str()) == Some("thinking_delta")
            })
            .filter_map(|event| event.pointer("/delta/thinking").and_then(|v| v.as_str()))
            .collect()
    }

    fn block_start_types(events: &[Value]) -> Vec<&str> {
        events
            .iter()
            .filter(|event| event_type(event) == Some("content_block_start"))
            .filter_map(|event| {
                event
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
            })
            .collect()
    }

    fn only_stop_reason(events: &[Value]) -> Option<&str> {
        let deltas: Vec<&Value> = events
            .iter()
            .filter(|event| event_type(event) == Some("message_delta"))
            .collect();
        assert_eq!(deltas.len(), 1, "{events:?}");
        assert_eq!(
            events.last().and_then(|event| event_type(event)),
            Some("message_stop"),
            "{events:?}"
        );
        deltas[0]
            .pointer("/delta/stop_reason")
            .and_then(|v| v.as_str())
    }

    #[tokio::test]
    async fn test_tool_call_without_index() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"\\\"a.txt\\\"}\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(
            tool_uses(&events),
            vec![(
                "call_a".to_string(),
                "read".to_string(),
                "{\"path\":\"a.txt\"}".to_string()
            )]
        );
        assert_eq!(only_stop_reason(&events), Some("tool_use"));
    }

    #[tokio::test]
    async fn test_two_index_less_tool_calls_by_id() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_a\",\"function\":{\"name\":\"first\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"{\\\"a\\\":1}\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_b\",\"function\":{\"name\":\"second\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"call_b\",\"function\":{\"arguments\":\"{\\\"b\\\":2}\"}}]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(
            tool_uses(&events),
            vec![
                (
                    "call_a".to_string(),
                    "first".to_string(),
                    "{\"a\":1}".to_string()
                ),
                (
                    "call_b".to_string(),
                    "second".to_string(),
                    "{\"b\":2}".to_string()
                ),
            ]
        );
    }

    #[tokio::test]
    async fn test_index_less_tool_calls_in_one_delta_stay_separate() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[",
            "{\"id\":\"\",\"function\":{\"name\":\"first\",\"arguments\":\"{\\\"a\\\":1}\"}},",
            "{\"id\":\"\",\"function\":{\"name\":\"second\",\"arguments\":\"{\\\"b\\\":2}\"}}",
            "]}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"function\":{\"arguments\":\"\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(
            tool_uses(&events),
            vec![
                (
                    "tool_call_0".to_string(),
                    "first".to_string(),
                    "{\"a\":1}".to_string()
                ),
                (
                    "tool_call_1".to_string(),
                    "second".to_string(),
                    "{\"b\":2}".to_string()
                ),
            ]
        );
        assert_eq!(only_stop_reason(&events), Some("tool_use"));
    }

    #[test]
    fn test_resolve_tool_slot() {
        fn state(id: &str) -> ToolBlockState {
            ToolBlockState {
                anthropic_index: 0,
                id: id.to_string(),
                name: String::new(),
                started: false,
                pending_args: String::new(),
                ws_scan: JsonWsScan::default(),
            }
        }

        let empty = HashMap::new();
        assert_eq!(resolve_tool_slot(&empty, Some(3), Some("x"), 0, Some(1)), 3);
        assert_eq!(resolve_tool_slot(&empty, None, Some("x"), 2, None), 0);
        assert_eq!(resolve_tool_slot(&empty, None, None, 0, None), 0);
        assert_eq!(resolve_tool_slot(&empty, None, Some(""), 1, None), 0);

        let slots = HashMap::from([(0, state("call_a")), (4, state("call_b"))]);
        assert_eq!(
            resolve_tool_slot(&slots, None, Some("call_b"), 0, Some(0)),
            4
        );
        assert_eq!(
            resolve_tool_slot(&slots, None, Some("call_b"), 1, Some(0)),
            4
        );
        assert_eq!(
            resolve_tool_slot(&slots, None, Some("call_c"), 0, Some(4)),
            5
        );
        assert_eq!(resolve_tool_slot(&slots, None, None, 0, Some(4)), 4);
        // Later entries of one tool_calls array are distinct calls, never
        // continuations of the last touched slot.
        assert_eq!(resolve_tool_slot(&slots, None, None, 1, Some(4)), 5);
        assert_eq!(resolve_tool_slot(&slots, None, None, 1, None), 5);

        let id_less = HashMap::from([(0, state(""))]);
        assert_eq!(
            resolve_tool_slot(&id_less, None, Some("call_a"), 0, Some(0)),
            0
        );
        assert_eq!(
            resolve_tool_slot(&id_less, None, Some("call_a"), 0, None),
            1
        );
        assert_eq!(
            resolve_tool_slot(&id_less, None, Some("call_a"), 1, Some(0)),
            1
        );

        let huge = HashMap::from([(usize::MAX, state("call_a"))]);
        assert_eq!(
            resolve_tool_slot(&huge, None, Some("call_b"), 0, None),
            usize::MAX
        );
    }

    #[tokio::test]
    async fn test_choice_without_delta_finishes() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"index\":0,\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(streamed_text(&events), "hi");
        assert_eq!(only_stop_reason(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn test_null_delta_finishes() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":null,\"finish_reason\":\"length\"}]}\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(streamed_text(&events), "hi");
        assert_eq!(only_stop_reason(&events), Some("max_tokens"));
    }

    #[tokio::test]
    async fn test_message_shaped_chunk_streams_full_answer() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\"full answer\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(block_start_types(&events), vec!["text"]);
        assert_eq!(streamed_text(&events), "full answer");
        assert_eq!(only_stop_reason(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn test_message_shaped_chunk_with_empty_delta_and_tool_calls() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"message\":{\"role\":\"assistant\",\"content\":null,\"reasoning_content\":\"plan\",\"tool_calls\":[",
            "{\"id\":\"call_a\",\"type\":\"function\",\"function\":{\"name\":\"first\",\"arguments\":\"{}\"}},",
            "{\"id\":\"call_b\",\"type\":\"function\",\"function\":{\"name\":\"second\",\"arguments\":\"{\\\"x\\\":1}\"}}",
            "]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(thinking_text(&events), "plan");
        assert_eq!(
            tool_uses(&events),
            vec![
                ("call_a".to_string(), "first".to_string(), "{}".to_string()),
                (
                    "call_b".to_string(),
                    "second".to_string(),
                    "{\"x\":1}".to_string()
                ),
            ]
        );
        assert_eq!(only_stop_reason(&events), Some("tool_use"));
    }

    #[tokio::test]
    async fn test_message_snapshot_object_form_tool_arguments() {
        let input = concat!(
            "data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":\"checking\",\"tool_calls\":[{\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"get_weather\",\"arguments\":{\"city\":\"SF\"}}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(count_events(&events, "error"), 0, "{events:?}");
        assert_eq!(block_start_types(&events), vec!["text", "tool_use"]);
        assert_eq!(streamed_text(&events), "checking");
        assert_eq!(
            tool_uses(&events),
            vec![(
                "call_1".to_string(),
                "get_weather".to_string(),
                "{\"city\":\"SF\"}".to_string()
            )]
        );
        assert_eq!(only_stop_reason(&events), Some("tool_use"));
    }

    #[tokio::test]
    async fn test_message_snapshot_after_deltas_ignored() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"full \"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"answer\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{},\"message\":{\"role\":\"assistant\",\"content\":\"full answer\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(block_start_types(&events), vec!["text"]);
        assert_eq!(streamed_text(&events), "full answer");
        assert_eq!(only_stop_reason(&events), Some("end_turn"));
    }

    #[tokio::test]
    async fn test_reasoning_and_reasoning_content_both_present() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning\":null,\"reasoning_content\":\"x\",\"content\":\"answer\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(block_start_types(&events), vec!["thinking", "text"]);
        assert_eq!(thinking_text(&events), "x");
        assert_eq!(streamed_text(&events), "answer");
    }

    #[tokio::test]
    async fn test_reasoning_object_and_details() {
        for delta in [
            "{\"reasoning\":{\"content\":\"x\"}}",
            "{\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"x\"}]}",
        ] {
            let input = format!(
                concat!(
                    "data: {{\"id\":\"c\",\"model\":\"m\",\"choices\":[{{\"delta\":{delta}}}]}}\n\n",
                    "data: {{\"id\":\"c\",\"model\":\"m\",\"choices\":[{{\"delta\":{{\"content\":\"done\"}},\"finish_reason\":\"stop\"}}]}}\n\n",
                    "data: [DONE]\n\n"
                ),
                delta = delta
            );

            let events = collect_anthropic_events(&input).await;

            assert_eq!(
                block_start_types(&events),
                vec!["thinking", "text"],
                "{delta}"
            );
            assert_eq!(thinking_text(&events), "x", "{delta}");
            assert_eq!(streamed_text(&events), "done", "{delta}");
        }
    }

    #[tokio::test]
    async fn test_empty_reasoning_content_does_not_open_thinking_block() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning_content\":\"\",\"content\":\"a\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning_content\":\"\",\"content\":\"b\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"reasoning_content\":\"\",\"content\":\"c\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(block_start_types(&events), vec!["text"]);
        assert_eq!(streamed_text(&events), "abc");
    }

    #[tokio::test]
    async fn test_usage_with_null_and_float_counters() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":12.0,\"completion_tokens\":5,\"prompt_tokens_details\":{\"cached_tokens\":null},\"cache_read_input_tokens\":null}}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(only_stop_reason(&events), Some("end_turn"));
        let message_delta = events
            .iter()
            .find(|event| event_type(event) == Some("message_delta"))
            .unwrap();
        assert_eq!(message_delta["usage"]["input_tokens"], 12);
        assert_eq!(message_delta["usage"]["output_tokens"], 5);
        assert!(message_delta["usage"]
            .get("cache_read_input_tokens")
            .is_none());
    }

    #[test]
    fn test_de_lenient_u32() {
        #[derive(Deserialize)]
        struct Counters {
            #[serde(default, deserialize_with = "de_lenient_u32")]
            value: u32,
            #[serde(default, deserialize_with = "de_lenient_opt_u32")]
            optional: Option<u32>,
        }

        let parse = |json: &str| {
            let counters: Counters = serde_json::from_str(json).unwrap();
            (counters.value, counters.optional)
        };

        assert_eq!(parse("{}"), (0, None));
        assert_eq!(parse("{\"value\":null,\"optional\":null}"), (0, None));
        assert_eq!(parse("{\"value\":7,\"optional\":7}"), (7, Some(7)));
        assert_eq!(parse("{\"value\":12.9,\"optional\":3.0}"), (12, Some(3)));
        assert_eq!(parse("{\"value\":-4,\"optional\":-1.5}"), (0, Some(0)));
        assert_eq!(
            parse("{\"value\":99999999999,\"optional\":1e300}"),
            (u32::MAX, Some(u32::MAX))
        );
        assert_eq!(parse("{\"value\":\"12\",\"optional\":true}"), (0, None));
        assert_eq!(parse("{\"value\":[1],\"optional\":{}}"), (0, None));
    }

    #[tokio::test]
    async fn test_undecodable_chunk_is_skipped() {
        let input = concat!(
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n",
            "data: {not json\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":\"oops\"}\n\n",
            "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"b\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );

        let events = collect_anthropic_events(input).await;

        assert_eq!(streamed_text(&events), "ab");
        assert_eq!(only_stop_reason(&events), Some("end_turn"));
    }

    fn scan(fragments: &[&str]) -> JsonWsScan {
        let mut scan = JsonWsScan::default();
        for fragment in fragments {
            advance_json_ws_scan(&mut scan, fragment);
        }
        scan
    }

    #[test]
    fn test_advance_json_ws_scan() {
        // Whitespace between tokens counts; any token resets.
        assert_eq!(scan(&["{\"a\":", "  \n\t "]).run, 5);
        assert_eq!(scan(&["{\"a\":   1"]).run, 0);

        // Spaces inside a string do not count, raw newlines do.
        let in_string = scan(&["{\"code\":\"", "    "]);
        assert!(in_string.in_string);
        assert_eq!(in_string.run, 0);
        assert_eq!(scan(&["{\"code\":\"x", "\n\r\n"]).run, 3);
        assert_eq!(scan(&["{\"code\":\"x\n\n", "y"]).run, 0);

        // An escaped quote keeps the string open, even split across fragments.
        let escaped_quote = scan(&["{\"a\":\"x\\\"", "   "]);
        assert!(escaped_quote.in_string);
        assert_eq!(escaped_quote.run, 0);
        let split_escape = scan(&["{\"a\":\"x\\", "\"", "   "]);
        assert!(split_escape.in_string);
        assert_eq!(split_escape.run, 0);
        assert_eq!(scan(&["{\"a\":\"x\\", "\"", "   \"", "  "]).run, 2);

        // An escaped backslash split across fragments does not escape the quote.
        let escaped_backslash = scan(&["{\"a\":\"x\\", "\\", "\"", " \n "]);
        assert!(!escaped_backslash.in_string);
        assert_eq!(escaped_backslash.run, 3);
    }

    fn tool_args_chunk(arguments: &str) -> String {
        format!(
            "data: {{\"id\":\"c\",\"model\":\"m\",\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"function\":{{\"arguments\":{}}}}}]}}}}]}}\n\n",
            serde_json::to_string(arguments).unwrap()
        )
    }

    const TOOL_START_CHUNK: &str = "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_ws\",\"type\":\"function\",\"function\":{\"name\":\"write\",\"arguments\":\"\"}}]}}]}\n\n";
    const TOOL_FINISH_CHUNKS: &str = "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n";

    #[tokio::test]
    async fn test_whitespace_guard_terminates_stream_and_stops_polling() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let mut chunks = vec![TOOL_START_CHUNK.to_string(), tool_args_chunk("{\"a\":1}")];
        chunks.extend((0..18).map(|_| tool_args_chunk(&"\n".repeat(120))));
        assert_eq!(chunks.len(), 20);

        let polled = Arc::new(AtomicUsize::new(0));
        let counter = polled.clone();
        let upstream = stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok::<_, std::io::Error>(Bytes::from(chunk))),
        )
        .inspect(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let converted: Vec<_> = create_anthropic_sse_stream(upstream).collect().await;
        let merged = converted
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

        // Threshold 500 is crossed by the fifth 120-newline chunk (chunk 7 of 20).
        assert_eq!(polled.load(Ordering::SeqCst), 7);
        assert_eq!(only_stop_reason(&events), Some("tool_use"));
        assert_eq!(count_events(&events, "error"), 0);
        let tools = tool_uses(&events);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].0, "call_ws");
        assert_eq!(tools[0].2, format!("{{\"a\":1}}{}", "\n".repeat(480)));
        let stopped: Vec<u64> = events
            .iter()
            .filter(|event| event_type(event) == Some("content_block_stop"))
            .filter_map(|event| event["index"].as_u64())
            .collect();
        assert_eq!(stopped, vec![0]);
    }

    #[tokio::test]
    async fn test_whitespace_inside_json_string_not_aborted() {
        let mut input = String::from(TOOL_START_CHUNK);
        input.push_str(&tool_args_chunk("{\"code\":\""));
        for _ in 0..6 {
            input.push_str(&tool_args_chunk(&" ".repeat(100)));
        }
        input.push_str(&tool_args_chunk("x\"}"));
        input.push_str(TOOL_FINISH_CHUNKS);

        let events = collect_anthropic_events(&input).await;

        assert_eq!(only_stop_reason(&events), Some("tool_use"));
        let tools = tool_uses(&events);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].2, format!("{{\"code\":\"{}x\"}}", " ".repeat(600)));
    }

    #[tokio::test]
    async fn test_whitespace_outside_string_aborts() {
        let mut input = String::from(TOOL_START_CHUNK);
        input.push_str(&tool_args_chunk("{\"a\":"));
        for _ in 0..6 {
            input.push_str(&tool_args_chunk(&" ".repeat(100)));
        }
        input.push_str(&tool_args_chunk("1}"));
        input.push_str(TOOL_FINISH_CHUNKS);

        let events = collect_anthropic_events(&input).await;

        assert_eq!(only_stop_reason(&events), Some("tool_use"));
        let tools = tool_uses(&events);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].2, format!("{{\"a\":{}", " ".repeat(400)));
    }
}

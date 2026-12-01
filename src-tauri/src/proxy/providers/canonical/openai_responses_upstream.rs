//! OpenAI Responses 作为上游（Claude → Responses 桥接，REF-13）：请求编码、
//! 响应解码、流解码。客户端一侧（Codex 桥接）的方向在 `openai_responses.rs`。
//!
//! Responses 的 `input` 是扁平条目：`tool_use` / `tool_result` 从消息内容里“提升”
//! 为独立的 `function_call` / `function_call_output` 条目，system 进 `instructions`。
//! 桥接自己产出的推理条目经 thinking 签名往返（`reasoning_bridge.rs`）。

use super::{
    anthropic, BlockDelta, BlockStart, ContentPart, ImageSource, MessageContent, Request, Response,
    Role, StopReason, StreamEvent, ToolChoice, ToolResultContent, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::reasoning_bridge::{
    anthropic_block_from_openai_reasoning_item, encode_openai_reasoning_item,
    openai_reasoning_item_from_anthropic_block, reasoning_summary_text,
};
use crate::proxy::providers::transform::{clean_schema, supports_reasoning_effort};
use crate::proxy::sse::{take_sse_block, SseEvent};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// 工具结果 `is_error` 在 Responses 一侧的文本标记（Responses 没有对应字段）
pub(crate) const TOOL_RESULT_ERROR_MARKER: &str = "[cc-switch:tool-result-error]";

// ---------------------------------------------------------------------------
// 请求编码
// ---------------------------------------------------------------------------

fn image_part(source: &ImageSource) -> Option<Value> {
    match source {
        ImageSource::Url { url } => (url.starts_with("http://") || url.starts_with("https://"))
            .then(|| json!({"type": "input_image", "image_url": url})),
        ImageSource::Base64 { media_type, data } => (!data.is_empty()).then(|| {
            json!({"type": "input_image", "image_url": format!("data:{media_type};base64,{data}")})
        }),
        ImageSource::OpenAi(_) => None,
    }
}

/// 原始 Anthropic 图片块 → `input_image`（工具结果里的结构化内容走这条）
fn raw_image_part(block: &Value) -> Option<Value> {
    let source = block.get("source")?;
    match source.get("type").and_then(Value::as_str) {
        Some("url") => image_part(&ImageSource::Url {
            url: source.get("url").and_then(Value::as_str)?.to_string(),
        }),
        Some("base64") | None => image_part(&ImageSource::Base64 {
            media_type: source
                .get("media_type")
                .and_then(Value::as_str)
                .unwrap_or("image/png")
                .to_string(),
            data: source.get("data").and_then(Value::as_str)?.to_string(),
        }),
        _ => None,
    }
}

fn document_part(block: &Value) -> Option<Value> {
    let source = block.get("source")?;
    let filename = block
        .get("title")
        .or_else(|| block.get("filename"))
        .and_then(Value::as_str)
        .unwrap_or("document.pdf");
    let data = source.get("data").and_then(Value::as_str);
    match source.get("type").and_then(Value::as_str) {
        Some("url") => source
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
            .map(|url| json!({"type": "input_file", "file_url": url, "filename": filename})),
        Some("base64") => data.filter(|data| !data.is_empty()).map(|data| {
            let media_type = source
                .get("media_type")
                .and_then(Value::as_str)
                .unwrap_or("application/pdf");
            json!({
                "type": "input_file",
                "file_data": format!("data:{media_type};base64,{data}"),
                "filename": filename
            })
        }),
        _ => None,
    }
}

fn input_text(text: &str) -> Value {
    json!({"type": "input_text", "text": text})
}

/// `tool_result` → `function_call_output.output`：成功的纯文本结果保持字符串，
/// 其余是内容块数组（`is_error` 用首个文本标记表示）
fn tool_output(content: &ToolResultContent, is_error: bool) -> Value {
    if let (ToolResultContent::Text(text), false) = (content, is_error) {
        return json!(text);
    }
    let mut output = Vec::new();
    if is_error {
        output.push(input_text(TOOL_RESULT_ERROR_MARKER));
    }
    match content {
        ToolResultContent::Missing => {}
        ToolResultContent::Text(text) => output.push(input_text(text)),
        ToolResultContent::Structured(Value::Array(blocks)) => {
            for part in blocks {
                let converted = match part.get("type").and_then(Value::as_str) {
                    Some("text") => match part.get("text").and_then(Value::as_str) {
                        Some(text) => Some(input_text(text)),
                        None => continue,
                    },
                    Some("image") => raw_image_part(part),
                    Some("document") => document_part(part),
                    _ => None,
                };
                output.push(converted.unwrap_or_else(|| input_text(&canonical_json_string(part))));
            }
        }
        ToolResultContent::Structured(value) => {
            output.push(input_text(&canonical_json_string(value)))
        }
        ToolResultContent::Parts(parts) => output.extend(
            parts
                .iter()
                .map(|part| input_text(&canonical_json_string(&anthropic::encode_part(part)))),
        ),
    }
    Value::Array(output)
}

/// 规范化消息 → Responses `input` 条目
fn encode_input(request: &Request) -> Vec<Value> {
    let mut input = Vec::new();
    for message in &request.messages {
        let role = message.role.as_str();
        let text_type = if message.role == Role::Assistant {
            "output_text"
        } else {
            "input_text"
        };
        let start = input.len();
        match &message.content {
            MessageContent::Text(text) => input.push(json!({
                "role": role,
                "content": [{"type": text_type, "text": text}]
            })),
            MessageContent::Parts(parts) => {
                let mut content = Vec::new();
                let flush = |input: &mut Vec<Value>, content: &mut Vec<Value>| {
                    if !content.is_empty() {
                        input.push(json!({"role": role, "content": std::mem::take(content)}));
                    }
                };
                for part in parts {
                    match part {
                        // Responses 不接受 input[].content[] 里的 cache_control
                        ContentPart::Text { text } => {
                            content.push(json!({"type": text_type, "text": text}))
                        }
                        ContentPart::Image { source } => match image_part(source) {
                            Some(image) => content.push(image),
                            None => {
                                log::warn!(
                                    "[Responses] Unsupported or invalid Anthropic image block"
                                )
                            }
                        },
                        ContentPart::Opaque { block }
                            if block.get("type").and_then(Value::as_str) == Some("document") =>
                        {
                            match document_part(block) {
                                Some(file) => content.push(file),
                                None => log::warn!(
                                    "[Responses] Unsupported or invalid Anthropic document block"
                                ),
                            }
                        }
                        ContentPart::ToolUse {
                            id,
                            name,
                            input: args,
                            ..
                        } => {
                            flush(&mut input, &mut content);
                            input.push(json!({
                                "type": "function_call",
                                "call_id": id,
                                "name": name,
                                "arguments": canonical_json_string(args)
                            }));
                        }
                        ContentPart::ToolResult {
                            tool_use_id,
                            content: result,
                            is_error,
                        } => {
                            flush(&mut input, &mut content);
                            input.push(json!({
                                "type": "function_call_output",
                                "call_id": tool_use_id,
                                "output": tool_output(result, *is_error)
                            }));
                        }
                        // 只回放桥接自己产出的推理条目；其它 thinking 块丢弃
                        ContentPart::Reasoning { .. }
                        | ContentPart::RedactedReasoning { .. }
                        | ContentPart::Opaque { .. } => {
                            if let Some(item) = openai_reasoning_item_from_anthropic_block(
                                &anthropic::encode_part(part),
                            ) {
                                flush(&mut input, &mut content);
                                input.push(item);
                            }
                        }
                        _ => {}
                    }
                }
                flush(&mut input, &mut content);
            }
            MessageContent::Missing | MessageContent::Opaque(_) => {
                input.push(json!({"role": role}))
            }
        }

        // 回放的推理条目后面必须跟着同一轮生成的消息 / 函数调用，否则上游报
        // "reasoning item ... without its required following item"
        if message.role == Role::Assistant {
            let mut has_follower = false;
            for index in (start..input.len()).rev() {
                let item_type = input[index].get("type").and_then(Value::as_str);
                if item_type == Some("reasoning") {
                    if !has_follower {
                        input.remove(index);
                    }
                } else if item_type == Some("function_call")
                    || input[index].get("role").and_then(Value::as_str) == Some("assistant")
                {
                    has_follower = true;
                }
            }
        }
    }
    input
}

fn encode_tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::Any => json!("required"),
        ToolChoice::None => json!("none"),
        ToolChoice::Tool { name } => json!({"type": "function", "name": name}),
        ToolChoice::Other(value) => value.clone(),
    }
}

pub(super) fn encode_request(request: Request) -> Result<Value, ProxyError> {
    let mut out = Map::new();
    let model = request.model.as_ref().and_then(Value::as_str);
    if let Some(model) = model {
        out.insert("model".into(), json!(model));
    }
    let instructions = request.system.join("\n\n");
    if !instructions.is_empty() {
        out.insert("instructions".into(), json!(instructions));
    }
    out.insert("input".into(), Value::Array(encode_input(&request)));
    // Responses 所有模型都用 max_output_tokens；stop_sequences 不支持，丢弃
    for (key, value) in [
        ("max_output_tokens", &request.max_tokens),
        ("temperature", &request.temperature),
        ("top_p", &request.top_p),
        ("stream", &request.stream),
    ] {
        if let Some(value) = value {
            out.insert(key.into(), value.clone());
        }
    }
    if let (Some(effort), Some(true)) = (
        request.reasoning_effort,
        model.map(supports_reasoning_effort),
    ) {
        out.insert("reasoning".into(), json!({"effort": effort.as_openai()}));
    }
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({
                "type": "function",
                "name": tool.name,
                "description": tool.description,
                "parameters": clean_schema(tool.input_schema.clone())
            })
        })
        .collect();
    if !tools.is_empty() {
        out.insert("tools".into(), Value::Array(tools));
    }
    if let Some(choice) = &request.tool_choice {
        out.insert("tool_choice".into(), encode_tool_choice(choice));
    }
    Ok(Value::Object(out))
}

/// Codex OAuth（ChatGPT Plus/Pro 反代）的协议约束，依据 OpenAI 官方 codex-rs 的
/// `ResponsesApiRequest`（`codex-rs/codex-api/src/common.rs`）：不在结构体里的字段会被
/// 400 拒绝，必填字段必须出现。
/// - `store` 必须为 false（消费级后端不允许服务端持久化）；
/// - `include` 必须含 `reasoning.encrypted_content`（无服务端状态时保留多轮推理）；
/// - 删除 `max_output_tokens` / `temperature` / `top_p`；
/// - `instructions` / `tools` / `parallel_tool_calls` 缺失时补默认值；
/// - FAST 模式写入 `service_tier: "priority"`；
/// - `stream` 永远为 true（SSE 解析层只处理流式响应）。
pub(crate) fn apply_codex_oauth_constraints(
    result: &mut Value,
    client_include: Option<&Value>,
    fast_mode: bool,
) {
    const REASONING_MARKER: &str = "reasoning.encrypted_content";
    result["store"] = json!(false);
    if fast_mode {
        result["service_tier"] = json!("priority");
    }
    let mut includes: Vec<Value> = client_include
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !includes
        .iter()
        .any(|v| v.as_str() == Some(REASONING_MARKER))
    {
        includes.push(json!(REASONING_MARKER));
    }
    result["include"] = json!(includes);
    if let Some(obj) = result.as_object_mut() {
        obj.remove("max_output_tokens");
        obj.remove("temperature");
        obj.remove("top_p");
        obj.entry("instructions".to_string()).or_insert(json!(""));
        obj.entry("tools".to_string()).or_insert(json!([]));
        obj.entry("parallel_tool_calls".to_string())
            .or_insert(json!(false));
        obj.insert("stream".to_string(), json!(true));
    }
}

// ---------------------------------------------------------------------------
// 用量
// ---------------------------------------------------------------------------

/// Responses `usage` → Anthropic `usage` JSON。
///
/// - 字段名兼容 OpenAI 写法：`prompt_tokens` / `completion_tokens` 作为后备；
/// - 缓存读取：`input_tokens_details.cached_tokens` → `prompt_tokens_details.cached_tokens`，
///   缓存写入：`*_tokens_details.cache_write_tokens`（GPT-5.6+）；直接给出的
///   `cache_read_input_tokens` / `cache_creation_input_tokens` / `cache_creation` 覆盖它们；
/// - Responses 的 `input_tokens` 含缓存命中，Anthropic 不含：减去缓存读写，三桶互斥。
pub(crate) fn anthropic_usage_from_responses(usage: Option<&Value>) -> Value {
    let zero = || json!({"input_tokens": 0, "output_tokens": 0});
    let Some(u) = usage.filter(|v| v.is_object()) else {
        return zero();
    };
    if u.as_object().is_some_and(Map::is_empty) {
        log::warn!("[Responses] Empty usage object received, using defaults");
        return zero();
    }
    let field = |primary: &str, fallback: &str| {
        u.get(primary)
            .and_then(Value::as_u64)
            .or_else(|| u.get(fallback).and_then(Value::as_u64))
            .unwrap_or(0)
    };
    let input = field("input_tokens", "prompt_tokens");
    let output = field("output_tokens", "completion_tokens");
    let mut result = json!({"input_tokens": input, "output_tokens": output});

    let nested = |name: &str| {
        u.pointer(&format!("/input_tokens_details/{name}"))
            .and_then(Value::as_u64)
            .or_else(|| {
                u.pointer(&format!("/prompt_tokens_details/{name}"))
                    .and_then(Value::as_u64)
            })
    };
    if let Some(cached) = nested("cached_tokens") {
        result["cache_read_input_tokens"] = json!(cached);
    }
    if let Some(cache_write) = nested("cache_write_tokens") {
        result["cache_creation_input_tokens"] = json!(cache_write);
    }
    for key in [
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "cache_creation",
    ] {
        if let Some(v) = u.get(key) {
            result[key] = v.clone();
        }
    }

    let bucket = |key: &str| result.get(key).and_then(Value::as_u64).unwrap_or(0);
    let (cached, cache_creation) = (
        bucket("cache_read_input_tokens"),
        bucket("cache_creation_input_tokens"),
    );
    if cached > 0 || cache_creation > 0 {
        result["input_tokens"] = json!(input.saturating_sub(cached).saturating_sub(cache_creation));
    }
    result
}

fn usage_from_responses(usage: Option<&Value>) -> Usage {
    let json = anthropic_usage_from_responses(usage);
    let get = |key: &str| json.get(key).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input_tokens: get("input_tokens"),
        output_tokens: get("output_tokens"),
        cache_read_input_tokens: get("cache_read_input_tokens"),
        cache_creation_input_tokens: get("cache_creation_input_tokens"),
        reasoning_tokens: 0,
        anthropic: Some(json),
    }
}

// ---------------------------------------------------------------------------
// 响应解码
// ---------------------------------------------------------------------------

/// Read 工具的 `pages: ""` 会让 Claude Code 报错，去掉它
pub(crate) fn sanitize_anthropic_tool_use_input(name: &str, input: Value) -> Value {
    match input {
        Value::Object(mut object) if name == "Read" => {
            if matches!(object.get("pages"), Some(Value::String(value)) if value.is_empty()) {
                object.remove("pages");
            }
            Value::Object(object)
        }
        other => other,
    }
}

pub(crate) fn sanitize_anthropic_tool_use_input_json(name: &str, raw: &str) -> String {
    if name != "Read" || raw.is_empty() {
        return raw.to_string();
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(input) => serde_json::to_string(&sanitize_anthropic_tool_use_input(name, input))
            .unwrap_or_else(|_| raw.to_string()),
        Err(_) => raw.to_string(),
    }
}

fn responses_error_message(body: &Value, fallback: &str) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.get("message").and_then(Value::as_str))
        .or_else(|| body.get("error").and_then(Value::as_str))
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// 2xx 响应里也可能是失败；不拒绝的话 `{status:"failed", output:[]}` 会变成空的
/// `end_turn`，把上游错误藏起来
fn validate_terminal_status(body: &Value) -> Result<(), ProxyError> {
    let fail = |what: &str, fallback: &str| {
        Err(ProxyError::TransformError(format!(
            "{what}: {}",
            responses_error_message(body, fallback)
        )))
    };
    match body.get("status").and_then(Value::as_str) {
        Some("failed") => fail("Responses upstream failed", "response generation failed"),
        Some("cancelled") => fail(
            "Responses upstream cancelled the response",
            "response generation was cancelled",
        ),
        _ if body.get("error").is_some_and(|error| !error.is_null()) => fail(
            "Responses upstream returned an error envelope",
            "unknown upstream error",
        ),
        _ => Ok(()),
    }
}

/// 桥接产出的 Anthropic thinking / redacted_thinking 块 → 规范化推理块
fn reasoning_part(item: &Value) -> Option<ContentPart> {
    let block = anthropic_block_from_openai_reasoning_item(item)?;
    let text = |key: &str| block.get(key).and_then(Value::as_str).map(str::to_string);
    Some(match text("data") {
        Some(data) => ContentPart::RedactedReasoning { data },
        None => ContentPart::Reasoning {
            text: text("thinking").unwrap_or_default(),
            signature: text("signature"),
        },
    })
}

fn decode_function_call(item: &Value, completed: bool) -> Result<ContentPart, ProxyError> {
    let str_field = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("");
    let name = str_field("name");
    let raw = item
        .get("arguments")
        .and_then(Value::as_str)
        .unwrap_or("{}");
    // 未完成（被截断）的响应里参数可能不完整：用空对象代替
    let input = if raw.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str::<Value>(raw) {
            Ok(value) if value.is_object() => value,
            Ok(_) if !completed => json!({}),
            Ok(_) => {
                return Err(ProxyError::TransformError(format!(
                    "Function call arguments for '{name}' must be a JSON object"
                )))
            }
            Err(error) if !completed => {
                log::warn!(
                    "[Responses] Replacing incomplete function_call '{name}' arguments with an empty object: {error}"
                );
                json!({})
            }
            Err(error) => {
                return Err(ProxyError::TransformError(format!(
                    "Invalid function_call arguments for '{name}': {error}"
                )))
            }
        }
    };
    Ok(ContentPart::ToolUse {
        id: str_field("call_id").to_string(),
        name: name.to_string(),
        input: sanitize_anthropic_tool_use_input(name, input),
        arguments: None,
    })
}

pub(super) fn decode_response(body: Value) -> Result<Response, ProxyError> {
    validate_terminal_status(&body)?;
    let output = body
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| ProxyError::TransformError("No output in response".to_string()))?;
    let status = body.get("status").and_then(Value::as_str);
    let completed = status == Some("completed");

    let mut content = Vec::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                for block in item
                    .get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let text = match block.get("type").and_then(Value::as_str) {
                        Some("output_text") => block.get("text"),
                        Some("refusal") => block.get("refusal"),
                        _ => None,
                    };
                    if let Some(text) = text.and_then(Value::as_str).filter(|t| !t.is_empty()) {
                        content.push(ContentPart::Text {
                            text: text.to_string(),
                        });
                    }
                }
            }
            Some("function_call") => content.push(decode_function_call(item, completed)?),
            Some("reasoning") => content.extend(reasoning_part(item)),
            _ => {}
        }
    }

    let has_tool_use = content
        .iter()
        .any(|part| matches!(part, ContentPart::ToolUse { .. }));
    let stop_reason = status.map(|status| {
        StopReason::from_responses(
            status,
            has_tool_use,
            body.pointer("/incomplete_details/reason")
                .and_then(Value::as_str),
        )
    });
    let str_field = |key: &str| body.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(Response {
        id: str_field("id"),
        model: str_field("model").unwrap_or_default(),
        created: None,
        content,
        stop_reason,
        usage: usage_from_responses(body.get("usage")),
        openai_usage: None,
    })
}

// ---------------------------------------------------------------------------
// 流解码
// ---------------------------------------------------------------------------

fn response_object(data: &Value) -> &Value {
    data.get("response").unwrap_or(data)
}

fn error_details(data: &Value, fallback: &str) -> StreamEvent {
    let response = response_object(data);
    let error = response.get("error").unwrap_or(response);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .filter(|message| !message.trim().is_empty())
        .unwrap_or(fallback)
        .to_string();
    let kind = error
        .get("type")
        .and_then(Value::as_str)
        .or_else(|| error.get("code").and_then(Value::as_str))
        .unwrap_or("upstream_error")
        .to_string();
    StreamEvent::Error { kind, message }
}

/// 兼容网关无视 `stream:true` 返回一整份 JSON 时，缓冲以 `{` / `[` 开头
pub(super) fn looks_like_json(buffer: &str) -> bool {
    matches!(
        buffer
            .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
            .as_bytes()
            .first(),
        Some(b'{' | b'[')
    )
}

fn content_part_key(data: &Value) -> Option<String> {
    let content_index = data.get("content_index").and_then(Value::as_u64)?;
    if let Some(item_id) = data.get("item_id").and_then(Value::as_str) {
        return Some(format!("part:{item_id}:{content_index}"));
    }
    let output_index = data.get("output_index").and_then(Value::as_u64)?;
    Some(format!("part:out:{output_index}:{content_index}"))
}

/// 条目键：条目自身的 id → 事件的 `item_id` → `output_index`
fn item_key(prefix: &str, data: &Value, item: Option<&Value>) -> Option<String> {
    if let Some(id) = item
        .and_then(|item| item.get("id"))
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str))
    {
        return Some(format!("{prefix}:{id}"));
    }
    data.get("output_index")
        .and_then(Value::as_u64)
        .map(|index| format!("{prefix}:out:{index}"))
}

fn item_id<'a>(data: &'a Value, item: &'a Value) -> Option<&'a str> {
    item.get("id")
        .and_then(Value::as_str)
        .or_else(|| data.get("item_id").and_then(Value::as_str))
}

/// Responses 命名事件的生命周期（`response.created → output_item.added →
/// content_part.added → output_text.delta → … → response.completed`）→ 规范化块事件。
/// 块索引在这里分配。
#[derive(Debug, Default)]
pub(crate) struct StreamDecoder {
    message_id: Option<String>,
    model: Option<String>,
    started: bool,
    has_tool_use: bool,
    next_index: u32,
    index_by_key: HashMap<String, u32>,
    open: HashSet<u32>,
    fallback_open_index: Option<u32>,
    current_text_index: Option<u32>,
    tool_index_by_item_id: HashMap<String, u32>,
    tool_names: HashMap<u32, String>,
    tool_args: HashMap<u32, String>,
    tool_had_delta: HashSet<u32>,
    last_tool_index: Option<u32>,
    reasoning_index_by_item_id: HashMap<String, u32>,
    reasoning_items: HashMap<u32, Value>,
    reasoning_text: HashMap<u32, String>,
    legacy_reasoning_index: Option<u32>,
    has_substantive_output: bool,
    terminated: bool,
}

impl StreamDecoder {
    fn assign(&mut self) -> u32 {
        let index = self.next_index;
        self.next_index += 1;
        index
    }

    fn assign_keyed(&mut self, key: Option<String>) -> u32 {
        match key {
            Some(key) => match self.index_by_key.get(&key) {
                Some(index) => *index,
                None => {
                    let index = self.assign();
                    self.index_by_key.insert(key, index);
                    index
                }
            },
            None => self.assign(),
        }
    }

    fn ensure_started(&mut self, out: &mut Vec<StreamEvent>) {
        if !self.started {
            self.started = true;
            out.push(StreamEvent::MessageStart {
                id: self.message_id.clone().unwrap_or_default(),
                model: self.model.clone().unwrap_or_default(),
                usage: Usage::default(),
            });
        }
    }

    fn open_block(&mut self, out: &mut Vec<StreamEvent>, index: u32, block: BlockStart) {
        out.push(StreamEvent::BlockStart { index, block });
        self.open.insert(index);
    }

    fn close_block(&mut self, out: &mut Vec<StreamEvent>, index: u32) -> bool {
        let was_open = self.open.remove(&index);
        if was_open {
            out.push(StreamEvent::BlockStop { index });
        }
        was_open
    }

    fn delta(out: &mut Vec<StreamEvent>, index: u32, delta: BlockDelta) {
        out.push(StreamEvent::BlockDelta { index, delta });
    }

    /// 关闭当前文本块（工具调用 / 推理开始前）
    fn close_text(&mut self, out: &mut Vec<StreamEvent>) {
        if let Some(index) = self.current_text_index.take() {
            self.close_block(out, index);
            if self.fallback_open_index == Some(index) {
                self.fallback_open_index = None;
            }
        }
    }

    fn text_index(&mut self, data: &Value) -> u32 {
        if let Some(index) = self.current_text_index {
            return index;
        }
        let index = match content_part_key(data) {
            Some(key) => self.assign_keyed(Some(key)),
            None => match self.fallback_open_index {
                Some(index) => index,
                None => {
                    let index = self.assign();
                    self.fallback_open_index = Some(index);
                    index
                }
            },
        };
        self.current_text_index = Some(index);
        index
    }

    fn tool_index(&self, data: &Value, item_id: Option<&str>) -> Option<u32> {
        item_id
            .and_then(|id| self.tool_index_by_item_id.get(id).copied())
            .or_else(|| {
                item_key("tool", data, None).and_then(|key| self.index_by_key.get(&key).copied())
            })
            .or(self.last_tool_index)
    }

    fn reasoning_index(&self, data: &Value) -> Option<u32> {
        let item_id = data.get("item_id").and_then(Value::as_str);
        let key = item_key("reasoning", data, None);
        let keyless = item_id.is_none() && key.is_none();
        item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| key.and_then(|key| self.index_by_key.get(&key).copied()))
            .or_else(|| keyless.then_some(self.legacy_reasoning_index).flatten())
    }

    fn forget_tool(&mut self, index: u32, item_id: Option<&str>) {
        if let Some(id) = item_id {
            self.tool_index_by_item_id.remove(id);
        }
        self.tool_names.remove(&index);
        self.tool_args.remove(&index);
        self.tool_had_delta.remove(&index);
    }

    fn is_read_tool(&self, index: u32) -> bool {
        self.tool_names.get(&index).map(String::as_str) == Some("Read")
    }

    fn final_arguments(&self, value: Option<&Value>, index: u32) -> String {
        value
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| self.tool_args.get(&index).cloned().unwrap_or_default())
    }

    pub(crate) fn on_event(&mut self, event: SseEvent) -> Vec<StreamEvent> {
        let Ok(data) = serde_json::from_str::<Value>(&event.data) else {
            return Vec::new();
        };
        // 官方流同时有 `event:` 行和 JSON `type`；兼容网关可能省略前者
        let name = event
            .event
            .as_deref()
            .filter(|name| !name.is_empty())
            .or_else(|| data.get("type").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        // 终止事件之后的一切都忽略（尤其不能在 response.failed 后补 message_start）
        if self.terminated {
            return Vec::new();
        }
        let mut out = Vec::new();
        if matches!(
            name.as_str(),
            "response.output_text.delta"
                | "response.refusal.delta"
                | "response.function_call_arguments.delta"
                | "response.reasoning_summary_text.delta"
                | "response.reasoning_text.delta"
                | "response.reasoning.delta"
        ) {
            self.has_substantive_output = true;
            self.ensure_started(&mut out);
        }
        self.dispatch(&name, &data, &mut out);
        out
    }

    fn dispatch(&mut self, name: &str, data: &Value, out: &mut Vec<StreamEvent>) {
        match name {
            "response.created" => {
                let response = response_object(data);
                let text = |key: &str| response.get(key).and_then(Value::as_str);
                if let Some(id) = text("id") {
                    self.message_id = Some(id.to_string());
                }
                if let Some(model) = text("model") {
                    self.model = Some(model.to_string());
                }
                self.started = true;
                out.push(StreamEvent::MessageStart {
                    id: self.message_id.clone().unwrap_or_default(),
                    model: self.model.clone().unwrap_or_default(),
                    usage: usage_from_responses(Some(response.get("usage").unwrap_or(&json!({})))),
                });
            }
            "response.content_part.added" => {
                self.ensure_started(out);
                let part_type = data.pointer("/part/type").and_then(Value::as_str);
                if matches!(part_type, Some("output_text" | "refusal")) {
                    let index = self.text_index(data);
                    if !self.open.contains(&index) {
                        self.open_block(
                            out,
                            index,
                            BlockStart::Text {
                                initial: String::new(),
                            },
                        );
                    }
                }
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    let index = self.text_index(data);
                    if !self.open.contains(&index) {
                        self.open_block(
                            out,
                            index,
                            BlockStart::Text {
                                initial: String::new(),
                            },
                        );
                    }
                    Self::delta(out, index, BlockDelta::Text(delta.to_string()));
                }
            }
            "response.output_item.added" => {
                let Some(item) = data.get("item") else { return };
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => self.on_tool_added(data, item, out),
                    Some("reasoning") => {
                        self.ensure_started(out);
                        let index = self.assign_keyed(item_key("reasoning", data, Some(item)));
                        if let Some(id) = item_id(data, item) {
                            self.reasoning_index_by_item_id
                                .insert(id.to_string(), index);
                        }
                        self.reasoning_items.insert(index, item.clone());
                        self.reasoning_text.entry(index).or_default();
                    }
                    // message 条目由 content_part.added 处理
                    _ => {}
                }
            }
            "response.function_call_arguments.delta" => self.on_tool_arguments_delta(data, out),
            "response.function_call_arguments.done" => self.on_tool_arguments_done(data, out),
            "response.refusal.done" => {
                let index =
                    self.current_text_index
                        .take()
                        .or_else(|| match content_part_key(data) {
                            Some(key) => self.index_by_key.get(&key).copied(),
                            None => self.fallback_open_index,
                        });
                if let Some(index) = index {
                    if self.close_block(out, index) && self.fallback_open_index == Some(index) {
                        self.fallback_open_index = None;
                    }
                }
            }
            "response.output_text.done" => self.close_text(out),
            // 官方推理文本事件；response.reasoning.delta 是兼容别名
            "response.reasoning_summary_text.delta"
            | "response.reasoning_text.delta"
            | "response.reasoning.delta" => {
                let Some(delta) = data
                    .get("delta")
                    .or_else(|| data.get("text"))
                    .and_then(Value::as_str)
                else {
                    return;
                };
                self.close_text(out);
                let index = match self.reasoning_index(data) {
                    Some(index) => index,
                    None => {
                        let index = self.assign();
                        let item_id = data.get("item_id").and_then(Value::as_str);
                        let key = item_key("reasoning", data, None);
                        let keyless = item_id.is_none() && key.is_none();
                        if let Some(key) = key {
                            self.index_by_key.insert(key, index);
                        }
                        if let Some(id) = item_id {
                            self.reasoning_index_by_item_id
                                .insert(id.to_string(), index);
                        } else if keyless {
                            self.legacy_reasoning_index = Some(index);
                        }
                        index
                    }
                };
                if !self.open.contains(&index) {
                    self.open_block(out, index, BlockStart::Reasoning);
                }
                self.reasoning_text
                    .entry(index)
                    .or_default()
                    .push_str(delta);
                Self::delta(out, index, BlockDelta::Reasoning(delta.to_string()));
            }
            // done 事件带完整文本：网关省略了 delta 时在这里补发。块保持打开，等
            // output_item.done 带来 encrypted_content
            "response.reasoning_summary_text.done" | "response.reasoning_text.done" => {
                let Some(index) = self.reasoning_index(data) else {
                    return;
                };
                if self
                    .reasoning_text
                    .get(&index)
                    .is_some_and(|text| !text.is_empty())
                {
                    return;
                }
                let Some(text) = data
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                else {
                    return;
                };
                if !self.open.contains(&index) {
                    self.open_block(out, index, BlockStart::Reasoning);
                }
                self.reasoning_text.entry(index).or_default().push_str(text);
                Self::delta(out, index, BlockDelta::Reasoning(text.to_string()));
            }
            // 旧网关不发 output_item.done，保留它们非标准 done 事件的关闭行为
            "response.reasoning.done" => {
                if let Some(index) = self.reasoning_index(data) {
                    self.close_block(out, index);
                    if self.legacy_reasoning_index == Some(index) {
                        self.legacy_reasoning_index = None;
                    }
                }
            }
            "response.output_item.done" => {
                let Some(item) = data.get("item") else { return };
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => self.on_tool_item_done(data, item, out),
                    Some("reasoning") => self.on_reasoning_item_done(data, item, out),
                    _ => {}
                }
            }
            "response.completed" | "response.incomplete" => self.on_completed(name, data, out),
            // 2xx SSE 里也可能是语义失败：保留上游细节，而不是静默结束
            "response.failed" | "error" => {
                out.push(error_details(
                    data,
                    if name == "response.failed" {
                        "Responses upstream reported response.failed"
                    } else {
                        "Responses upstream emitted an error event"
                    },
                ));
                self.terminated = true;
            }
            // content_part.done、reasoning_summary_part.*、in_progress 与未知事件不需要对应事件
            _ => {}
        }
    }

    fn on_tool_added(&mut self, data: &Value, item: &Value, out: &mut Vec<StreamEvent>) {
        self.has_tool_use = true;
        self.has_substantive_output = true;
        self.close_text(out);
        self.ensure_started(out);
        let str_field = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("");
        let name = str_field("name");
        let index = self.assign_keyed(item_key("tool", data, Some(item)));
        if let Some(id) = item_id(data, item) {
            self.tool_index_by_item_id.insert(id.to_string(), index);
        }
        self.tool_names.insert(index, name.to_string());
        self.last_tool_index = Some(index);
        if self.open.contains(&index) {
            return;
        }
        self.tool_args.insert(index, String::new());
        self.open_block(
            out,
            index,
            BlockStart::ToolUse {
                id: str_field("call_id").to_string(),
                name: name.to_string(),
                reasoning: None,
            },
        );
    }

    fn on_tool_arguments_delta(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        let Some(delta) = data.get("delta").and_then(Value::as_str) else {
            return;
        };
        self.has_tool_use = true;
        let item_id = data.get("item_id").and_then(Value::as_str);
        let index = match self.tool_index(data, item_id) {
            Some(index) => index,
            None => self.assign(),
        };
        if let Some(id) = item_id {
            self.tool_index_by_item_id.insert(id.to_string(), index);
        }
        let name = data.get("name").and_then(Value::as_str);
        match name {
            Some(name) => {
                self.tool_names.insert(index, name.to_string());
            }
            None => {
                self.tool_names.entry(index).or_default();
            }
        }
        self.last_tool_index = Some(index);
        if !self.open.contains(&index) {
            let id = data
                .get("call_id")
                .and_then(Value::as_str)
                .or(item_id)
                .unwrap_or("");
            self.open_block(
                out,
                index,
                BlockStart::ToolUse {
                    id: id.to_string(),
                    name: name.unwrap_or("").to_string(),
                    reasoning: None,
                },
            );
        }
        self.tool_args.entry(index).or_default().push_str(delta);
        self.tool_had_delta.insert(index);
        // Read 的参数要在结束时整体清洗后再发
        if !self.is_read_tool(index) {
            Self::delta(out, index, BlockDelta::ToolInputJson(delta.to_string()));
        }
    }

    fn on_tool_arguments_done(&mut self, data: &Value, out: &mut Vec<StreamEvent>) {
        self.has_tool_use = true;
        let item_id = data.get("item_id").and_then(Value::as_str);
        let Some(index) = self.tool_index(data, item_id) else {
            return;
        };
        if !self.open.remove(&index) {
            return;
        }
        let arguments = data
            .get("arguments")
            .or_else(|| data.pointer("/item/arguments"));
        if self.is_read_tool(index) {
            let raw = self.final_arguments(arguments, index);
            let sanitized = sanitize_anthropic_tool_use_input_json("Read", &raw);
            if !sanitized.is_empty() {
                Self::delta(out, index, BlockDelta::ToolInputJson(sanitized));
            }
        } else if !self.tool_had_delta.contains(&index) {
            // 有的兼容网关不发 delta，只在 done 事件里给完整参数
            if let Some(arguments) = arguments.and_then(Value::as_str).filter(|v| !v.is_empty()) {
                Self::delta(out, index, BlockDelta::ToolInputJson(arguments.to_string()));
            }
        }
        out.push(StreamEvent::BlockStop { index });
        self.forget_tool(index, item_id);
    }

    fn on_tool_item_done(&mut self, data: &Value, item: &Value, out: &mut Vec<StreamEvent>) {
        self.has_tool_use = true;
        let item_id = item_id(data, item);
        let Some(index) = item_id
            .and_then(|id| self.tool_index_by_item_id.get(id).copied())
            .or_else(|| {
                item_key("tool", data, None).and_then(|key| self.index_by_key.get(&key).copied())
            })
            .or(self.last_tool_index)
            .filter(|index| self.open.contains(index))
        else {
            return;
        };
        let is_read = self.is_read_tool(index);
        if !self.tool_had_delta.contains(&index) || is_read {
            let raw = self.final_arguments(
                item.get("arguments")
                    .filter(|v| v.as_str().is_some_and(|s| !s.is_empty())),
                index,
            );
            let arguments = if is_read {
                sanitize_anthropic_tool_use_input_json("Read", &raw)
            } else {
                raw
            };
            if !arguments.is_empty() {
                Self::delta(out, index, BlockDelta::ToolInputJson(arguments));
            }
        }
        self.close_block(out, index);
        self.forget_tool(index, item_id);
    }

    fn on_reasoning_item_done(&mut self, data: &Value, item: &Value, out: &mut Vec<StreamEvent>) {
        let item_id = item_id(data, item);
        let index = match item_id
            .and_then(|id| self.reasoning_index_by_item_id.get(id).copied())
            .or_else(|| {
                item_key("reasoning", data, Some(item))
                    .and_then(|key| self.index_by_key.get(&key).copied())
            }) {
            Some(index) => index,
            None => self.assign(),
        };
        let full_text = reasoning_summary_text(item);
        let emitted = self
            .reasoning_text
            .get(&index)
            .is_some_and(|t| !t.is_empty());
        if !emitted && !full_text.is_empty() {
            self.open_block(out, index, BlockStart::Reasoning);
            Self::delta(out, index, BlockDelta::Reasoning(full_text));
        }
        let encrypted = item
            .get("encrypted_content")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
        // 完整推理条目封进签名（或 redacted_thinking），客户端回放时还原
        if let Some(envelope) = encrypted
            .then(|| encode_openai_reasoning_item(item))
            .flatten()
        {
            if self.open.contains(&index) {
                Self::delta(out, index, BlockDelta::Signature(envelope));
            } else {
                self.open_block(
                    out,
                    index,
                    BlockStart::NativeReasoning {
                        block: json!({"type": "redacted_thinking", "data": envelope}),
                    },
                );
            }
        }
        self.close_block(out, index);
        if let Some(id) = item_id {
            self.reasoning_index_by_item_id.remove(id);
        }
        self.reasoning_items.remove(&index);
        self.reasoning_text.remove(&index);
    }

    fn close_all(&mut self, out: &mut Vec<StreamEvent>) {
        let mut remaining: Vec<u32> = self.open.drain().collect();
        remaining.sort_unstable();
        out.extend(
            remaining
                .into_iter()
                .map(|index| StreamEvent::BlockStop { index }),
        );
    }

    fn on_completed(&mut self, name: &str, data: &Value, out: &mut Vec<StreamEvent>) {
        let response = response_object(data);
        let status = response.get("status").and_then(Value::as_str);
        if matches!(status, Some("failed" | "cancelled"))
            || response.get("error").is_some_and(|error| !error.is_null())
        {
            out.push(error_details(
                data,
                "Responses upstream returned a failed terminal response",
            ));
            self.terminated = true;
            return;
        }
        if !self.started {
            let text = |key: &str| response.get(key).and_then(Value::as_str);
            if let Some(id) = text("id") {
                self.message_id = Some(id.to_string());
            }
            if let Some(model) = text("model") {
                self.model = Some(model.to_string());
            }
            self.ensure_started(out);
        }
        let status = status.unwrap_or(if name == "response.incomplete" {
            "incomplete"
        } else {
            "completed"
        });
        let stop_reason = StopReason::from_responses(
            status,
            self.has_tool_use,
            response
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str),
        );
        self.close_all(out);
        self.fallback_open_index = None;
        out.push(StreamEvent::MessageDelta {
            stop_reason: Some(stop_reason),
            usage: Some(usage_from_responses(Some(
                response.get("usage").unwrap_or(&json!({})),
            ))),
        });
        out.push(StreamEvent::MessageStop);
        self.terminated = true;
    }

    /// 上游正常结束：处理没有结尾空行的最后一块，或整份 JSON 响应；没有终止事件时
    /// 纯文本的部分输出按 `max_tokens` 收尾，工具 / 推理块被截断则报错
    pub(crate) fn finish(&mut self, residual: &str) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        if looks_like_json(residual) {
            out = match serde_json::from_str::<Value>(residual.trim()) {
                Ok(body) => match decode_response(body) {
                    Ok(response) => super::stream::response_to_events(response),
                    Err(error) => vec![StreamEvent::Error {
                        kind: "response_transform_error".to_string(),
                        message: error.to_string(),
                    }],
                },
                Err(error) => vec![StreamEvent::Error {
                    kind: "response_parse_error".to_string(),
                    message: format!("Invalid JSON response from Responses upstream: {error}"),
                }],
            };
            self.terminated = true;
            return out;
        }
        if !residual.trim().is_empty() {
            let mut buffer = format!("{residual}\n\n");
            while let Some(block) = take_sse_block(&mut buffer) {
                if let Some(event) = SseEvent::from_block(&block) {
                    out.extend(self.on_event(event));
                }
            }
        }
        if self.terminated {
            return out;
        }
        let has_open_tool = self
            .open
            .iter()
            .any(|index| self.tool_names.contains_key(index) || self.tool_args.contains_key(index));
        let has_open_reasoning = self.open.iter().any(|index| {
            self.reasoning_items.contains_key(index)
                || self.reasoning_text.contains_key(index)
                || self.legacy_reasoning_index == Some(*index)
        });
        if self.has_substantive_output && !has_open_tool && !has_open_reasoning {
            // 只有文本的部分输出可以按 max_tokens 式的未完成轮次交给客户端
            self.close_all(&mut out);
            self.ensure_started(&mut out);
            out.push(StreamEvent::MessageDelta {
                stop_reason: Some(StopReason::MaxTokens),
                usage: None,
            });
            out.push(StreamEvent::MessageStop);
        } else {
            // 截断的工具 JSON / 缺签名的 thinking 不能安全收尾
            out.push(StreamEvent::Error {
                kind: "stream_truncated".to_string(),
                message: "Responses upstream stream ended before a terminal event".to_string(),
            });
        }
        out
    }
}

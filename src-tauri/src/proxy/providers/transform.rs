//! 格式转换模块
//!
//! 实现 Anthropic ↔ OpenAI 格式转换，用于 OpenRouter 支持
//! 参考: anthropic-proxy-rs

use super::codex_chat_common::{
    extract_reasoning_field_text, split_leading_think_block, strip_leading_think_open_tag,
};
use crate::proxy::{error::ProxyError, json_canonical::canonical_json_string};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};
use std::borrow::Cow;

const ANTHROPIC_BILLING_HEADER_PREFIX: &str = "x-anthropic-billing-header:";

/// Prefix of tool ids that [`anthropic_safe_tool_id`] re-encoded because the
/// upstream id is outside Anthropic's `^[a-zA-Z0-9_-]+$` charset.
const ENCODED_TOOL_ID_PREFIX: &str = "ccsx_";

/// Prefix of tool ids synthesized for upstream tool calls that carry no id.
const SYNTHESIZED_TOOL_ID_PREFIX: &str = "toolu_ccs_";

fn is_anthropic_tool_id_charset(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn decode_encoded_tool_id(id: &str) -> Option<String> {
    let encoded = id.strip_prefix(ENCODED_TOOL_ID_PREFIX)?;
    let bytes = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    String::from_utf8(bytes).ok()
}

/// Make an upstream Chat Completions tool-call id valid as an Anthropic
/// `tool_use.id` (`^[a-zA-Z0-9_-]+$`).
///
/// - An empty id becomes a unique `toolu_ccs_<uuid>`.
/// - A valid id is returned byte-identical.
/// - Anything else (e.g. Kimi-style `functions.Bash:0`) becomes `ccsx_` +
///   base64url-no-pad of the raw id; [`upstream_tool_id`] reverses it when the
///   history is sent back to a Chat upstream. A valid id that would itself
///   decode as `ccsx_` is encoded too, so the mapping is always reversible.
///
/// The encoding is deterministic on purpose (reversibility and prompt-cache
/// stability), so upstream ids that repeat across turns stay repeated.
/// Encoded ids reach Responses and Gemini upstreams unchanged if a session
/// later fails over to them; they are opaque ids there, which is fine.
pub(crate) fn anthropic_safe_tool_id(raw: &str) -> String {
    if raw.is_empty() {
        return format!(
            "{SYNTHESIZED_TOOL_ID_PREFIX}{}",
            uuid::Uuid::new_v4().simple()
        );
    }
    if is_anthropic_tool_id_charset(raw) && decode_encoded_tool_id(raw).is_none() {
        return raw.to_string();
    }
    format!(
        "{ENCODED_TOOL_ID_PREFIX}{}",
        URL_SAFE_NO_PAD.encode(raw.as_bytes())
    )
}

/// Reverse [`anthropic_safe_tool_id`] for ids sent back to a Chat upstream.
///
/// Decodes only a `ccsx_` id whose suffix is valid base64url-no-pad of UTF-8;
/// every other id is passed through unchanged.
pub(crate) fn upstream_tool_id(id: &str) -> Cow<'_, str> {
    match decode_encoded_tool_id(id) {
        Some(decoded) => Cow::Owned(decoded),
        None => Cow::Borrowed(id),
    }
}

/// Anthropic clients expect `stop_reason: "tool_use"` whenever a message
/// carries tool_use blocks. Chat upstreams often finish tool turns with
/// `finish_reason: "stop"`, so a mapped `end_turn` is promoted when tool_use
/// blocks were emitted; `max_tokens` and every other reason are kept.
pub(crate) fn promote_end_turn_for_tool_use(stop_reason: &str, has_tool_use: bool) -> &str {
    if has_tool_use && stop_reason == "end_turn" {
        "tool_use"
    } else {
        stop_reason
    }
}

/// Strip only a leading Claude Code attribution line from system text.
///
/// Claude Code can send dynamic `x-anthropic-billing-header` metadata at the
/// start of `system`. If forwarded into OpenAI Chat messages or Responses
/// `instructions`, the rotating `cch=` value changes the prompt prefix on every
/// request and prevents prefix cache reuse (#2350). Later occurrences are kept
/// to avoid deleting user-authored prompt text.
pub(crate) fn strip_leading_anthropic_billing_header(text: &str) -> &str {
    if !text.starts_with(ANTHROPIC_BILLING_HEADER_PREFIX) {
        return text;
    }

    let Some(line_end) = text
        .as_bytes()
        .iter()
        .position(|byte| *byte == b'\n' || *byte == b'\r')
    else {
        return "";
    };

    let bytes = text.as_bytes();
    let mut rest_start = line_end + 1;
    if bytes[line_end] == b'\r' && bytes.get(line_end + 1) == Some(&b'\n') {
        rest_start += 1;
    }

    let rest = &text[rest_start..];
    if let Some(stripped) = rest.strip_prefix("\r\n") {
        stripped
    } else if let Some(stripped) = rest.strip_prefix('\n') {
        stripped
    } else if let Some(stripped) = rest.strip_prefix('\r') {
        stripped
    } else {
        rest
    }
}

/// Detect OpenAI o-series reasoning models (o1, o3, o4-mini, etc.)
/// These models require `max_completion_tokens` instead of `max_tokens`.
pub fn is_openai_o_series(model: &str) -> bool {
    model.len() > 1
        && model.starts_with('o')
        && model.as_bytes().get(1).is_some_and(|b| b.is_ascii_digit())
}

/// Detect OpenAI models that support reasoning_effort.
///
/// Supported families:
/// - o-series: o1, o3, o4-mini, etc.
/// - GPT-5+: gpt-5, gpt-5.1, gpt-5.4, gpt-5-codex, etc.
pub fn supports_reasoning_effort(model: &str) -> bool {
    is_openai_o_series(model)
        || model
            .to_lowercase()
            .strip_prefix("gpt-")
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c.is_ascii_digit() && c >= '5')
}

/// Detect models that need `max_completion_tokens` instead of `max_tokens` on
/// Chat Completions.
///
/// OpenAI reasoning models (o-series and GPT-5+) reject `max_tokens` with HTTP
/// 400, so this is the same family as [`supports_reasoning_effort`]. The check
/// runs on the already-mapped upstream model name; vendor-prefixed names such
/// as OpenRouter's `openai/gpt-5` keep `max_tokens`.
///
/// Note: when the Copilot vendor lookup fails, Copilot requests fall back to
/// `openai_chat`, so bare `gpt-5*` models there also receive
/// `max_completion_tokens`. That Copilot accepts it is an untested assumption.
pub fn uses_max_completion_tokens(model: &str) -> bool {
    supports_reasoning_effort(model)
}

/// Resolve the appropriate OpenAI `reasoning_effort` from an Anthropic request body.
///
/// Priority:
/// 1. Explicit `output_config.effort` — preserves the user's intent directly.
///    `low`/`medium`/`high` map 1:1; `max` maps to `xhigh`
///    (supported by mainstream GPT models). Unknown values are ignored.
/// 2. Fallback: `thinking.type` + `budget_tokens`:
///    - `adaptive` → `xhigh` (adaptive = maximum reasoning effort)
///    - `enabled` with budget → `low` (<4 000) / `medium` (4 000–15 999) / `high` (≥16 000)
///    - `enabled` without budget → `high` (conservative default)
///    - `disabled` / absent → `None`
pub fn resolve_reasoning_effort(body: &Value) -> Option<&'static str> {
    // --- Priority 1: explicit output_config.effort ---
    if let Some(effort) = body
        .pointer("/output_config/effort")
        .and_then(|v| v.as_str())
    {
        return match effort {
            "low" => Some("low"),
            "medium" => Some("medium"),
            "high" => Some("high"),
            "max" => Some("xhigh"), // OpenAI xhigh = maximum reasoning effort
            _ => None,              // unknown value — do not inject
        };
    }

    // --- Priority 2: thinking.type + budget_tokens fallback ---
    let thinking = body.get("thinking")?;
    match thinking.get("type").and_then(|t| t.as_str()) {
        Some("adaptive") => Some("xhigh"),
        Some("enabled") => {
            let budget = thinking.get("budget_tokens").and_then(|b| b.as_u64());
            match budget {
                Some(b) if b < 4_000 => Some("low"),
                Some(b) if b < 16_000 => Some("medium"),
                Some(_) => Some("high"),
                None => Some("high"), // enabled but no budget — assume strong reasoning
            }
        }
        _ => None, // disabled or missing
    }
}

/// Anthropic 请求 → OpenAI Chat Completions 请求
///
/// 转换工具库 API：当前无生产调用方（连通性检查不再发真实请求，曾是其唯一 crate 内
/// 消费者），但保留其转换逻辑与下方测试套件，供代理转换路径复用 / 未来接线。
#[allow(dead_code)]
pub fn anthropic_to_openai(body: Value) -> Result<Value, ProxyError> {
    anthropic_to_openai_with_reasoning_content(body, false)
}

/// Anthropic 请求 → OpenAI Chat Completions 请求
///
/// `preserve_reasoning_content` 仅用于明确需要 Moonshot/Kimi/DeepSeek
/// `reasoning_content` 兼容字段的 provider。默认转换保持通用 OpenAI-compatible
/// 请求体，避免向严格后端发送未知字段。
pub fn anthropic_to_openai_with_reasoning_content(
    body: Value,
    preserve_reasoning_content: bool,
) -> Result<Value, ProxyError> {
    let mut result = json!({});

    // NOTE: 模型映射由上游统一处理（proxy::model_mapper），格式转换层只做结构转换。
    if let Some(model) = body.get("model").and_then(|m| m.as_str()) {
        result["model"] = json!(model);
    }

    let mut messages = Vec::new();

    // 处理 system prompt
    if let Some(system) = body.get("system") {
        if let Some(text) = system.as_str() {
            let text = strip_leading_anthropic_billing_header(text);
            if !text.is_empty() {
                messages.push(json!({"role": "system", "content": text}));
            }
        } else if let Some(arr) = system.as_array() {
            for msg in arr {
                if let Some(text) = msg.get("text").and_then(|t| t.as_str()) {
                    let text = strip_leading_anthropic_billing_header(text);
                    if text.is_empty() {
                        continue;
                    }
                    messages.push(json!({"role": "system", "content": text}));
                }
            }
        }
    }

    // 转换 messages
    if let Some(msgs) = body.get("messages").and_then(|m| m.as_array()) {
        for msg in msgs {
            let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("user");
            let content = msg.get("content");
            let converted = convert_message_to_openai(role, content, preserve_reasoning_content)?;
            messages.extend(converted);
        }
    }

    normalize_openai_system_messages(&mut messages);
    result["messages"] = json!(messages);

    // 转换参数 — o-series / GPT-5 等推理模型需要 max_completion_tokens
    let model = body.get("model").and_then(|m| m.as_str()).unwrap_or("");
    if let Some(v) = body.get("max_tokens") {
        if uses_max_completion_tokens(model) {
            result["max_completion_tokens"] = v.clone();
        } else {
            result["max_tokens"] = v.clone();
        }
    }
    if let Some(v) = body.get("temperature") {
        result["temperature"] = v.clone();
    }
    if let Some(v) = body.get("top_p") {
        result["top_p"] = v.clone();
    }
    if let Some(v) = body.get("stop_sequences") {
        result["stop"] = v.clone();
    }
    if let Some(v) = body.get("stream") {
        result["stream"] = v.clone();
    }

    // Map Anthropic thinking → OpenAI reasoning_effort
    if supports_reasoning_effort(model) {
        if let Some(effort) = resolve_reasoning_effort(&body) {
            result["reasoning_effort"] = json!(effort);
        }
    }

    // 转换 tools (过滤 BatchTool)
    if let Some(tools) = body.get("tools").and_then(|t| t.as_array()) {
        let openai_tools: Vec<Value> = tools
            .iter()
            .filter(|t| t.get("type").and_then(|v| v.as_str()) != Some("BatchTool"))
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.get("name").and_then(|n| n.as_str()).unwrap_or(""),
                        "description": t.get("description"),
                        "parameters": clean_schema(t.get("input_schema").cloned().unwrap_or(json!({})))
                    }
                })
            })
            .collect();

        if !openai_tools.is_empty() {
            result["tools"] = json!(openai_tools);
        }
    }

    if let Some(v) = body.get("tool_choice") {
        result["tool_choice"] = map_tool_choice_to_chat(v);
    }

    Ok(result)
}

/// 为 OpenAI Chat Completions 流式请求注入 `stream_options.include_usage`。
///
/// OpenAI 兼容上游在流式下默认不在 SSE 里返回 usage，必须显式声明 include_usage
/// 才会在末尾吐 usage chunk。缺这一注入会导致流式请求的 token/成本/缓存全部漏记
/// （input/output/cache 全为 0）。保留客户端可能透传的其它 stream_options 字段，
/// 仅补 include_usage；非流式请求不动。
///
/// 由 Claude→openai_chat（claude.rs）与 Codex Responses→Chat（transform_codex_chat.rs）
/// 两条转换路径共用，确保两个客户端方向行为一致。
pub(crate) fn inject_openai_stream_include_usage(result: &mut Value) {
    let is_stream = result
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !is_stream {
        return;
    }
    match result.get_mut("stream_options") {
        Some(Value::Object(opts)) => {
            opts.insert("include_usage".to_string(), json!(true));
        }
        _ => {
            result["stream_options"] = json!({ "include_usage": true });
        }
    }
}

/// Translate an Anthropic `tool_choice` into the OpenAI Chat Completions form.
///
/// Anthropic forms:
///   "auto" / "any" / "none"           (string enum)
///   {"type": "auto" | "any" | "none"}
///   {"type": "tool", "name": "<X>"}
///
/// OpenAI Chat forms:
///   "auto" / "none" / "required"      (note: no "any" — use "required")
///   {"type": "function", "function": {"name": "<X>"}}
///
/// The Responses API uses a flatter `{"type":"function","name":"X"}` selector,
/// so it has a sibling `map_tool_choice_to_responses` in `transform_responses.rs`.
/// Keep the two in sync.
fn map_tool_choice_to_chat(tool_choice: &Value) -> Value {
    match tool_choice {
        Value::String(s) => match s.as_str() {
            "any" => json!("required"),
            _ => json!(s),
        },
        Value::Object(obj) => match obj.get("type").and_then(|t| t.as_str()) {
            Some("any") => json!("required"),
            Some("auto") => json!("auto"),
            Some("none") => json!("none"),
            Some("tool") => {
                let name = obj.get("name").and_then(|n| n.as_str()).unwrap_or("");
                json!({
                    "type": "function",
                    "function": { "name": name }
                })
            }
            _ => tool_choice.clone(),
        },
        _ => tool_choice.clone(),
    }
}

fn normalize_openai_system_messages(messages: &mut Vec<Value>) {
    let system_count = messages
        .iter()
        .filter(|message| message.get("role").and_then(|value| value.as_str()) == Some("system"))
        .count();

    if system_count == 0 {
        return;
    }

    if system_count == 1 {
        if let Some(index) = messages.iter().position(|message| {
            message.get("role").and_then(|value| value.as_str()) == Some("system")
        }) {
            if index > 0 {
                let message = messages.remove(index);
                messages.insert(0, message);
            }
        }
        return;
    }

    let mut parts = Vec::new();
    messages.retain(|message| {
        if message.get("role").and_then(|value| value.as_str()) != Some("system") {
            return true;
        }

        match message.get("content") {
            Some(Value::String(text)) if !text.is_empty() => parts.push(text.clone()),
            Some(Value::Array(content_parts)) => {
                let text = content_parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            _ => {}
        }

        false
    });

    if !parts.is_empty() {
        messages.insert(0, json!({"role": "system", "content": parts.join("\n")}));
    }
}

/// Convert an Anthropic image block to a Chat Completions `image_url` part.
///
/// A base64 source (or one without a type) with non-empty data becomes a data
/// URL; a `url` source with an http(s) URL is passed through. Anything else
/// returns `None` so the caller can emit a text placeholder instead of an
/// empty `data:…;base64,` URL.
fn anthropic_image_to_chat_part(block: &Value) -> Option<Value> {
    let source = block.get("source")?;
    let url = match source.get("type").and_then(Value::as_str) {
        Some("base64") | None => {
            let data = source
                .get("data")
                .and_then(Value::as_str)
                .filter(|data| !data.is_empty())?;
            let media_type = source
                .get("media_type")
                .and_then(Value::as_str)
                .filter(|media_type| !media_type.is_empty())
                .unwrap_or("image/png");
            format!("data:{media_type};base64,{data}")
        }
        Some("url") => source
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))?
            .to_string(),
        Some(_) => return None,
    };
    Some(json!({"type": "image_url", "image_url": {"url": url}}))
}

/// Text placeholder for an image block that cannot be sent to a Chat upstream.
fn unsupported_image_placeholder(block: &Value) -> String {
    let source_type = block
        .pointer("/source/type")
        .and_then(Value::as_str)
        .unwrap_or("missing");
    log::warn!("[Claude/OpenAI] Image block with unsupported {source_type} source replaced by a placeholder");
    format!("[image omitted: unsupported {source_type} source]")
}

/// Convert an Anthropic document block to plain-text pieces for a Chat upstream.
///
/// `text` sources yield their data and `content` sources their text blocks.
/// Everything else (base64 PDF, url, file) becomes a placeholder so the
/// document is never dropped silently. Chat `file` parts are not used: many
/// compatible servers reject them.
fn anthropic_document_to_chat_texts(block: &Value) -> Vec<String> {
    let source = block.get("source");
    let source_type = source
        .and_then(|source| source.get("type"))
        .and_then(Value::as_str);
    match (source_type, source) {
        (Some("text"), Some(source)) => {
            if let Some(data) = source.get("data").and_then(Value::as_str) {
                // An empty plain-text document has nothing to send.
                return if data.is_empty() {
                    Vec::new()
                } else {
                    vec![data.to_string()]
                };
            }
        }
        (Some("content"), Some(source)) => {
            let texts: Vec<String> = match source.get("content") {
                Some(Value::String(text)) => vec![text.clone()],
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .map(ToString::to_string)
                    .collect(),
                _ => Vec::new(),
            };
            let texts: Vec<String> = texts.into_iter().filter(|text| !text.is_empty()).collect();
            if !texts.is_empty() {
                return texts;
            }
        }
        _ => {}
    }

    let label = block
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty())
        .or_else(|| {
            source
                .and_then(|source| source.get("media_type"))
                .and_then(Value::as_str)
                .filter(|media_type| !media_type.is_empty())
        })
        .unwrap_or("document");
    log::warn!(
        "[Claude/OpenAI] Document block with unsupported {} source replaced by a placeholder",
        source_type.unwrap_or("missing")
    );
    vec![format!(
        "[document omitted: {label} is not supported on this upstream]"
    )]
}

/// Convert an Anthropic `tool_result` into the Chat `tool` message content and
/// the media parts that must follow in a user message.
///
/// String content is kept byte-for-byte. Array content becomes its text
/// (text blocks, document text and placeholders joined with `\n`) while
/// images are returned separately, so no base64 payload ever lands in a
/// `tool` message. Other values keep their canonical JSON form. `is_error`
/// is surfaced with an `Error: ` prefix.
fn convert_tool_result_to_chat(block: &Value) -> (String, Vec<Value>) {
    let is_error = block.get("is_error").and_then(Value::as_bool) == Some(true);
    let mut media = Vec::new();
    let text = match block.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => {
            let mut texts: Vec<String> = Vec::new();
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(text) = part
                            .get("text")
                            .and_then(Value::as_str)
                            .filter(|text| !text.is_empty())
                        {
                            texts.push(text.to_string());
                        }
                    }
                    Some("image") => match anthropic_image_to_chat_part(part) {
                        Some(image) => media.push(image),
                        None => texts.push(unsupported_image_placeholder(part)),
                    },
                    Some("document") => texts.extend(anthropic_document_to_chat_texts(part)),
                    _ => texts.push(canonical_json_string(part)),
                }
            }
            let text = texts.join("\n");
            if text.is_empty() && !media.is_empty() {
                "[see attached media]".to_string()
            } else {
                text
            }
        }
        Some(value) => canonical_json_string(value),
        None => String::new(),
    };

    let text = if is_error {
        if text.is_empty() {
            "Error".to_string()
        } else {
            format!("Error: {text}")
        }
    } else {
        text
    };
    (text, media)
}

/// 转换单条消息到 OpenAI 格式（可能产生多条消息）
fn convert_message_to_openai(
    role: &str,
    content: Option<&Value>,
    preserve_reasoning_content: bool,
) -> Result<Vec<Value>, ProxyError> {
    let mut result = Vec::new();

    let content = match content {
        Some(c) => c,
        None => {
            result.push(json!({"role": role, "content": null}));
            return Ok(result);
        }
    };

    // 字符串内容
    if let Some(text) = content.as_str() {
        result.push(json!({"role": role, "content": text}));
        return Ok(result);
    }

    // 数组内容（多模态/工具调用）
    if let Some(blocks) = content.as_array() {
        let mut content_parts = Vec::new();
        let mut tool_calls = Vec::new();
        // reasoning_parts: 仅在兼容 Moonshot/Kimi/DeepSeek thinking tool-call 路径时
        // 生成 reasoning_content，通用 OpenAI-compatible 路径不发送该非标准字段。
        let mut reasoning_parts = Vec::new();

        for block in blocks {
            let block_type = block.get("type").and_then(|t| t.as_str()).unwrap_or("");

            match block_type {
                "text" => {
                    if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                        content_parts.push(json!({"type": "text", "text": text}));
                    }
                }
                "image" => match anthropic_image_to_chat_part(block) {
                    Some(image) => content_parts.push(image),
                    None => content_parts.push(
                        json!({"type": "text", "text": unsupported_image_placeholder(block)}),
                    ),
                },
                "document" => {
                    for text in anthropic_document_to_chat_texts(block) {
                        content_parts.push(json!({"type": "text", "text": text}));
                    }
                }
                "tool_use" => {
                    let id =
                        upstream_tool_id(block.get("id").and_then(|i| i.as_str()).unwrap_or(""));
                    let name = block.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    let input = block.get("input").cloned().unwrap_or(json!({}));
                    tool_calls.push(json!({
                        "id": id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": canonical_json_string(&input)
                        }
                    }));
                }
                "tool_result" => {
                    // tool_result 变成单独的 tool role 消息；其中的图片不能放进 tool 消息
                    // （Chat 的 tool content 只支持文本），改为附加到本条消息的 content_parts，
                    // 由其在所有 tool 消息之后作为一条 user 消息发出，保持 tool 消息连续。
                    let tool_use_id = upstream_tool_id(
                        block
                            .get("tool_use_id")
                            .and_then(|i| i.as_str())
                            .unwrap_or(""),
                    );
                    let (content_str, media) = convert_tool_result_to_chat(block);
                    result.push(json!({
                        "role": "tool",
                        "tool_call_id": tool_use_id,
                        "content": content_str
                    }));
                    if !media.is_empty() {
                        content_parts.push(json!({
                            "type": "text",
                            "text": format!("[attachments from tool_result {tool_use_id}]")
                        }));
                        content_parts.extend(media);
                    }
                }
                "thinking" => {
                    // 提取 thinking 内容，后续可作为 reasoning_content 传给需要它的上游。
                    if let Some(thinking) = block.get("thinking").and_then(|t| t.as_str()) {
                        if !thinking.is_empty() {
                            reasoning_parts.push(thinking.to_string());
                        }
                    }
                }
                "redacted_thinking" if preserve_reasoning_content => {
                    // Claude Code encrypts historical thinking into redacted_thinking blocks.
                    // MiMo/DeepSeek require non-empty reasoning_content on assistant tool-call
                    // messages, so inject a minimal placeholder when the real content is
                    // unavailable. Skip when preserve_reasoning_content is off (generic
                    // OpenAI-compatible path).
                    reasoning_parts.push("[redacted thinking]".to_string());
                }
                _ => {}
            }
        }

        // 添加带内容和/或工具调用的消息
        if !content_parts.is_empty() || !tool_calls.is_empty() {
            let mut msg = json!({"role": role});

            // 内容处理
            if content_parts.is_empty() {
                msg["content"] = Value::Null;
            } else if content_parts.len() == 1 {
                // 单 text block 简化为纯字符串
                if let Some(text) = content_parts[0].get("text") {
                    msg["content"] = text.clone();
                } else {
                    msg["content"] = json!(content_parts);
                }
            } else {
                msg["content"] = json!(content_parts);
            }

            // 工具调用
            if !tool_calls.is_empty() {
                msg["tool_calls"] = json!(tool_calls);
            }

            if preserve_reasoning_content && role == "assistant" && !tool_calls.is_empty() {
                let reasoning_content = if reasoning_parts.is_empty() {
                    "tool call".to_string()
                } else {
                    reasoning_parts.join("\n")
                };
                msg["reasoning_content"] = json!(reasoning_content);
            }

            result.push(msg);
        }

        return Ok(result);
    }

    // 其他情况直接透传
    result.push(json!({"role": role, "content": content}));
    Ok(result)
}

/// 清理工具参数的 JSON schema，并为根 schema 补齐 OpenAI 要求的 object 类型。
pub fn clean_schema(schema: Value) -> Value {
    clean_schema_inner(schema, true)
}

fn clean_schema_inner(mut schema: Value, is_root: bool) -> Value {
    if let Some(obj) = schema.as_object_mut() {
        let missing_type = is_root && !obj.contains_key("type");
        if missing_type {
            obj.insert("type".to_string(), json!("object"));
        }
        if missing_type && !obj.contains_key("properties") {
            obj.insert("properties".to_string(), json!({}));
        }

        // 移除 "format": "uri"
        if obj.get("format").and_then(|v| v.as_str()) == Some("uri") {
            obj.remove("format");
        }

        // 递归清理嵌套 schema
        if let Some(properties) = obj.get_mut("properties").and_then(|v| v.as_object_mut()) {
            for (_, value) in properties.iter_mut() {
                *value = clean_schema_inner(value.clone(), false);
            }
        }

        if let Some(items) = obj.get_mut("items") {
            *items = clean_schema_inner(items.clone(), false);
        }
    }
    schema
}

/// OpenAI 响应 → Anthropic 响应
/// Map an OpenAI Chat Completions `usage` object to Anthropic usage.
///
/// OpenAI `prompt_tokens` includes cached tokens while Anthropic `input_tokens`
/// does not, so cache reads and writes are subtracted (saturating) to make
/// `input_tokens` the fresh input: input + cache_read + cache_creation ==
/// prompt_tokens for inclusive upstreams. This path is billed as
/// app_type="claude" (the calculator does not subtract again), so not
/// subtracting would count cached tokens twice.
///
/// Direct Anthropic-style `cache_read_input_tokens` /
/// `cache_creation_input_tokens` win over the nested OpenAI details
/// (`prompt_tokens_details.cached_tokens`, `.cache_write_tokens`, then
/// `input_tokens_details.cache_write_tokens`). `null` or missing numbers count
/// as absent, and cache keys are only emitted when > 0. Shared by the
/// streaming and non-streaming Chat → Anthropic converters.
pub(crate) fn openai_usage_to_anthropic(usage: &Value) -> Value {
    let number_at = |path: &str| usage.pointer(path).and_then(Value::as_u64);
    let cached = number_at("/cache_read_input_tokens")
        .or_else(|| number_at("/prompt_tokens_details/cached_tokens"))
        .unwrap_or(0);
    let cache_creation = number_at("/cache_creation_input_tokens")
        .or_else(|| number_at("/prompt_tokens_details/cache_write_tokens"))
        .or_else(|| number_at("/input_tokens_details/cache_write_tokens"))
        .unwrap_or(0);
    let input_tokens = number_at("/prompt_tokens")
        .unwrap_or(0)
        .saturating_sub(cached)
        .saturating_sub(cache_creation);
    let output_tokens = number_at("/completion_tokens").unwrap_or(0);

    let mut usage_json = json!({
        "input_tokens": input_tokens,
        "output_tokens": output_tokens
    });
    if cached > 0 {
        usage_json["cache_read_input_tokens"] = json!(cached);
    }
    if cache_creation > 0 {
        usage_json["cache_creation_input_tokens"] = json!(cache_creation);
    }
    usage_json
}

/// Split a leading inline `<think>…</think>` (R1-style models, vLLM without a
/// reasoning parser) out of Chat `content` into Anthropic blocks: a thinking
/// block, then a text block for the answer. An unterminated `<think>` yields a
/// thinking block only. Returns `None` when the content does not start with
/// `<think>`. Empty pieces produce no block.
fn inline_think_blocks(text: &str) -> Option<Vec<Value>> {
    let (reasoning, answer) = match split_leading_think_block(text) {
        Some(split) => split,
        None => (strip_leading_think_open_tag(text)?, String::new()),
    };
    let mut blocks = Vec::new();
    if !reasoning.is_empty() {
        blocks.push(json!({"type": "thinking", "thinking": reasoning}));
    }
    if !answer.is_empty() {
        blocks.push(json!({"type": "text", "text": answer}));
    }
    Some(blocks)
}

pub fn openai_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    let choices = body
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| ProxyError::TransformError("No choices in response".to_string()))?;

    let choice = choices
        .first()
        .ok_or_else(|| ProxyError::TransformError("Empty choices array".to_string()))?;

    let message = choice
        .get("message")
        .ok_or_else(|| ProxyError::TransformError("No message in choice".to_string()))?;

    let mut content = Vec::new();
    let mut has_tool_use = false;

    // 思考内容：DeepSeek 使用 message.reasoning_content，OpenRouter 等使用
    // message.reasoning（字符串或对象）或 reasoning_details。
    let reasoning_field = extract_reasoning_field_text(message);
    let has_reasoning_field = reasoning_field.is_some();
    if let Some(reasoning) = reasoning_field {
        content.push(json!({"type": "thinking", "thinking": reasoning}));
    }

    // 文本/拒绝内容
    if let Some(msg_content) = message.get("content") {
        if let Some(text) = msg_content.as_str() {
            // 无独立 reasoning 字段时，正文开头的内联 <think>…</think> 拆为 thinking 块。
            let inline_think = if has_reasoning_field {
                None
            } else {
                inline_think_blocks(text)
            };
            if let Some(blocks) = inline_think {
                content.extend(blocks);
            } else if !text.is_empty() {
                content.push(json!({"type": "text", "text": text}));
            }
        } else if let Some(parts) = msg_content.as_array() {
            for part in parts {
                let part_type = part.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match part_type {
                    "text" | "output_text" => {
                        if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                            if !text.is_empty() {
                                content.push(json!({"type": "text", "text": text}));
                            }
                        }
                    }
                    "refusal" => {
                        if let Some(refusal) = part.get("refusal").and_then(|r| r.as_str()) {
                            if !refusal.is_empty() {
                                content.push(json!({"type": "text", "text": refusal}));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Some providers put refusal at message-level.
    if let Some(refusal) = message.get("refusal").and_then(|r| r.as_str()) {
        if !refusal.is_empty() {
            content.push(json!({"type": "text", "text": refusal}));
        }
    }

    // 工具调用（tool_calls）
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        if !tool_calls.is_empty() {
            has_tool_use = true;
        }
        for tc in tool_calls {
            let id = anthropic_safe_tool_id(tc.get("id").and_then(|i| i.as_str()).unwrap_or(""));
            let empty_obj = json!({});
            let func = tc.get("function").unwrap_or(&empty_obj);
            let name = func.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args_str = func
                .get("arguments")
                .and_then(|a| a.as_str())
                .unwrap_or("{}");
            let input: Value = serde_json::from_str(args_str).unwrap_or(json!({}));

            content.push(json!({
                "type": "tool_use",
                "id": id,
                "name": name,
                "input": input
            }));
        }
    }
    // 兼容旧格式（function_call）
    if !has_tool_use {
        if let Some(function_call) = message.get("function_call") {
            let id = anthropic_safe_tool_id(
                function_call
                    .get("id")
                    .and_then(|i| i.as_str())
                    .unwrap_or(""),
            );
            let name = function_call
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("");
            let has_arguments = function_call.get("arguments").is_some();

            let input = match function_call.get("arguments") {
                Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
                _ => json!({}),
            };

            if !name.is_empty() || has_arguments {
                content.push(json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input
                }));
                has_tool_use = true;
            }
        }
    }

    // 映射 finish_reason → stop_reason；含 tool_use 块时 end_turn 提升为 tool_use
    let stop_reason = choice
        .get("finish_reason")
        .and_then(|r| r.as_str())
        .map(|r| match r {
            "stop" => "end_turn",
            "length" => "max_tokens",
            "tool_calls" | "function_call" => "tool_use",
            "content_filter" => "end_turn",
            other => {
                log::warn!(
                    "[Claude/OpenAI] Unknown finish_reason in non-streaming response: {other}"
                );
                "end_turn"
            }
        })
        .map(|reason| promote_end_turn_for_tool_use(reason, has_tool_use))
        .or(if has_tool_use { Some("tool_use") } else { None });

    // usage — map cache tokens from OpenAI format to Anthropic format
    let usage_json = openai_usage_to_anthropic(body.get("usage").unwrap_or(&Value::Null));

    let result = json!({
        "id": body.get("id").and_then(|i| i.as_str()).unwrap_or(""),
        "type": "message",
        "role": "assistant",
        "content": content,
        "model": body.get("model").and_then(|m| m.as_str()).unwrap_or(""),
        "stop_reason": stop_reason,
        "stop_sequence": null,
        "usage": usage_json
    });

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_anthropic_to_openai_simple() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["model"], "claude-3-opus");
        assert_eq!(result["max_tokens"], 1024);
        assert_eq!(result["messages"][0]["role"], "user");
        assert_eq!(result["messages"][0]["content"], "Hello");
    }

    #[test]
    fn test_anthropic_to_openai_with_system() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": "You are a helpful assistant.",
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "You are a helpful assistant."
        );
        assert_eq!(result["messages"][1]["role"], "user");
    }

    #[test]
    fn test_anthropic_to_openai_strips_leading_billing_header_from_system_string() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nYou are a helpful assistant.",
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "You are a helpful assistant."
        );
        assert_eq!(result["messages"][1]["role"], "user");
    }

    #[test]
    fn test_anthropic_to_openai_strips_billing_header_from_system_array_parts() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n"},
                {"type": "text", "text": "Stable prompt"}
            ],
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(result["messages"][0]["content"], "Stable prompt");
        assert_eq!(result["messages"][1]["role"], "user");
    }

    #[test]
    fn test_anthropic_to_openai_preserves_prompt_after_billing_header_in_same_part() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1.119.47e; cc_entrypoint=sdk-cli; cch=a7754;\n\nStable prompt part 1"},
                {"type": "text", "text": "Stable prompt part 2"}
            ],
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "Stable prompt part 1\nStable prompt part 2"
        );
        assert_eq!(result["messages"][1]["role"], "user");
    }

    #[test]
    fn test_anthropic_to_openai_keeps_non_leading_billing_header_text() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": "Keep this literal:\nx-anthropic-billing-header: example",
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "Keep this literal:\nx-anthropic-billing-header: example"
        );
    }

    #[test]
    fn test_anthropic_to_openai_with_tools() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "What's the weather?"}],
            "tools": [{
                "name": "get_weather",
                "description": "Get weather info",
                "input_schema": {"type": "object", "properties": {"location": {"type": "string"}}}
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["tools"][0]["type"], "function");
        assert_eq!(result["tools"][0]["function"]["name"], "get_weather");
        assert_eq!(
            result["tools"][0]["function"]["parameters"]["type"],
            json!("object")
        );
        assert_eq!(
            result["tools"][0]["function"]["parameters"]["properties"]["location"]["type"],
            json!("string")
        );
    }

    #[test]
    fn test_anthropic_to_openai_defaults_missing_tool_schema_type() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "What's the weather?"}],
            "tools": [{
                "name": "get_weather",
                "description": "Get weather info",
                "input_schema": {"properties": {"location": {"type": "string"}}}
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        let parameters = &result["tools"][0]["function"]["parameters"];
        assert_eq!(parameters["type"], json!("object"));
        assert_eq!(
            parameters["properties"]["location"]["type"],
            json!("string")
        );
    }

    #[test]
    fn test_anthropic_to_openai_defaults_empty_tool_schema() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "Do work"}],
            "tools": [{"name": "do_work", "input_schema": {}}]
        });

        let result = anthropic_to_openai(input).unwrap();
        let parameters = &result["tools"][0]["function"]["parameters"];
        assert_eq!(parameters, &json!({"type": "object", "properties": {}}));
    }

    #[test]
    fn test_clean_schema_only_defaults_root_to_object() {
        let schema = json!({
            "properties": {
                "nullable_value": {
                    "anyOf": [{"type": "string"}, {"type": "null"}]
                },
                "list": {
                    "items": {"type": "string"}
                }
            }
        });

        let result = clean_schema(schema);
        assert_eq!(result["type"], json!("object"));
        assert_eq!(
            result["properties"]["nullable_value"],
            json!({"anyOf": [{"type": "string"}, {"type": "null"}]})
        );
        assert_eq!(
            result["properties"]["list"],
            json!({"items": {"type": "string"}})
        );
    }

    #[test]
    fn test_anthropic_to_openai_strips_cache_control_from_merged_system() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "Be concise.", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"].as_array().unwrap().len(), 2);
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "You are Claude Code.\nBe concise."
        );
        assert!(result["messages"][0].get("cache_control").is_none());
        assert_eq!(result["messages"][1]["role"], "user");
    }

    #[test]
    fn test_anthropic_to_openai_strips_cache_control_from_mixed_system() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "Be concise."}
            ],
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "You are Claude Code.\nBe concise."
        );
        assert!(result["messages"][0].get("cache_control").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_strips_cache_control_from_conflicting_system() {
        let input = json!({
            "model": "claude-3-sonnet",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": "Be concise.", "cache_control": {"type": "ephemeral", "ttl": "5m"}}
            ],
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["role"], "system");
        assert_eq!(
            result["messages"][0]["content"],
            "You are Claude Code.\nBe concise."
        );
        assert!(result["messages"][0].get("cache_control").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_tool_use() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "text", "text": "Let me check"},
                    {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
                ]
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["role"], "assistant");
        assert!(msg.get("tool_calls").is_some());
        assert_eq!(msg["tool_calls"][0]["id"], "call_123");
        assert!(msg.get("reasoning_content").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_tool_use_preserves_reasoning_content() {
        let input = json!({
            "model": "kimi-k2.6",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "I should call the tool."},
                    {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
                ]
            }]
        });

        let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["role"], "assistant");
        assert_eq!(msg["reasoning_content"], "I should call the tool.");
        assert!(msg.get("tool_calls").is_some());
        assert_eq!(msg["tool_calls"][0]["id"], "call_123");
    }

    #[test]
    fn test_anthropic_to_openai_tool_use_injects_placeholder_reasoning_content_when_missing() {
        let input = json!({
            "model": "kimi-k2.6",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
                ]
            }]
        });

        let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["role"], "assistant");
        assert_eq!(msg["reasoning_content"], "tool call");
        assert!(msg.get("tool_calls").is_some());
        assert_eq!(msg["tool_calls"][0]["id"], "call_123");
    }

    #[test]
    fn test_anthropic_to_openai_tool_use_uses_redacted_thinking_placeholder() {
        let input = json!({
            "model": "mimo-v2.5-pro",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "redacted_thinking", "data": "opaque"},
                    {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
                ]
            }]
        });

        let result = anthropic_to_openai_with_reasoning_content(input, true).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["reasoning_content"], "[redacted thinking]");
        assert_eq!(msg["tool_calls"][0]["id"], "call_123");
    }

    #[test]
    fn test_anthropic_to_openai_does_not_emit_reasoning_content_by_default() {
        let input = json!({
            "model": "gpt-5.4",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "I should call the tool."},
                    {"type": "tool_use", "id": "call_123", "name": "get_weather", "input": {"location": "Tokyo"}}
                ]
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["role"], "assistant");
        assert!(msg.get("tool_calls").is_some());
        assert!(msg.get("reasoning_content").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_skips_thinking_only_message() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "No visible content yet."}
                ]
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn test_anthropic_to_openai_tool_result() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "call_123", "content": "Sunny, 25°C"}
                ]
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        let msg = &result["messages"][0];
        assert_eq!(msg["role"], "tool");
        assert_eq!(msg["tool_call_id"], "call_123");
        assert_eq!(msg["content"], "Sunny, 25°C");
    }

    const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUg==";

    fn assert_no_base64_in_tool_messages(messages: &[Value]) {
        for message in messages.iter().filter(|message| message["role"] == "tool") {
            let content = message["content"]
                .as_str()
                .expect("tool content is a string");
            assert!(
                !content.contains(";base64,") && !content.contains(PNG_B64),
                "tool message must not carry base64 media: {content}"
            );
        }
    }

    fn tool_result_request(tool_results: Value) -> Value {
        json!({
            "model": "gpt-4o",
            "max_tokens": 1024,
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        {"type": "tool_use", "id": "call_1", "name": "screenshot", "input": {}},
                        {"type": "tool_use", "id": "call_2", "name": "screenshot", "input": {}}
                    ]
                },
                {"role": "user", "content": tool_results}
            ]
        })
    }

    #[test]
    fn tool_result_text_array_becomes_plain_text() {
        let input = tool_result_request(json!([{
            "type": "tool_result",
            "tool_use_id": "call_1",
            "content": [
                {"type": "text", "text": "line one"},
                {"type": "text", "text": "line two"}
            ]
        }]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1]["role"], "tool");
        assert_eq!(messages[1]["tool_call_id"], "call_1");
        assert_eq!(messages[1]["content"], "line one\nline two");
    }

    #[test]
    fn tool_result_image_is_moved_to_following_user_message() {
        let input = tool_result_request(json!([
            {
                "type": "tool_result",
                "tool_use_id": "call_1",
                "content": [
                    {"type": "text", "text": "Screenshot captured"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": PNG_B64}}
                ]
            },
            {"type": "text", "text": "What do you see?"}
        ]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_no_base64_in_tool_messages(messages);

        let roles: Vec<&str> = messages
            .iter()
            .map(|message| message["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, vec!["assistant", "tool", "user"]);
        assert_eq!(messages[1]["content"], "Screenshot captured");

        let parts = messages[2]["content"]
            .as_array()
            .expect("media keeps an array");
        assert_eq!(
            parts[0],
            json!({"type": "text", "text": "[attachments from tool_result call_1]"})
        );
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(
            parts[1]["image_url"]["url"],
            format!("data:image/png;base64,{PNG_B64}")
        );
        assert_eq!(
            parts[2],
            json!({"type": "text", "text": "What do you see?"})
        );

        // An image-only tool result gets a non-empty placeholder text.
        let input = tool_result_request(json!([{
            "type": "tool_result",
            "tool_use_id": "call_1",
            "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": PNG_B64}}
            ]
        }]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_no_base64_in_tool_messages(messages);
        assert_eq!(messages[1]["content"], "[see attached media]");
        let parts = messages[2]["content"]
            .as_array()
            .expect("media keeps an array");
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts[1]["image_url"]["url"],
            format!("data:image/jpeg;base64,{PNG_B64}")
        );
    }

    #[test]
    fn tool_result_images_follow_all_tool_messages_of_parallel_calls() {
        let input = tool_result_request(json!([
            {
                "type": "tool_result",
                "tool_use_id": "call_1",
                "content": [
                    {"type": "text", "text": "first"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": PNG_B64}}
                ]
            },
            {
                "type": "tool_result",
                "tool_use_id": "call_2",
                "content": [
                    {"type": "image", "source": {"type": "url", "url": "https://example.com/b.png"}}
                ]
            }
        ]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_no_base64_in_tool_messages(messages);

        let roles: Vec<&str> = messages
            .iter()
            .map(|message| message["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, vec!["assistant", "tool", "tool", "user"]);
        assert_eq!(messages[1]["tool_call_id"], "call_1");
        assert_eq!(messages[2]["tool_call_id"], "call_2");
        assert_eq!(messages[2]["content"], "[see attached media]");

        let parts = messages[3]["content"].as_array().unwrap();
        let summary: Vec<String> = parts
            .iter()
            .map(|part| match part["type"].as_str().unwrap() {
                "text" => part["text"].as_str().unwrap().to_string(),
                _ => "<image>".to_string(),
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                "[attachments from tool_result call_1]",
                "<image>",
                "[attachments from tool_result call_2]",
                "<image>"
            ]
        );
        assert_eq!(parts[3]["image_url"]["url"], "https://example.com/b.png");
    }

    #[test]
    fn tool_result_is_error_is_prefixed() {
        let input = tool_result_request(json!([
            {"type": "tool_result", "tool_use_id": "call_1", "content": "command not found", "is_error": true},
            {
                "type": "tool_result",
                "tool_use_id": "call_2",
                "content": [{"type": "text", "text": "exit 1"}],
                "is_error": true
            }
        ]));
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][1]["content"], "Error: command not found");
        assert_eq!(result["messages"][2]["content"], "Error: exit 1");

        let input = tool_result_request(json!([
            {"type": "tool_result", "tool_use_id": "call_1", "is_error": true},
            {"type": "tool_result", "tool_use_id": "call_2", "content": "fine", "is_error": false}
        ]));
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][1]["content"], "Error");
        assert_eq!(result["messages"][2]["content"], "fine");
    }

    #[test]
    fn tool_result_string_content_is_unchanged() {
        let raw = "  {\"not\": \"parsed\"}\n\ttrailing spaces   \n[{\"type\":\"text\"}]";
        let input = tool_result_request(json!([
            {"type": "tool_result", "tool_use_id": "call_1", "content": raw}
        ]));
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][1]["content"].as_str(), Some(raw));
        assert_eq!(result["messages"].as_array().unwrap().len(), 2);

        // Other non-string, non-array values keep their canonical JSON form.
        let input = tool_result_request(json!([
            {"type": "tool_result", "tool_use_id": "call_1", "content": {"b": 1, "a": 2}}
        ]));
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][1]["content"], "{\"a\":2,\"b\":1}");
    }

    #[test]
    fn url_image_source_maps_to_image_url() {
        let input = json!({
            "model": "gpt-4o",
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "text", "text": "Describe"},
                    {"type": "image", "source": {"type": "url", "url": "https://example.com/cat.png"}}
                ]
            }]
        });
        let result = anthropic_to_openai(input).unwrap();
        let parts = result["messages"][0]["content"].as_array().unwrap();
        assert_eq!(
            parts[1],
            json!({"type": "image_url", "image_url": {"url": "https://example.com/cat.png"}})
        );
        assert!(!result.to_string().contains(";base64,"));
    }

    #[test]
    fn unsupported_image_source_becomes_placeholder() {
        let input = json!({
            "model": "gpt-4o",
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "image", "source": {"type": "file", "file_id": "file_123"}},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": ""}},
                    {"type": "image", "source": {"type": "url", "url": "ftp://example.com/x.png"}}
                ]
            }]
        });
        let result = anthropic_to_openai(input).unwrap();
        let parts = result["messages"][0]["content"].as_array().unwrap();
        let texts: Vec<&str> = parts
            .iter()
            .map(|part| {
                assert_eq!(part["type"], "text");
                part["text"].as_str().unwrap()
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                "[image omitted: unsupported file source]",
                "[image omitted: unsupported base64 source]",
                "[image omitted: unsupported url source]"
            ]
        );
        assert!(!result.to_string().contains(";base64,"));

        // Inside a tool_result the placeholder stays in the tool text.
        let input = tool_result_request(json!([{
            "type": "tool_result",
            "tool_use_id": "call_1",
            "content": [{"type": "image", "source": {"type": "file", "file_id": "file_9"}}]
        }]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(
            messages[1]["content"],
            "[image omitted: unsupported file source]"
        );
    }

    #[test]
    fn text_document_becomes_text_part() {
        let input = json!({
            "model": "gpt-4o",
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "document", "source": {"type": "text", "media_type": "text/plain", "data": "Plain doc body"}, "title": "notes.txt"},
                    {"type": "document", "source": {"type": "content", "content": [
                        {"type": "text", "text": "Chunk A"},
                        {"type": "text", "text": "Chunk B"}
                    ]}},
                    {"type": "text", "text": "Summarize"}
                ]
            }]
        });
        let result = anthropic_to_openai(input).unwrap();
        let parts = result["messages"][0]["content"].as_array().unwrap();
        let texts: Vec<&str> = parts
            .iter()
            .map(|part| part["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            vec!["Plain doc body", "Chunk A", "Chunk B", "Summarize"]
        );

        // A single text document collapses to a plain string like any single text part.
        let input = json!({
            "model": "gpt-4o",
            "messages": [{
                "role": "user",
                "content": [{"type": "document", "source": {"type": "text", "media_type": "text/plain", "data": "Only doc"}}]
            }]
        });
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][0]["content"], "Only doc");

        // Documents inside a tool_result are kept as tool text.
        let input = tool_result_request(json!([{
            "type": "tool_result",
            "tool_use_id": "call_1",
            "content": [
                {"type": "text", "text": "Fetched:"},
                {"type": "document", "source": {"type": "text", "media_type": "text/plain", "data": "page text"}}
            ]
        }]));
        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["messages"][1]["content"], "Fetched:\npage text");
    }

    #[test]
    fn pdf_document_becomes_placeholder_not_dropped() {
        let input = json!({
            "model": "gpt-4o",
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjQK"}, "title": "report.pdf"},
                    {"type": "document", "source": {"type": "url", "url": "https://example.com/x.pdf"}},
                    {"type": "text", "text": "Read these"}
                ]
            }]
        });
        let result = anthropic_to_openai(input).unwrap();
        let parts = result["messages"][0]["content"].as_array().unwrap();
        let texts: Vec<&str> = parts
            .iter()
            .map(|part| part["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            vec![
                "[document omitted: report.pdf is not supported on this upstream]",
                "[document omitted: document is not supported on this upstream]",
                "Read these"
            ]
        );
        assert!(!result.to_string().contains("JVBERi0xLjQK"));

        // A PDF inside a tool_result becomes a placeholder in the tool text, never base64.
        let input = tool_result_request(json!([{
            "type": "tool_result",
            "tool_use_id": "call_1",
            "content": [
                {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjQK"}}
            ]
        }]));
        let result = anthropic_to_openai(input).unwrap();
        let messages = result["messages"].as_array().unwrap();
        assert_no_base64_in_tool_messages(messages);
        assert_eq!(
            messages[1]["content"],
            "[document omitted: application/pdf is not supported on this upstream]"
        );
        assert!(!result.to_string().contains("JVBERi0xLjQK"));
    }

    #[test]
    fn test_openai_to_anthropic_simple() {
        let input = json!({
            "id": "chatcmpl-123",
            "object": "chat.completion",
            "created": 1234567890,
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello!"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });

        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["id"], "chatcmpl-123");
        assert_eq!(result["type"], "message");
        assert_eq!(result["content"][0]["type"], "text");
        assert_eq!(result["content"][0]["text"], "Hello!");
        assert_eq!(result["stop_reason"], "end_turn");
        assert_eq!(result["usage"]["input_tokens"], 10);
        assert_eq!(result["usage"]["output_tokens"], 5);
    }

    #[test]
    fn test_openai_to_anthropic_preserves_id_for_usage_dedup() {
        let input = json!({
            "id": "chatcmpl-claude-compatible",
            "object": "chat.completion",
            "model": "claude-sonnet-4-5",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello!"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });

        let result = openai_to_anthropic(input).unwrap();
        let usage = crate::proxy::usage::parser::TokenUsage::from_claude_response(&result)
            .expect("converted Anthropic response should parse usage");

        assert_eq!(
            usage.message_id.as_deref(),
            Some("chatcmpl-claude-compatible")
        );
        assert_eq!(
            usage.dedup_request_id(),
            "session:chatcmpl-claude-compatible"
        );
    }

    #[test]
    fn test_openai_to_anthropic_with_tool_calls() {
        let input = json!({
            "id": "chatcmpl-123",
            "object": "chat.completion",
            "created": 1234567890,
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_123",
                        "type": "function",
                        "function": {"name": "get_weather", "arguments": "{\"location\": \"Tokyo\"}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });

        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "tool_use");
        assert_eq!(result["content"][0]["id"], "call_123");
        assert_eq!(result["content"][0]["name"], "get_weather");
        assert_eq!(result["content"][0]["input"]["location"], "Tokyo");
        assert_eq!(result["stop_reason"], "tool_use");
    }

    #[test]
    fn test_deepseek_reasoning_content_round_trips_for_tool_calls() {
        let upstream_response = json!({
            "id": "chatcmpl-deepseek",
            "object": "chat.completion",
            "created": 1234567890,
            "model": "deepseek-v4-flash",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "reasoning_content": "Need the current date before calling weather.",
                    "content": "Let me check the date first.",
                    "tool_calls": [{
                        "id": "call_date",
                        "type": "function",
                        "function": {"name": "get_date", "arguments": "{}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}
        });

        let anthropic_response = openai_to_anthropic(upstream_response).unwrap();
        assert_eq!(anthropic_response["content"][0]["type"], "thinking");
        assert_eq!(
            anthropic_response["content"][0]["thinking"],
            "Need the current date before calling weather."
        );
        assert_eq!(anthropic_response["content"][1]["type"], "text");
        assert_eq!(anthropic_response["content"][2]["type"], "tool_use");
        assert_eq!(anthropic_response["content"][2]["id"], "call_date");

        let follow_up_request = json!({
            "model": "deepseek-v4-flash",
            "max_tokens": 1024,
            "messages": [{
                "role": "assistant",
                "content": anthropic_response["content"].clone()
            }]
        });
        let replayed = anthropic_to_openai_with_reasoning_content(follow_up_request, true).unwrap();
        let msg = &replayed["messages"][0];

        assert_eq!(
            msg["reasoning_content"],
            "Need the current date before calling weather."
        );
        assert_eq!(msg["tool_calls"][0]["id"], "call_date");
        assert_eq!(msg["tool_calls"][0]["function"]["name"], "get_date");
    }

    #[test]
    fn test_model_passthrough() {
        // 格式转换层只做结构转换，模型映射由上游 proxy::model_mapper 处理
        let input = json!({
            "model": "gpt-4o",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["model"], "gpt-4o");
    }

    #[test]
    fn test_anthropic_to_openai_does_not_inject_prompt_cache_key() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert!(result.get("prompt_cache_key").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_strips_all_cache_control() {
        let input = json!({
            "model": "claude-3-opus",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "System prompt", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "text", "text": "Hello", "cache_control": {"type": "ephemeral", "ttl": "5m"}}
                ]
            }],
            "tools": [{
                "name": "get_weather",
                "description": "Get weather",
                "input_schema": {"type": "object"},
                "cache_control": {"type": "ephemeral"}
            }]
        });

        let result = anthropic_to_openai(input).unwrap();
        // System message: no cache_control
        assert!(result["messages"][0].get("cache_control").is_none());
        // User message: content simplified to string (no cache_control → flat string)
        assert_eq!(result["messages"][1]["content"], "Hello");
        // Tool: no cache_control
        assert!(result["tools"][0].get("cache_control").is_none());
    }

    /// 精确复现 Issue #3805 报告的 400 错误场景:
    /// GLM/Qwen 等严格校验模型拒绝 cache_control 和 content 数组格式
    #[test]
    fn test_regression_gh3805_no_cache_control_leak_to_openai() {
        let input = json!({
            "model": "glm-5.1",
            "max_tokens": 1024,
            "system": [
                {"type": "text", "text": "You are helpful.", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "Hello", "cache_control": {"type": "ephemeral"}}
                ]}
            ],
            "tools": [{
                "name": "search",
                "description": "Search the web",
                "input_schema": {"type": "object"},
                "cache_control": {"type": "ephemeral"}
            }]
        });

        let result = anthropic_to_openai(input).unwrap();

        // 验证: messages 中不存在 cache_control
        for (i, msg) in result["messages"].as_array().unwrap().iter().enumerate() {
            assert!(
                msg.get("cache_control").is_none(),
                "messages[{i}] must not have cache_control"
            );
        }

        // 验证: content 中没有 cache_control
        for (i, msg) in result["messages"].as_array().unwrap().iter().enumerate() {
            if let Some(content) = msg.get("content") {
                assert!(
                    !content.is_array()
                        || content
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|part| part.get("cache_control").is_none()),
                    "messages[{i}] content parts must not have cache_control"
                );
            }
        }

        // 验证: system content 为纯字符串格式（不是数组）
        let sys_msg = &result["messages"][0];
        assert_eq!(sys_msg["role"], "system");
        assert!(
            sys_msg["content"].is_string(),
            "system content must be string, got: {}",
            sys_msg["content"]
        );

        // 验证: user content 为纯字符串格式（不是数组）
        let user_msg = &result["messages"][1];
        assert_eq!(user_msg["role"], "user");
        assert!(
            user_msg["content"].is_string(),
            "user content must be string, got: {}",
            user_msg["content"]
        );

        // 验证: tools 中不存在 cache_control
        if let Some(tools) = result["tools"].as_array() {
            for (i, tool) in tools.iter().enumerate() {
                assert!(
                    tool.get("cache_control").is_none(),
                    "tools[{i}] must not have cache_control"
                );
            }
        }
    }

    #[test]
    fn test_openai_to_anthropic_with_cache_tokens() {
        let input = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello!"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 50,
                "prompt_tokens_details": {
                    "cached_tokens": 80
                }
            }
        });

        let result = openai_to_anthropic(input).unwrap();
        // prompt_tokens(100) 含 cached(80)，转换后 input 应为 fresh = 100 - 80 = 20
        assert_eq!(result["usage"]["input_tokens"], 20);
        assert_eq!(result["usage"]["output_tokens"], 50);
        assert_eq!(result["usage"]["cache_read_input_tokens"], 80);
    }

    #[test]
    fn test_openai_to_anthropic_reads_openrouter_reasoning_field() {
        let input = json!({
            "id": "gen-1",
            "model": "openai/gpt-5",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "Answer.",
                    "reasoning": "Thinking it through."
                },
                "finish_reason": "stop"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "thinking");
        assert_eq!(result["content"][0]["thinking"], "Thinking it through.");
        assert_eq!(result["content"][1]["type"], "text");
        assert_eq!(result["content"][1]["text"], "Answer.");

        // Object-shaped reasoning is read too.
        let input = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "Answer.",
                    "reasoning": {"text": "Object reasoning."}
                },
                "finish_reason": "stop"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "thinking");
        assert_eq!(result["content"][0]["thinking"], "Object reasoning.");

        // reasoning_content still wins when both are present, and only one block is emitted.
        let input = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "Answer.",
                    "reasoning_content": "Preferred.",
                    "reasoning": "Duplicate."
                },
                "finish_reason": "stop"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        let thinking_blocks: Vec<&Value> = result["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|block| block["type"] == "thinking")
            .collect();
        assert_eq!(thinking_blocks.len(), 1);
        assert_eq!(thinking_blocks[0]["thinking"], "Preferred.");
    }

    #[test]
    fn test_openai_to_anthropic_reads_reasoning_details() {
        let input = json!({
            "id": "gen-2",
            "model": "anthropic/claude-sonnet-4",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "Done.",
                    "reasoning_details": [
                        {"type": "reasoning.text", "text": "Step one."},
                        {"type": "reasoning.encrypted", "data": "opaque"},
                        {"type": "reasoning.summary", "summary": "Step two."}
                    ]
                },
                "finish_reason": "stop"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "thinking");
        assert_eq!(result["content"][0]["thinking"], "Step one.\n\nStep two.");
        assert_eq!(result["content"][1]["text"], "Done.");
    }

    #[test]
    fn openai_usage_to_anthropic_handles_nulls() {
        let usage = openai_usage_to_anthropic(&json!({
            "prompt_tokens": null,
            "completion_tokens": 7,
            "cache_read_input_tokens": null,
            "prompt_tokens_details": {"cached_tokens": null, "cache_write_tokens": null},
            "input_tokens_details": {"cache_write_tokens": 3}
        }));
        assert_eq!(
            usage,
            json!({
                "input_tokens": 0,
                "output_tokens": 7,
                "cache_creation_input_tokens": 3
            })
        );

        // Null direct fields fall back to the nested OpenAI details.
        let usage = openai_usage_to_anthropic(&json!({
            "prompt_tokens": 100,
            "completion_tokens": null,
            "cache_read_input_tokens": null,
            "cache_creation_input_tokens": null,
            "prompt_tokens_details": {"cached_tokens": 30, "cache_write_tokens": 20}
        }));
        assert_eq!(
            usage,
            json!({
                "input_tokens": 50,
                "output_tokens": 0,
                "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 20
            })
        );

        // Entirely null / missing usage maps to zeros without cache keys.
        assert_eq!(
            openai_usage_to_anthropic(&Value::Null),
            json!({"input_tokens": 0, "output_tokens": 0})
        );
        assert_eq!(
            openai_usage_to_anthropic(&json!({"prompt_tokens_details": null})),
            json!({"input_tokens": 0, "output_tokens": 0})
        );
    }

    #[test]
    fn test_openai_to_anthropic_with_direct_cache_fields() {
        let input = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello!"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 50,
                "cache_read_input_tokens": 60,
                "cache_creation_input_tokens": 20
            }
        });

        let result = openai_to_anthropic(input).unwrap();
        // cache_read(60)+cache_creation(20) 均从 prompt(100) 扣除，fresh = 100 - 60 - 20 = 20
        // 守恒：input(20) + cache_read(60) + cache_creation(20) == prompt(100)
        assert_eq!(result["usage"]["input_tokens"], 20);
        assert_eq!(result["usage"]["cache_read_input_tokens"], 60);
        assert_eq!(result["usage"]["cache_creation_input_tokens"], 20);
    }

    #[test]
    fn test_openai_to_anthropic_clamps_input_when_cache_exceeds_prompt() {
        // prompt(100) < cache_read(60)+cache_creation(50)=110：saturating 钳到 0，防下溢。
        // 钉桩：阻止未来把 saturating_sub 误改成普通减法(debug panic / release wrap)。
        let input = json!({
            "id": "chatcmpl-uf",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "x"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 100,
                "completion_tokens": 10,
                "cache_read_input_tokens": 60,
                "cache_creation_input_tokens": 50
            }
        });
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["usage"]["input_tokens"], 0);
        assert_eq!(result["usage"]["cache_read_input_tokens"], 60);
        assert_eq!(result["usage"]["cache_creation_input_tokens"], 50);
    }

    #[test]
    fn test_openai_to_anthropic_finish_reason_content_filter_maps_end_turn() {
        let input = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Blocked"},
                "finish_reason": "content_filter"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 1}
        });

        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["stop_reason"], "end_turn");
    }

    #[test]
    fn test_openai_to_anthropic_with_legacy_function_call() {
        let input = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": null,
                    "function_call": {
                        "name": "get_weather",
                        "arguments": "{\"location\":\"Tokyo\"}"
                    }
                },
                "finish_reason": "function_call"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        });

        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "tool_use");
        assert_eq!(result["content"][0]["name"], "get_weather");
        assert_eq!(result["content"][0]["input"]["location"], "Tokyo");
        assert_eq!(result["stop_reason"], "tool_use");
    }

    fn chat_response_with_tool_calls(tool_calls: Value, finish_reason: &str) -> Value {
        json!({
            "id": "chatcmpl-tools",
            "model": "kimi-k2",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": "Let me check.",
                    "tool_calls": tool_calls
                },
                "finish_reason": finish_reason
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        })
    }

    fn is_anthropic_tool_id(id: &str) -> bool {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    }

    #[test]
    fn test_openai_to_anthropic_stop_with_tool_calls_is_tool_use() {
        let input = chat_response_with_tool_calls(
            json!([{
                "id": "call_1",
                "type": "function",
                "function": {"name": "Bash", "arguments": "{\"command\":\"ls\"}"}
            }]),
            "stop",
        );
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][1]["type"], "tool_use");
        assert_eq!(result["stop_reason"], "tool_use");

        // Legacy function_call with finish_reason "stop" is promoted too.
        let input = json!({
            "id": "chatcmpl-legacy",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": null,
                    "function_call": {"name": "get_weather", "arguments": "{}"}
                },
                "finish_reason": "stop"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["stop_reason"], "tool_use");

        // max_tokens is kept.
        let input = chat_response_with_tool_calls(
            json!([{
                "id": "call_1",
                "type": "function",
                "function": {"name": "Bash", "arguments": "{}"}
            }]),
            "length",
        );
        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["stop_reason"], "max_tokens");
    }

    #[test]
    fn test_invalid_tool_call_id_round_trips_through_safe_encoding() {
        let raw_ids = ["functions.Bash:0", "call 1/2", "调用#1", "ccsx_"];
        let tool_calls: Vec<Value> = raw_ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": format!("tool_{i}"), "arguments": "{}"}
                })
            })
            .collect();
        let anthropic = openai_to_anthropic(chat_response_with_tool_calls(
            json!(tool_calls),
            "tool_calls",
        ))
        .unwrap();
        let blocks: Vec<&Value> = anthropic["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|block| block["type"] == "tool_use")
            .collect();
        assert_eq!(blocks.len(), raw_ids.len());
        for block in &blocks {
            let id = block["id"].as_str().unwrap();
            assert!(is_anthropic_tool_id(id), "not Anthropic-safe: {id}");
            assert!(id.starts_with("ccsx_"), "{id}");
        }

        // Next turn: the assistant history and tool results go back upstream.
        let tool_results: Vec<Value> = blocks
            .iter()
            .map(|block| {
                json!({
                    "type": "tool_result",
                    "tool_use_id": block["id"],
                    "content": "ok"
                })
            })
            .collect();
        let follow_up = json!({
            "model": "kimi-k2",
            "messages": [
                {"role": "assistant", "content": anthropic["content"].clone()},
                {"role": "user", "content": tool_results}
            ]
        });
        let request = anthropic_to_openai(follow_up).unwrap();
        let messages = request["messages"].as_array().unwrap();
        let replayed_ids: Vec<&str> = messages[0]["tool_calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| call["id"].as_str().unwrap())
            .collect();
        assert_eq!(replayed_ids, raw_ids);
        let result_ids: Vec<&str> = messages[1..]
            .iter()
            .map(|message| message["tool_call_id"].as_str().unwrap())
            .collect();
        assert_eq!(result_ids, raw_ids);

        // The helpers are inverse for any non-empty id.
        for raw in raw_ids
            .iter()
            .copied()
            .chain(["call_abc123", "ccsx_Zm9v", "ccsx_!!", "a"])
        {
            let safe = anthropic_safe_tool_id(raw);
            assert!(is_anthropic_tool_id(&safe), "{raw} -> {safe}");
            assert_eq!(upstream_tool_id(&safe), raw, "{raw} -> {safe}");
        }
    }

    #[test]
    fn test_missing_tool_call_id_is_synthesized() {
        let input = chat_response_with_tool_calls(
            json!([
                {"type": "function", "function": {"name": "Read", "arguments": "{}"}},
                {"id": "", "type": "function", "function": {"name": "Read", "arguments": "{}"}}
            ]),
            "tool_calls",
        );
        let first = openai_to_anthropic(input.clone()).unwrap();
        let second = openai_to_anthropic(input).unwrap();
        let mut ids: Vec<String> = Vec::new();
        for result in [&first, &second] {
            for block in result["content"].as_array().unwrap() {
                if block["type"] == "tool_use" {
                    ids.push(block["id"].as_str().unwrap().to_string());
                }
            }
        }
        assert_eq!(ids.len(), 4);
        for id in &ids {
            assert!(id.starts_with("toolu_ccs_"), "{id}");
            assert!(is_anthropic_tool_id(id), "{id}");
        }
        let unique: std::collections::HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), 4, "synthesized ids must be unique: {ids:?}");

        // Legacy function_call without an id is synthesized as well.
        let input = json!({
            "id": "chatcmpl-legacy",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "function_call": {"name": "f", "arguments": "{}"}},
                "finish_reason": "function_call"
            }]
        });
        let result = openai_to_anthropic(input).unwrap();
        let id = result["content"][0]["id"].as_str().unwrap();
        assert!(id.starts_with("toolu_ccs_"), "{id}");
    }

    #[test]
    fn test_valid_tool_call_id_is_untouched() {
        for id in ["call_abc123", "toolu_01ABC-xyz", "call_0"] {
            assert_eq!(anthropic_safe_tool_id(id), id);
            assert!(matches!(upstream_tool_id(id), Cow::Borrowed(_)));
        }
        let result = openai_to_anthropic(chat_response_with_tool_calls(
            json!([{
                "id": "call_abc123",
                "type": "function",
                "function": {"name": "Bash", "arguments": "{}"}
            }]),
            "tool_calls",
        ))
        .unwrap();
        assert_eq!(result["content"][1]["id"], "call_abc123");
    }

    #[test]
    fn test_non_prefixed_id_is_not_decoded() {
        // Only `ccsx_` ids are decoded; ids that merely look like base64 or use
        // another prefix pass through unchanged.
        for id in [
            "Zm9vYmFy",
            "toolu_Zm9v",
            "xccsx_Zm9v",
            "CCSX_Zm9v",
            "toolu_ccs_abc",
        ] {
            assert_eq!(upstream_tool_id(id), id);
        }
        // A `ccsx_` id that is not valid base64url / UTF-8 passes through too.
        for id in ["ccsx_!!", "ccsx_Zm9v=", "ccsx__w"] {
            assert_eq!(upstream_tool_id(id), id);
        }

        let request = anthropic_to_openai(json!({
            "model": "gpt-4o",
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "Zm9vYmFy", "name": "Bash", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "Zm9vYmFy", "content": "ok"}
                ]}
            ]
        }))
        .unwrap();
        assert_eq!(request["messages"][0]["tool_calls"][0]["id"], "Zm9vYmFy");
        assert_eq!(request["messages"][1]["tool_call_id"], "Zm9vYmFy");
    }

    fn chat_text_response(message: Value) -> Value {
        json!({
            "id": "chatcmpl-think",
            "model": "deepseek-r1",
            "choices": [{"index": 0, "message": message, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        })
    }

    #[test]
    fn test_openai_to_anthropic_splits_leading_think_block() {
        let result = openai_to_anthropic(chat_text_response(json!({
            "role": "assistant",
            "content": "\n<think>\nAdd the numbers.\n</think>\n\nThe answer is 4."
        })))
        .unwrap();
        assert_eq!(
            result["content"],
            json!([
                {"type": "thinking", "thinking": "Add the numbers."},
                {"type": "text", "text": "The answer is 4."}
            ])
        );
        assert_eq!(result["stop_reason"], "end_turn");

        // Unterminated think: thinking block only.
        let result = openai_to_anthropic(chat_text_response(json!({
            "role": "assistant",
            "content": "<think>ran out of tokens "
        })))
        .unwrap();
        assert_eq!(
            result["content"],
            json!([{"type": "thinking", "thinking": "ran out of tokens"}])
        );

        // Content that does not start with <think> is untouched.
        let content = "  Use <think> tags like this: <think>x</think>";
        let result = openai_to_anthropic(chat_text_response(json!({
            "role": "assistant",
            "content": content
        })))
        .unwrap();
        assert_eq!(
            result["content"],
            json!([{"type": "text", "text": content}])
        );
    }

    #[test]
    fn test_openai_to_anthropic_prefers_reasoning_field_over_inline_think() {
        let result = openai_to_anthropic(chat_text_response(json!({
            "role": "assistant",
            "reasoning_content": "From the field.",
            "content": "<think>inline</think>Answer"
        })))
        .unwrap();
        assert_eq!(
            result["content"],
            json!([
                {"type": "thinking", "thinking": "From the field."},
                {"type": "text", "text": "<think>inline</think>Answer"}
            ])
        );
    }

    #[test]
    fn inline_think_is_not_resent_as_visible_assistant_text() {
        let anthropic = openai_to_anthropic(chat_text_response(json!({
            "role": "assistant",
            "content": "<think>secret plan</think>\n\nVisible answer"
        })))
        .unwrap();

        let follow_up = json!({
            "model": "deepseek-r1",
            "messages": [
                {"role": "user", "content": "2+2?"},
                {"role": "assistant", "content": anthropic["content"].clone()},
                {"role": "user", "content": "Thanks"}
            ]
        });
        for preserve_reasoning_content in [false, true] {
            let request = anthropic_to_openai_with_reasoning_content(
                follow_up.clone(),
                preserve_reasoning_content,
            )
            .unwrap();
            let assistant = &request["messages"][1];
            assert_eq!(assistant["role"], "assistant");
            assert_eq!(assistant["content"], "Visible answer");
            let serialized = request["messages"].to_string();
            assert!(!serialized.contains("secret plan"), "{serialized}");
            assert!(!serialized.contains("<think>"), "{serialized}");
        }
    }

    #[test]
    fn test_openai_to_anthropic_with_content_parts_and_refusal() {
        let input = json!({
            "id": "chatcmpl-123",
            "model": "gpt-4",
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": [
                        {"type": "text", "text": "Hello"},
                        {"type": "refusal", "refusal": "I can't do that"}
                    ]
                },
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        });

        let result = openai_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "text");
        assert_eq!(result["content"][0]["text"], "Hello");
        assert_eq!(result["content"][1]["type"], "text");
        assert_eq!(result["content"][1]["text"], "I can't do that");
    }

    #[test]
    fn test_is_openai_o_series() {
        assert!(is_openai_o_series("o1"));
        assert!(is_openai_o_series("o1-preview"));
        assert!(is_openai_o_series("o1-mini"));
        assert!(is_openai_o_series("o3"));
        assert!(is_openai_o_series("o3-mini"));
        assert!(is_openai_o_series("o4-mini"));
        assert!(!is_openai_o_series("gpt-4o"));
        assert!(!is_openai_o_series("openai-gpt"));
        assert!(!is_openai_o_series("o"));
        assert!(!is_openai_o_series(""));
    }

    #[test]
    fn test_supports_reasoning_effort() {
        assert!(supports_reasoning_effort("o1"));
        assert!(supports_reasoning_effort("o3-mini"));
        assert!(supports_reasoning_effort("gpt-5"));
        assert!(supports_reasoning_effort("gpt-5.4"));
        assert!(supports_reasoning_effort("gpt-5-codex"));
        assert!(!supports_reasoning_effort("gpt-4o"));
        assert!(!supports_reasoning_effort("claude-sonnet-4-6"));
    }

    // ── resolve_reasoning_effort unit tests ──

    #[test]
    fn test_output_config_low_maps_to_reasoning_effort_low() {
        let body = json!({"output_config": {"effort": "low"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("low"));
    }

    #[test]
    fn test_output_config_medium_maps_to_reasoning_effort_medium() {
        let body = json!({"output_config": {"effort": "medium"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("medium"));
    }

    #[test]
    fn test_output_config_high_maps_to_reasoning_effort_high() {
        let body = json!({"output_config": {"effort": "high"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("high"));
    }

    #[test]
    fn test_output_config_max_maps_to_reasoning_effort_xhigh() {
        let body = json!({"output_config": {"effort": "max"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("xhigh"));
    }

    #[test]
    fn test_output_config_takes_priority_over_thinking() {
        // Even with thinking.adaptive present, explicit effort wins
        let body = json!({
            "output_config": {"effort": "low"},
            "thinking": {"type": "adaptive"}
        });
        assert_eq!(resolve_reasoning_effort(&body), Some("low"));
    }

    #[test]
    fn test_output_config_unknown_value_no_reasoning_effort() {
        let body = json!({"output_config": {"effort": "turbo"}});
        assert_eq!(resolve_reasoning_effort(&body), None);
    }

    #[test]
    fn test_thinking_enabled_small_budget_maps_low() {
        let body = json!({"thinking": {"type": "enabled", "budget_tokens": 1024}});
        assert_eq!(resolve_reasoning_effort(&body), Some("low"));
    }

    #[test]
    fn test_thinking_enabled_medium_budget_maps_medium() {
        let body = json!({"thinking": {"type": "enabled", "budget_tokens": 8000}});
        assert_eq!(resolve_reasoning_effort(&body), Some("medium"));
    }

    #[test]
    fn test_thinking_enabled_large_budget_maps_high() {
        let body = json!({"thinking": {"type": "enabled", "budget_tokens": 32000}});
        assert_eq!(resolve_reasoning_effort(&body), Some("high"));
    }

    #[test]
    fn test_thinking_enabled_without_budget_maps_high() {
        let body = json!({"thinking": {"type": "enabled"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("high"));
    }

    #[test]
    fn test_thinking_adaptive_maps_xhigh() {
        let body = json!({"thinking": {"type": "adaptive"}});
        assert_eq!(resolve_reasoning_effort(&body), Some("xhigh"));
    }

    #[test]
    fn test_thinking_disabled_no_reasoning_effort() {
        let body = json!({"thinking": {"type": "disabled"}});
        assert_eq!(resolve_reasoning_effort(&body), None);
    }

    #[test]
    fn test_no_thinking_field_no_reasoning_effort() {
        let body = json!({"messages": [{"role": "user", "content": "Hello"}]});
        assert_eq!(resolve_reasoning_effort(&body), None);
    }

    // ── Integration: anthropic_to_openai with resolve_reasoning_effort ──

    #[test]
    fn test_non_reasoning_model_no_reasoning_effort() {
        let input = json!({
            "model": "gpt-4o",
            "max_tokens": 1024,
            "thinking": {"type": "enabled", "budget_tokens": 2048},
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert!(result.get("reasoning_effort").is_none());
    }

    #[test]
    fn test_reasoning_model_with_output_config_effort() {
        let input = json!({
            "model": "gpt-5.4",
            "max_tokens": 1024,
            "output_config": {"effort": "medium"},
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["reasoning_effort"], "medium");
    }

    #[test]
    fn test_reasoning_model_with_output_config_max() {
        let input = json!({
            "model": "gpt-5.4",
            "max_tokens": 1024,
            "output_config": {"effort": "max"},
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["reasoning_effort"], "xhigh");
    }

    #[test]
    fn test_reasoning_model_thinking_enabled_small_budget() {
        let input = json!({
            "model": "o3",
            "max_tokens": 1024,
            "thinking": {"type": "enabled", "budget_tokens": 2048},
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["reasoning_effort"], "low");
    }

    #[test]
    fn test_reasoning_model_thinking_adaptive() {
        let input = json!({
            "model": "gpt-5.4",
            "max_tokens": 1024,
            "thinking": {"type": "adaptive"},
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["reasoning_effort"], "xhigh");
    }

    #[test]
    fn test_reasoning_model_no_thinking_no_effort() {
        let input = json!({
            "model": "gpt-5.4",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert!(result.get("reasoning_effort").is_none());
    }

    #[test]
    fn test_anthropic_to_openai_o_series_max_completion_tokens() {
        for model in &[
            "o1",
            "o3",
            "o3-mini",
            "o4-mini",
            "gpt-5",
            "GPT-5",
            "gpt-5.1",
            "gpt-5.4",
            "gpt-5-codex",
            "gpt-5-chat-latest",
        ] {
            let input = json!({
                "model": model,
                "max_tokens": 4096,
                "messages": [{"role": "user", "content": "Hello"}]
            });

            let result = anthropic_to_openai(input).unwrap();
            assert!(
                result.get("max_tokens").is_none(),
                "{model} should not have max_tokens"
            );
            assert_eq!(
                result["max_completion_tokens"], 4096,
                "{model} should use max_completion_tokens"
            );
        }
    }

    #[test]
    fn test_anthropic_to_openai_non_o_series_keeps_max_tokens() {
        for model in &["gpt-4o", "gpt-4.1", "deepseek-chat", "kimi-k2"] {
            let input = json!({
                "model": model,
                "max_tokens": 1024,
                "messages": [{"role": "user", "content": "Hello"}]
            });

            let result = anthropic_to_openai(input).unwrap();
            assert_eq!(result["max_tokens"], 1024, "{model} should keep max_tokens");
            assert!(
                result.get("max_completion_tokens").is_none(),
                "{model} should not have max_completion_tokens"
            );
        }
    }

    #[test]
    fn test_anthropic_to_openai_prefixed_gpt5_keeps_max_tokens() {
        let input = json!({
            "model": "openai/gpt-5",
            "max_tokens": 2048,
            "messages": [{"role": "user", "content": "Hello"}]
        });

        let result = anthropic_to_openai(input).unwrap();
        assert_eq!(result["max_tokens"], 2048);
        assert!(result.get("max_completion_tokens").is_none());
    }

    fn run_tool_choice(value: Value) -> Value {
        let input = json!({
            "model": "gpt-4o",
            "messages": [{"role": "user", "content": "Hello"}],
            "tools": [{
                "name": "search",
                "description": "search the web",
                "input_schema": {"type": "object", "properties": {}}
            }],
            "tool_choice": value,
        });
        anthropic_to_openai(input).unwrap()["tool_choice"].clone()
    }

    #[test]
    fn tool_choice_string_any_maps_to_required() {
        assert_eq!(run_tool_choice(json!("any")), json!("required"));
    }

    #[test]
    fn tool_choice_string_auto_and_none_pass_through() {
        assert_eq!(run_tool_choice(json!("auto")), json!("auto"));
        assert_eq!(run_tool_choice(json!("none")), json!("none"));
    }

    #[test]
    fn tool_choice_object_any_maps_to_required() {
        assert_eq!(run_tool_choice(json!({"type": "any"})), json!("required"));
    }

    #[test]
    fn tool_choice_object_auto_and_none_collapse_to_string() {
        assert_eq!(run_tool_choice(json!({"type": "auto"})), json!("auto"));
        assert_eq!(run_tool_choice(json!({"type": "none"})), json!("none"));
    }

    #[test]
    fn tool_choice_forced_tool_maps_to_nested_function_selector() {
        // Anthropic {"type":"tool","name":"X"} must become OpenAI Chat
        // {"type":"function","function":{"name":"X"}} — the *nested* form, not
        // the flat Responses-API form.
        assert_eq!(
            run_tool_choice(json!({"type": "tool", "name": "search"})),
            json!({"type": "function", "function": {"name": "search"}}),
        );
    }
}

//! OpenAI Chat Completions codec for the bridge IR.
//!
//! Implemented: request encode, response decode.

use super::ir::{
    ContentBlock, Message, MessageContent, OutputItemIds, Request, Response, StopReason,
    SystemSource, TokenCounts, ToolCallExt, ToolCallKind, ToolChoice, ToolOutputKind, Usage,
};
use crate::provider::CodexChatReasoningConfig;
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::json_canonical::{
    canonicalize_json_string_if_parseable, canonicalize_tool_arguments,
};
use crate::proxy::providers::bridge_common::openai_finish_reason_to_stop_reason;
use crate::proxy::providers::codex_chat_common::{
    append_reasoning_content, extract_reasoning_field_text, split_leading_think_block,
};
use crate::proxy::providers::transform::{
    clean_schema, inject_openai_stream_include_usage, is_openai_o_series,
    normalize_openai_system_messages, supports_reasoning_effort,
};
use crate::proxy::providers::transform_codex_chat::CodexToolContext;
use serde_json::{json, Value};

/// Encode an IR request as an OpenAI Chat Completions request body.
///
/// `preserve_reasoning_content` emits the non-standard `reasoning_content`
/// field on assistant tool-call messages (Moonshot/Kimi/DeepSeek/MiMo); the
/// generic OpenAI-compatible path leaves it off.
pub(crate) fn encode_request(req: &Request, preserve_reasoning_content: bool) -> Value {
    let mut result = json!({});

    if let Some(model) = &req.model {
        result["model"] = json!(model);
    }

    let mut messages: Vec<Value> = req
        .system
        .iter()
        .map(|text| json!({"role": "system", "content": text}))
        .collect();
    for msg in &req.messages {
        encode_message(msg, preserve_reasoning_content, &mut messages);
    }
    normalize_openai_system_messages(&mut messages);
    result["messages"] = json!(messages);

    // o-series models require max_completion_tokens.
    let model = req.model.as_deref().unwrap_or("");
    if let Some(v) = &req.max_tokens {
        if is_openai_o_series(model) {
            result["max_completion_tokens"] = v.clone();
        } else {
            result["max_tokens"] = v.clone();
        }
    }
    if let Some(v) = &req.temperature {
        result["temperature"] = v.clone();
    }
    if let Some(v) = &req.top_p {
        result["top_p"] = v.clone();
    }
    if let Some(v) = &req.stop_sequences {
        result["stop"] = v.clone();
    }
    if let Some(v) = &req.stream {
        result["stream"] = v.clone();
    }

    if supports_reasoning_effort(model) {
        if let Some(effort) = req.reasoning_effort {
            result["reasoning_effort"] = json!(effort);
        }
    }

    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": clean_schema(t.input_schema.clone())
                    }
                })
            })
            .collect();
        result["tools"] = json!(tools);
    }

    if let Some(choice) = &req.tool_choice {
        result["tool_choice"] = encode_tool_choice(choice);
    }

    result
}

/// OpenAI Chat has no `any`; it is spelled `required`.
fn encode_tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Auto => json!("auto"),
        ToolChoice::Any => json!("required"),
        ToolChoice::None => json!("none"),
        ToolChoice::Tool { name } => json!({
            "type": "function",
            "function": { "name": name }
        }),
        ToolChoice::Passthrough(v) => v.clone(),
    }
}

/// One IR message can become several Chat messages: every `tool_result`
/// block is lifted into its own `role: "tool"` message (emitted before the
/// message carrying the remaining content).
fn encode_message(msg: &Message, preserve_reasoning_content: bool, out: &mut Vec<Value>) {
    let role = msg.role.as_str();
    let blocks = match &msg.content {
        MessageContent::Missing => {
            out.push(json!({"role": role, "content": null}));
            return;
        }
        MessageContent::Text(text) => {
            out.push(json!({"role": role, "content": text}));
            return;
        }
        MessageContent::Opaque(v) => {
            out.push(json!({"role": role, "content": v}));
            return;
        }
        MessageContent::Blocks(blocks) => blocks,
    };

    let mut content_parts = Vec::new();
    let mut tool_calls = Vec::new();
    let mut reasoning_parts: Vec<&str> = Vec::new();

    for block in blocks {
        match block {
            ContentBlock::Text { text } => {
                content_parts.push(json!({"type": "text", "text": text}));
            }
            ContentBlock::Image { source: None } => {}
            ContentBlock::Image {
                source: Some(source),
            } => {
                let media_type = source.media_type.as_deref().unwrap_or("image/png");
                let data = source.data.as_deref().unwrap_or("");
                content_parts.push(json!({
                    "type": "image_url",
                    "image_url": {"url": format!("data:{media_type};base64,{data}")}
                }));
            }
            ContentBlock::ToolUse {
                id, name, input, ..
            } => {
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": canonical_json_string(input)
                    }
                }));
            }
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let content_str = match content {
                    Some(Value::String(s)) => s.clone(),
                    Some(v) => canonical_json_string(v),
                    None => String::new(),
                };
                out.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id,
                    "content": content_str
                }));
            }
            ContentBlock::Thinking { thinking, .. } => {
                if !thinking.is_empty() {
                    reasoning_parts.push(thinking);
                }
            }
            // Claude Code encrypts historical thinking into redacted_thinking.
            // MiMo/DeepSeek require non-empty reasoning_content on assistant
            // tool-call messages, so a placeholder stands in for it.
            ContentBlock::RedactedThinking { .. } if preserve_reasoning_content => {
                reasoning_parts.push("[redacted thinking]");
            }
            ContentBlock::RedactedThinking { .. } => {}
            // Not carried by the Anthropic-client bridge (documents, Responses
            // parts).
            ContentBlock::GenericText { .. }
            | ContentBlock::Refusal { .. }
            | ContentBlock::Document { .. }
            | ContentBlock::Audio { .. }
            | ContentBlock::Unknown { .. } => {}
        }
    }

    if content_parts.is_empty() && tool_calls.is_empty() {
        return;
    }

    let mut message = json!({"role": role});
    message["content"] = match content_parts.as_slice() {
        [] => Value::Null,
        // A single text part collapses to a plain string.
        [only] => only.get("text").cloned().unwrap_or_else(|| json!([only])),
        _ => json!(content_parts),
    };
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }
    if preserve_reasoning_content && role == "assistant" && !tool_calls.is_empty() {
        let reasoning_content = if reasoning_parts.is_empty() {
            "tool call".to_string()
        } else {
            reasoning_parts.join("\n")
        };
        message["reasoning_content"] = json!(reasoning_content);
    }
    out.push(message);
}

/// Encode an IR request decoded from a Codex Responses request as an OpenAI
/// Chat Completions request.
///
/// Responses carries reasoning and tool calls as separate items; Chat needs
/// them on assistant messages. Consecutive tool calls become one assistant
/// message, and reasoning is attached forward to the next assistant message
/// or tool-call group (see [`ChatHistory`]). `reasoning_config` is the
/// provider's declared Codex Chat reasoning capability, if any.
pub(crate) fn encode_codex_request(
    req: &Request,
    reasoning_config: Option<&CodexChatReasoningConfig>,
) -> Value {
    let mut result = json!({});
    let default_context = CodexToolContext::default();
    let tool_context = req.codex_tools.as_ref().unwrap_or(&default_context);

    if let Some(model) = &req.model {
        result["model"] = json!(model);
    } else if let Some(model) = req.extra.get("model") {
        result["model"] = model.clone();
    }

    let mut history = ChatHistory::default();
    let instructions = match &req.system_source {
        SystemSource::Text(text) => text.clone(),
        SystemSource::Blocks(segments) => segments
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n\n"),
        SystemSource::Absent | SystemSource::Invalid => String::new(),
    };
    if !instructions.is_empty() {
        history
            .messages
            .push(json!({ "role": "system", "content": instructions }));
    }
    for message in &req.messages {
        history.push(message);
    }
    result["messages"] = json!(collapse_system_messages_to_head(history.finish()));

    let model = req.model.as_deref().unwrap_or("");
    if let Some(max_tokens) = &req.max_tokens {
        if is_openai_o_series(model) {
            result["max_completion_tokens"] = max_tokens.clone();
        } else {
            result["max_tokens"] = max_tokens.clone();
        }
    }
    for key in ["max_tokens", "max_completion_tokens"] {
        if let Some(value) = req.extra.get(key) {
            result[key] = value.clone();
        }
    }
    for (key, value) in [
        ("temperature", &req.temperature),
        ("top_p", &req.top_p),
        ("stream", &req.stream),
    ] {
        if let Some(value) = value {
            result[key] = value.clone();
        }
    }

    apply_reasoning_options(&mut result, req.reasoning.as_ref(), model, reasoning_config);

    let tools = tool_context.chat_tools();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }
    if let Some(choice) = &req.tool_choice {
        result["tool_choice"] = encode_tool_choice(choice);
    }
    for (key, value) in &req.extra {
        if !matches!(
            key.as_str(),
            "model" | "max_tokens" | "max_completion_tokens"
        ) {
            result[key.as_str()] = value.clone();
        }
    }

    // Strict OpenAI-compatible upstreams (vLLM, enterprise gateways) reject
    // tool_choice / parallel_tool_calls without a non-empty tools array.
    let has_tools = result
        .get("tools")
        .is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    if !has_tools {
        if let Some(obj) = result.as_object_mut() {
            obj.remove("tool_choice");
            obj.remove("parallel_tool_calls");
        }
    }
    // OpenAI-compatible upstreams only report streaming usage when asked
    // (`stream_options.include_usage`); shared with the Claude → Chat path.
    inject_openai_stream_include_usage(&mut result);

    result
}

fn apply_reasoning_options(
    result: &mut Value,
    reasoning: Option<&Value>,
    model: &str,
    config: Option<&CodexChatReasoningConfig>,
) {
    let effort_value = reasoning.and_then(|r| r.get("effort"));
    let effort = effort_value.and_then(|v| v.as_str());
    let Some(config) = config else {
        if supports_reasoning_effort(model) {
            if let Some(effort) = effort_value {
                result["reasoning_effort"] = effort.clone();
            }
        }
        return;
    };

    let supports_effort = config.supports_effort.unwrap_or(false);
    let supports_thinking = config.supports_thinking.unwrap_or(false) || supports_effort;
    // Explicit off (`effort: none|off|disabled`, `reasoning: null`) → false;
    // no reasoning field at all → leave the upstream default.
    let reasoning_enabled = match effort {
        Some(effort) => !matches!(
            effort.trim().to_ascii_lowercase().as_str(),
            "none" | "off" | "disabled"
        ),
        None => match reasoning {
            Some(value) => !value.is_null(),
            None => return,
        },
    };

    if supports_thinking {
        match config
            .thinking_param
            .as_deref()
            .unwrap_or("thinking")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "thinking" => {
                result["thinking"] = json!({
                    "type": if reasoning_enabled { "enabled" } else { "disabled" }
                });
            }
            "enable_thinking" => result["enable_thinking"] = json!(reasoning_enabled),
            "reasoning_split" => result["reasoning_split"] = json!(reasoning_enabled),
            _ => {}
        }
    }

    let effort_param = config
        .effort_param
        .as_deref()
        .unwrap_or("reasoning_effort")
        .trim()
        .to_ascii_lowercase();

    if !reasoning_enabled {
        // OpenRouter's native `reasoning.effort` accepts an explicit "none"
        // (thinking fully off; some models think by default), so an explicit
        // off is forwarded there. Top-level `reasoning_effort` enums have no
        // "none"; those platforms rely on the thinking switch above.
        if effort_param == "reasoning.effort" {
            result["reasoning"] = json!({ "effort": "none" });
        }
        return;
    }
    if !supports_effort {
        return;
    }
    let Some(mapped) =
        effort.and_then(|e| map_reasoning_effort(e, config.effort_value_mode.as_deref()))
    else {
        return;
    };
    match effort_param.as_str() {
        // OpenAI-style top-level field (DeepSeek, OpenAI o-series, …).
        "reasoning_effort" => result["reasoning_effort"] = json!(mapped),
        // OpenRouter's normalized object, translated per underlying model.
        // Built from scratch, so it never coexists with reasoning_effort
        // (which would 400, see openclaw#24119).
        "reasoning.effort" => result["reasoning"] = json!({ "effort": mapped }),
        _ => {}
    }
}

fn map_reasoning_effort(effort: &str, mode: Option<&str>) -> Option<&'static str> {
    let effort = effort.trim().to_ascii_lowercase();
    if matches!(effort.as_str(), "none" | "off" | "disabled") {
        return None;
    }

    match mode.unwrap_or("passthrough") {
        "deepseek" => match effort.as_str() {
            "max" | "xhigh" => Some("max"),
            _ => Some("high"),
        },
        "low_high" => match effort.as_str() {
            "minimal" | "low" => Some("low"),
            _ => Some("high"),
        },
        // OpenRouter's enum is xhigh|high|medium|low|minimal (no max, which
        // 400s with "reasoning_effort: Invalid option", openclaw#77350): clamp
        // max to xhigh and drop unknown values.
        "openrouter" => match effort.as_str() {
            "max" | "xhigh" => Some("xhigh"),
            "high" => Some("high"),
            "medium" => Some("medium"),
            "low" => Some("low"),
            "minimal" => Some("minimal"),
            _ => None,
        },
        _ => match effort.as_str() {
            "minimal" => Some("minimal"),
            "low" => Some("low"),
            "medium" => Some("medium"),
            "high" => Some("high"),
            "xhigh" => Some("xhigh"),
            "max" => Some("max"),
            _ => None,
        },
    }
}

/// MiniMax only accepts `role=system` as the first message ("invalid message
/// role: system (2013)"), so every system message (e.g. Codex `developer`
/// instructions mid-history) is merged into one at the head. Lossless for
/// OpenAI / DeepSeek and other lenient upstreams.
pub(crate) fn collapse_system_messages_to_head(messages: Vec<Value>) -> Vec<Value> {
    let mut system_chunks: Vec<String> = Vec::new();
    let mut rest: Vec<Value> = Vec::with_capacity(messages.len());

    for msg in messages {
        if msg.get("role").and_then(|v| v.as_str()) == Some("system") {
            if let Some(text) = msg.get("content").and_then(|v| v.as_str()) {
                if !text.trim().is_empty() {
                    system_chunks.push(text.to_string());
                }
                continue;
            }
        }
        rest.push(msg);
    }

    let mut out: Vec<Value> = Vec::with_capacity(rest.len() + 1);
    if !system_chunks.is_empty() {
        out.push(json!({
            "role": "system",
            "content": system_chunks.join("\n\n")
        }));
    }
    out.extend(rest);
    out
}

fn chat_role(role: &str) -> &'static str {
    match role {
        "system" | "developer" => "system",
        "assistant" => "assistant",
        "tool" => "tool",
        _ => "user",
    }
}

/// Chat message history being rebuilt from flat Responses items.
///
/// Reasoning items are held as *pending* and attached forward to the next
/// assistant message or tool-call group. A turn boundary (a user message)
/// attaches leftover reasoning back to the previous assistant instead, so it
/// neither leaks into a later turn nor gets lost; the same happens at the end
/// of the input. Thinking models (Kimi, DeepSeek, …) need the reasoning on
/// the right assistant message or multi-turn conversations lose context.
#[derive(Default)]
struct ChatHistory {
    messages: Vec<Value>,
    pending_tool_calls: Vec<Value>,
    pending_reasoning: Option<String>,
    last_assistant_index: Option<usize>,
}

impl ChatHistory {
    fn push(&mut self, message: &Message) {
        match (message.meta.bare, message.blocks()) {
            (
                false,
                [ContentBlock::ToolUse {
                    id,
                    name,
                    input,
                    call,
                }],
            ) => {
                append_unique_reasoning(&mut self.pending_reasoning, call.reasoning.as_deref());
                let arguments = match call.kind {
                    ToolCallKind::Function => {
                        canonicalize_tool_arguments(call.raw_arguments.as_ref())
                    }
                    ToolCallKind::Custom => canonical_json_string(input),
                    ToolCallKind::ToolSearch => call
                        .raw_arguments
                        .as_ref()
                        .map(canonical_json_string)
                        .unwrap_or_else(|| "{}".to_string()),
                };
                self.pending_tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": { "name": name, "arguments": arguments }
                }));
            }
            (
                false,
                [ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    kind,
                    item,
                    ..
                }],
            ) => {
                self.flush_tool_calls();
                let output = match (kind, content) {
                    (ToolOutputKind::Function, Some(Value::String(s))) => {
                        canonicalize_json_string_if_parseable(s)
                    }
                    (ToolOutputKind::Function, Some(v)) => canonical_json_string(v),
                    (ToolOutputKind::Function, None) => String::new(),
                    // Custom / tool-search outputs: the whole item.
                    (_, _) => item.as_ref().map(canonical_json_string).unwrap_or_default(),
                };
                self.messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_use_id,
                    "content": output
                }));
            }
            (false, [ContentBlock::Thinking { thinking, .. }]) => {
                append_reasoning(&mut self.pending_reasoning, Some(thinking));
            }
            (true, blocks) => {
                self.flush_tool_calls();
                let role = if message.meta.role_missing {
                    "user"
                } else {
                    chat_role(&message.role)
                };
                let mut chat_message = json!({
                    "role": role,
                    "content": codex_parts_to_chat_content(blocks)
                });
                if role == "assistant" {
                    self.attach_pending_reasoning(&mut chat_message);
                } else {
                    self.attach_pending_reasoning_to_previous_assistant();
                }
                self.push_message(chat_message);
            }
            (false, _) => {
                self.flush_tool_calls();
                if message.meta.role_missing && message.content == MessageContent::Missing {
                    return;
                }
                let role = chat_role(&message.role);
                let content = match &message.content {
                    MessageContent::Missing => Value::Null,
                    MessageContent::Text(text) => json!(text),
                    MessageContent::Blocks(blocks) => codex_parts_to_chat_content(blocks),
                    MessageContent::Opaque(value) => value.clone(),
                };
                let mut chat_message = json!({ "role": role, "content": content });
                if role == "assistant" {
                    append_reasoning(
                        &mut self.pending_reasoning,
                        message.meta.reasoning.as_deref(),
                    );
                    self.attach_pending_reasoning(&mut chat_message);
                } else {
                    self.attach_pending_reasoning_to_previous_assistant();
                }
                self.push_message(chat_message);
            }
        }
    }

    fn push_message(&mut self, message: Value) {
        match message.get("role").and_then(|v| v.as_str()) {
            Some("assistant") => self.last_assistant_index = Some(self.messages.len()),
            Some("tool") => {}
            _ => self.last_assistant_index = None,
        }
        self.messages.push(message);
    }

    fn flush_tool_calls(&mut self) {
        if self.pending_tool_calls.is_empty() {
            return;
        }
        let mut message = json!({
            "role": "assistant",
            "content": null,
            "tool_calls": std::mem::take(&mut self.pending_tool_calls)
        });
        self.attach_pending_reasoning(&mut message);
        self.last_assistant_index = Some(self.messages.len());
        self.messages.push(message);
    }

    fn attach_pending_reasoning(&mut self, message: &mut Value) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        if reasoning.trim().is_empty() {
            return;
        }
        if let Some(obj) = message.as_object_mut() {
            append_reasoning_content(obj, &reasoning);
        }
    }

    /// Attach leftover reasoning to the previous assistant message (appending
    /// to reasoning it already has). Only for a true tail: the end of the
    /// input, or a turn boundary. The pending reasoning is consumed either
    /// way, never carried into a later assistant message.
    fn attach_pending_reasoning_to_previous_assistant(&mut self) {
        let Some(reasoning) = self.pending_reasoning.take() else {
            return;
        };
        let reasoning = reasoning.trim();
        if reasoning.is_empty() {
            return;
        }
        let Some(message) = self
            .last_assistant_index
            .and_then(|index| self.messages.get_mut(index))
        else {
            return;
        };
        if message.get("role").and_then(|v| v.as_str()) != Some("assistant") {
            return;
        }
        if let Some(obj) = message.as_object_mut() {
            append_reasoning_content(obj, reasoning);
        }
    }

    fn finish(mut self) -> Vec<Value> {
        self.flush_tool_calls();
        self.attach_pending_reasoning_to_previous_assistant();
        // Thinking models (Kimi/Moonshot, DeepSeek) require non-empty
        // reasoning_content on every assistant tool-call message; when the
        // history has none (cache miss after a restart, ambiguous call id, a
        // turn without thinking) a placeholder avoids "reasoning_content is
        // missing in assistant tool call message". Done last, so real
        // trailing reasoning is never appended to a placeholder. Mirrors
        // the Claude → Chat path.
        for message in self.messages.iter_mut() {
            let is_assistant_tool_call = message.get("role").and_then(|v| v.as_str())
                == Some("assistant")
                && message
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .is_some_and(|calls| !calls.is_empty());
            let Some(obj) = message.as_object_mut().filter(|_| is_assistant_tool_call) else {
                continue;
            };
            let has_reasoning = obj
                .get("reasoning_content")
                .and_then(|v| v.as_str())
                .is_some_and(|text| !text.trim().is_empty());
            if !has_reasoning {
                obj.insert(
                    "reasoning_content".to_string(),
                    Value::String("tool call".to_string()),
                );
            }
        }
        self.messages
    }
}

fn append_reasoning(pending: &mut Option<String>, reasoning: Option<&str>) {
    let Some(reasoning) = reasoning.map(str::trim).filter(|r| !r.is_empty()) else {
        return;
    };
    match pending {
        Some(existing) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => *pending = Some(reasoning.to_string()),
    }
}

/// Like [`append_reasoning`], but skips text already pending (every call of
/// one turn may repeat the turn's reasoning).
fn append_unique_reasoning(pending: &mut Option<String>, reasoning: Option<&str>) {
    let Some(reasoning) = reasoning.map(str::trim).filter(|r| !r.is_empty()) else {
        return;
    };
    match pending {
        Some(existing) if existing.contains(reasoning) => {}
        Some(existing) if !existing.is_empty() => {
            existing.push_str("\n\n");
            existing.push_str(reasoning);
        }
        _ => *pending = Some(reasoning.to_string()),
    }
}

/// Responses content parts → Chat content: a string (text parts joined by
/// newlines) unless there is an image / file / audio part, then a part list.
fn codex_parts_to_chat_content(blocks: &[ContentBlock]) -> Value {
    let mut chat_parts: Vec<Value> = Vec::new();
    let mut has_non_text_part = false;

    for block in blocks {
        match block {
            ContentBlock::Text { text }
            | ContentBlock::GenericText { text }
            | ContentBlock::Refusal { text }
                if !text.is_empty() =>
            {
                chat_parts.push(json!({ "type": "text", "text": text }));
            }
            ContentBlock::Image { source } => {
                let image_url = source
                    .as_ref()
                    .and_then(|source| source.openai_part.as_ref())
                    .cloned()
                    .unwrap_or(Value::Null);
                let image_url = if image_url.is_object() {
                    image_url
                } else {
                    json!({ "url": image_url.as_str().unwrap_or_default() })
                };
                chat_parts.push(json!({ "type": "image_url", "image_url": image_url }));
                has_non_text_part = true;
            }
            ContentBlock::Document { source, .. } => {
                let Some(part) = source.as_ref().and_then(|s| s.openai_part.as_ref()) else {
                    continue;
                };
                if part.get("file_id").is_none() && part.get("file_data").is_none() {
                    continue;
                }
                let mut file = serde_json::Map::new();
                for key in ["file_id", "file_data", "filename"] {
                    if let Some(value) = part.get(key) {
                        file.insert(key.to_string(), value.clone());
                    }
                }
                chat_parts.push(json!({ "type": "file", "file": file }));
                has_non_text_part = true;
            }
            ContentBlock::Audio { input_audio } => {
                chat_parts.push(json!({ "type": "input_audio", "input_audio": input_audio }));
                has_non_text_part = true;
            }
            _ => {}
        }
    }

    if !has_non_text_part {
        return Value::String(
            chat_parts
                .iter()
                .filter_map(|part| part.get("text").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    Value::Array(chat_parts)
}

/// How a Chat Completions response is read.
///
/// The two bridges that consume Chat responses have always applied slightly
/// different source-side rules; both are kept so each client's wire format
/// stays byte-identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatResponseReading {
    /// Anthropic-client bridge: only `reasoning_content` is reasoning,
    /// refusals become text, every tool call is kept.
    Anthropic,
    /// Codex bridge: any reasoning field (or a leading `<think>` block) is
    /// reasoning and is attached to every tool call, refusals stay refusals,
    /// nameless tool calls are dropped, missing call ids are synthesized
    /// (`call_{n}`) and arguments are kept as sent.
    Codex,
}

impl ChatResponseReading {
    fn log_context(self) -> &'static str {
        match self {
            ChatResponseReading::Anthropic => "Claude/OpenAI",
            ChatResponseReading::Codex => "Codex/Chat",
        }
    }
}

/// Decode an OpenAI Chat Completions (non-streaming) response body.
pub(crate) fn decode_response(
    body: &Value,
    reading: ChatResponseReading,
) -> Result<Response, ProxyError> {
    let codex = reading == ChatResponseReading::Codex;
    let error = |anthropic: &str, codex_message: &str| {
        ProxyError::TransformError(if codex { codex_message } else { anthropic }.to_string())
    };
    let choice = body
        .get("choices")
        .and_then(|c| c.as_array())
        .ok_or_else(|| error("No choices in response", "No choices in chat response"))?
        .first()
        .ok_or_else(|| error("Empty choices array", "Empty choices in chat response"))?;
    let message = choice
        .get("message")
        .ok_or_else(|| error("No message in choice", "No message in chat choice"))?;

    let mut content = Vec::new();
    let push = |content: &mut Vec<ContentBlock>, text: Option<&str>, refusal: bool| {
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            let text = text.to_string();
            content.push(if refusal && codex {
                ContentBlock::Refusal { text }
            } else {
                ContentBlock::Text { text }
            });
        }
    };

    let reasoning = if codex {
        codex_reasoning_text(message)
    } else {
        // DeepSeek-style providers put reasoning in message.reasoning_content.
        message
            .get("reasoning_content")
            .and_then(|r| r.as_str())
            .map(str::to_string)
    }
    .filter(|r| !r.is_empty());
    if let Some(reasoning) = &reasoning {
        content.push(ContentBlock::Thinking {
            thinking: reasoning.clone(),
            signature: None,
            source: None,
        });
    }

    match message.get("content") {
        Some(Value::String(text)) if codex => {
            let answer = split_leading_think_block(text).map(|(_reasoning, answer)| answer);
            push(&mut content, Some(answer.as_deref().unwrap_or(text)), false);
        }
        Some(Value::String(text)) => push(&mut content, Some(text), false),
        Some(Value::Array(parts)) => {
            for part in parts {
                match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "text" | "output_text" => push(
                        &mut content,
                        part.get("text").and_then(|t| t.as_str()),
                        false,
                    ),
                    "refusal" => push(
                        &mut content,
                        part.get("refusal").and_then(|r| r.as_str()),
                        true,
                    ),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    // Some providers put refusal at message level.
    push(
        &mut content,
        message.get("refusal").and_then(|r| r.as_str()),
        true,
    );

    let has_tool_use = if codex {
        decode_codex_tool_calls(message, reasoning.as_deref(), &mut content)
    } else {
        decode_tool_calls(message, &mut content)
    };

    let finish_reason = choice.get("finish_reason").and_then(|r| r.as_str());
    let stop_reason = finish_reason
        .map(|r| openai_finish_reason_to_stop_reason(r, reading.log_context()))
        .or((has_tool_use && !codex).then_some(StopReason::ToolUse));

    // OpenAI prompt_tokens includes cache hits; the IR keeps the buckets
    // disjoint (see `TokenCounts`).
    let counts = TokenCounts::from_openai_chat_usage_json(
        body.get("usage")
            .unwrap_or(&Value::Object(Default::default())),
    );

    Ok(Response {
        id: body.get("id").and_then(|i| i.as_str()).map(str::to_string),
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string(),
        created_at: body.get("created").and_then(Value::as_u64),
        content,
        stop_reason,
        usage: Usage::OpenAiChat {
            counts,
            raw: body.get("usage").cloned(),
        },
        output_item_ids: OutputItemIds::PerResponse,
    })
}

/// Reasoning of a Codex-bound Chat message: any reasoning field, else the
/// leading `<think>` block of the text.
fn codex_reasoning_text(message: &Value) -> Option<String> {
    if let Some(reasoning) = extract_reasoning_field_text(message) {
        return Some(reasoning);
    }
    let content = message.get("content").and_then(|v| v.as_str())?;
    split_leading_think_block(content)
        .map(|(reasoning, _answer)| reasoning)
        .filter(|reasoning| !reasoning.is_empty())
}

/// `tool_calls` (or the legacy `function_call`) as tool-use blocks with the
/// arguments parsed (unparseable → `{}`). Returns whether there were any.
fn decode_tool_calls(message: &Value, content: &mut Vec<ContentBlock>) -> bool {
    let mut has_tool_use = false;
    if let Some(tool_calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        has_tool_use = !tool_calls.is_empty();
        for tc in tool_calls {
            let func = tc.get("function");
            let field = |v: Option<&Value>, name: &str| {
                v.and_then(|v| v.get(name))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let args = func
                .and_then(|f| f.get("arguments"))
                .and_then(|a| a.as_str())
                .unwrap_or("{}");
            content.push(ContentBlock::ToolUse {
                id: field(Some(tc), "id"),
                name: field(func, "name"),
                input: serde_json::from_str(args).unwrap_or(json!({})),
                call: Default::default(),
            });
        }
    }
    // Legacy `function_call`.
    if !has_tool_use {
        if let Some(function_call) = message.get("function_call") {
            let field = |name: &str| {
                function_call
                    .get(name)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let name = field("name");
            let arguments = function_call.get("arguments");
            if !name.is_empty() || arguments.is_some() {
                let input = match arguments {
                    Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                    Some(v @ Value::Object(_)) | Some(v @ Value::Array(_)) => v.clone(),
                    _ => json!({}),
                };
                content.push(ContentBlock::ToolUse {
                    id: field("id"),
                    name,
                    input,
                    call: Default::default(),
                });
                has_tool_use = true;
            }
        }
    }
    has_tool_use
}

/// The Codex reading of tool calls: nameless calls are skipped, missing ids
/// become `call_{index}`, the arguments stay raw and each call carries the
/// message's reasoning. The legacy `function_call` is read only when there
/// is no `tool_calls` array at all.
fn decode_codex_tool_calls(
    message: &Value,
    reasoning: Option<&str>,
    content: &mut Vec<ContentBlock>,
) -> bool {
    let mut push = |id: String, name: &str, arguments: Option<&Value>| {
        let raw = arguments.cloned().unwrap_or_else(|| json!(""));
        content.push(ContentBlock::ToolUse {
            id,
            name: name.to_string(),
            input: raw
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| json!({})),
            call: ToolCallExt {
                raw_arguments: Some(raw),
                reasoning: reasoning.map(str::to_string),
                ..ToolCallExt::default()
            },
        });
    };
    if let Some(tool_calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
        for (index, tool_call) in tool_calls.iter().enumerate() {
            // Some models emit tool calls without a usable function name.
            let function = tool_call.get("function").unwrap_or(&Value::Null);
            let name = function.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() {
                log::warn!("[Codex] Skipping tool call with missing name");
                continue;
            }
            let call_id = tool_call
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|v| !v.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("call_{index}"));
            push(call_id, name, function.get("arguments"));
        }
        return !tool_calls.is_empty();
    }
    let Some(function_call) = message.get("function_call") else {
        return false;
    };
    let name = function_call
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if name.is_empty() {
        log::warn!("[Codex] Skipping legacy function_call with missing name");
        return false;
    }
    let call_id = function_call
        .get("id")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("call_0");
    push(call_id.to_string(), name, function_call.get("arguments"));
    true
}

//! Anthropic Messages codec for the bridge IR.
//!
//! Implemented: request decode / encode, response decode / encode,
//! stream-event encode.

use super::ir::{
    ContentBlock, InputShape, MediaSource, Message, MessageContent, OutputItemIds, Request,
    Response, StreamBlock, StreamEvent, SystemSource, Tool, ToolCallExt, ToolCallKind, ToolChoice,
    ToolOutputKind, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::transform::{
    resolve_reasoning_effort, strip_leading_anthropic_billing_header,
};
use crate::proxy::providers::transform_codex_anthropic::effort_to_thinking_budget;
use crate::proxy::providers::transform_responses::sanitize_anthropic_tool_use_input;
use serde_json::{json, Value};
use std::collections::HashSet;

mod history;
pub(crate) use history::*;

mod response;
pub(crate) use response::*;

/// Decode an Anthropic Messages request body.
pub(crate) fn decode_request(body: &Value) -> Request {
    Request {
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .map(str::to_string),
        system: decode_system(body.get("system")),
        system_source: decode_system_source(body.get("system")),
        messages: body
            .get("messages")
            .and_then(|m| m.as_array())
            .map(|msgs| msgs.iter().map(decode_message).collect())
            .unwrap_or_default(),
        max_tokens: body.get("max_tokens").cloned(),
        temperature: body.get("temperature").cloned(),
        top_p: body.get("top_p").cloned(),
        stop_sequences: body.get("stop_sequences").cloned(),
        stream: body.get("stream").cloned(),
        reasoning_effort: resolve_reasoning_effort(body),
        tools: body
            .get("tools")
            .and_then(|t| t.as_array())
            .map(|tools| {
                tools
                    .iter()
                    .filter(|t| t.get("type").and_then(|v| v.as_str()) != Some("BatchTool"))
                    .map(decode_tool)
                    .collect()
            })
            .unwrap_or_default(),
        tool_choice: body.get("tool_choice").map(decode_tool_choice),
        tool_choice_shorthand: body.get("tool_choice").is_some_and(Value::is_string),
        include: body.get("include").cloned(),
        input_shape: if body.get("messages").is_some_and(Value::is_array) {
            InputShape::Array
        } else {
            InputShape::Absent
        },
        ..Request::default()
    }
}

/// `system` may be a string or an array of text blocks. The leading Claude
/// Code billing header is stripped (#2350) and empty segments are dropped.
fn decode_system(system: Option<&Value>) -> Vec<String> {
    let keep = |text: &str| {
        let text = strip_leading_anthropic_billing_header(text);
        (!text.is_empty()).then(|| text.to_string())
    };
    match system {
        Some(Value::String(text)) => keep(text).into_iter().collect(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
            .filter_map(keep)
            .collect(),
        _ => Vec::new(),
    }
}

fn decode_system_source(system: Option<&Value>) -> SystemSource {
    match system {
        None => SystemSource::Absent,
        Some(Value::String(text)) => SystemSource::Text(text.clone()),
        Some(Value::Array(blocks)) => SystemSource::Blocks(block_texts(blocks)),
        Some(_) => SystemSource::Invalid,
    }
}

/// The `text` of every block that has a string one, whatever its type.
fn block_texts(blocks: &[Value]) -> Vec<String> {
    blocks
        .iter()
        .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
        .map(str::to_string)
        .collect()
}

fn decode_message(msg: &Value) -> Message {
    let role = msg
        .get("role")
        .and_then(|r| r.as_str())
        .unwrap_or("user")
        .to_string();
    let content = match msg.get("content") {
        None => MessageContent::Missing,
        Some(Value::String(text)) => MessageContent::Text(text.clone()),
        Some(Value::Array(blocks)) => {
            MessageContent::Blocks(blocks.iter().filter_map(decode_block).collect())
        }
        Some(other) => MessageContent::Opaque(other.clone()),
    };
    let mut message = Message::new(role, content);
    message.meta.role_missing = msg.get("role").and_then(|r| r.as_str()).is_none();
    if message.role == "system" {
        if let Some(blocks) = msg.get("content").and_then(Value::as_array) {
            message.meta.system_texts = Some(block_texts(blocks));
        }
    }
    message
}

fn decode_media_source(block: &Value) -> Option<MediaSource> {
    let source = block.get("source")?;
    let field = |name: &str| {
        source
            .get(name)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    Some(MediaSource {
        kind: field("type"),
        media_type: field("media_type"),
        data: field("data"),
        url: field("url"),
        openai_part: None,
    })
}

fn decode_block(block: &Value) -> Option<ContentBlock> {
    let str_field = |name: &str| {
        block
            .get(name)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    match block.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "text" => block
            .get("text")
            .and_then(|t| t.as_str())
            .map(|text| ContentBlock::Text {
                text: text.to_string(),
            }),
        "image" => Some(ContentBlock::Image {
            source: decode_media_source(block),
        }),
        "document" => Some(ContentBlock::Document {
            source: decode_media_source(block),
            title: block
                .get("title")
                .or_else(|| block.get("filename"))
                .and_then(Value::as_str)
                .map(str::to_string),
        }),
        "tool_use" => Some(ContentBlock::ToolUse {
            id: str_field("id"),
            name: str_field("name"),
            input: block.get("input").cloned().unwrap_or(json!({})),
            call: Default::default(),
        }),
        "tool_result" => Some(ContentBlock::ToolResult {
            tool_use_id: str_field("tool_use_id"),
            content: block.get("content").cloned(),
            is_error: block.get("is_error").and_then(Value::as_bool) == Some(true),
            blocks: block
                .get("content")
                .and_then(Value::as_array)
                .map(|parts| parts.iter().filter_map(decode_nested_block).collect()),
            kind: ToolOutputKind::Function,
            item: None,
        }),
        // Thinking is kept even when its text is empty: the signature can
        // still carry a bridged reasoning item.
        "thinking" => Some(ContentBlock::Thinking {
            thinking: str_field("thinking"),
            signature: block
                .get("signature")
                .and_then(|s| s.as_str())
                .map(str::to_string),
            source: Some(block.clone()),
        }),
        "redacted_thinking" => Some(ContentBlock::RedactedThinking {
            data: str_field("data"),
            source: Some(block.clone()),
        }),
        _ => None,
    }
}

/// A block nested in a `tool_result`, paired with the block as sent. Blocks
/// the IR does not model are kept as `Unknown`; a text block without text is
/// dropped.
fn decode_nested_block(block: &Value) -> Option<(ContentBlock, Value)> {
    let decoded = match block.get("type").and_then(Value::as_str) {
        Some("text") => decode_block(block)?,
        Some("image" | "document") => decode_block(block)?,
        _ => ContentBlock::Unknown { raw: block.clone() },
    };
    Some((decoded, block.clone()))
}

fn decode_tool(tool: &Value) -> Tool {
    Tool {
        name: tool
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string(),
        description: tool.get("description").cloned(),
        input_schema: tool.get("input_schema").cloned().unwrap_or(json!({})),
        strict: None,
        chat_definition: None,
    }
}

/// Anthropic forms: `"auto" | "any" | "none"`, `{"type": "auto"|"any"|"none"}`,
/// `{"type": "tool", "name": X}`. Anything else is passed through verbatim.
fn decode_tool_choice(tool_choice: &Value) -> ToolChoice {
    match tool_choice {
        Value::String(s) => match s.as_str() {
            "any" => ToolChoice::Any,
            "auto" => ToolChoice::Auto,
            "none" => ToolChoice::None,
            _ => ToolChoice::Passthrough(tool_choice.clone()),
        },
        Value::Object(obj) => match obj.get("type").and_then(|t| t.as_str()) {
            Some("any") => ToolChoice::Any,
            Some("auto") => ToolChoice::Auto,
            Some("none") => ToolChoice::None,
            Some("tool") => ToolChoice::Tool {
                name: obj
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string(),
            },
            _ => ToolChoice::Passthrough(tool_choice.clone()),
        },
        _ => ToolChoice::Passthrough(tool_choice.clone()),
    }
}

/// Encode an IR request (from a Codex Responses request) as an Anthropic
/// Messages request body.
///
/// `default_max_tokens` is used when the source sets no positive limit
/// (Anthropic's `max_tokens` is required).
pub(crate) fn encode_request(req: &Request, default_max_tokens: u64) -> Result<Value, ProxyError> {
    let mut result = json!({});
    let model = req.model.as_deref().unwrap_or("");
    if let Some(model) = &req.model {
        result["model"] = json!(model);
    }

    // Instructions and historical system/developer messages → system.
    // Anthropic messages only take user/assistant roles; degrading them to
    // user would silently change instruction precedence.
    let mut system_parts = Vec::new();
    if let SystemSource::Text(instructions) = &req.system_source {
        if is_meaningful_text(instructions) {
            system_parts.push(instructions.trim().to_string());
        }
    }
    if req.input_shape == InputShape::Array {
        for message in &req.messages {
            if !message.meta.bare
                && !message.meta.role_missing
                && matches!(message.role.as_str(), "system" | "developer")
            {
                system_parts.extend(system_texts(&message.content));
            }
        }
    }
    if !system_parts.is_empty() {
        result["system"] = json!(system_parts.join("\n\n"));
    }

    let mut messages = match req.input_shape {
        InputShape::Array => encode_messages(&req.messages)?,
        InputShape::String => match req.messages.first().map(|m| &m.content) {
            Some(MessageContent::Text(text)) if is_meaningful_text(text) => vec![json!({
                "role": "user",
                "content": [{ "type": "text", "text": text }]
            })],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    // /v1/messages requires non-empty messages starting with user. Compacted
    // or resumed sessions may start with an assistant turn or a tool call, or
    // be reasoning-only (empty once reasoning is dropped). Incomplete tool
    // turns are dropped first (they would 400), then a leading user is
    // guaranteed.
    drop_incomplete_tool_turns(&mut messages);
    ensure_leading_user_message(&mut messages);
    let empty =
        || ProxyError::InvalidRequest("cannot convert Codex request: empty messages".to_string());
    if messages.is_empty() {
        return Err(empty());
    }
    trim_trailing_assistant_text(&mut messages);
    messages.retain(message_has_content);
    if messages.is_empty() {
        return Err(empty());
    }
    let thinking_history_is_valid = trailing_turn_supports_thinking(&messages);
    result["messages"] = json!(messages);

    let reasoning_effort = req
        .reasoning
        .as_ref()
        .and_then(|reasoning| reasoning.get("effort"))
        .and_then(Value::as_str);
    let adaptive_model = crate::proxy::thinking_optimizer::uses_adaptive_thinking(model);
    let adaptive_by_default = crate::proxy::thinking_optimizer::adaptive_thinking_is_default(model);
    let cannot_disable_thinking =
        crate::proxy::thinking_optimizer::thinking_cannot_be_disabled(model);

    let max_tokens = req
        .max_tokens
        .as_ref()
        .and_then(Value::as_u64)
        .filter(|v| *v > 0)
        .unwrap_or(default_max_tokens);
    let mut thinking_enabled = false;
    let mut thinking_budget = reasoning_effort
        .and_then(effort_to_thinking_budget)
        .unwrap_or(0);
    let explicitly_disabled = matches!(
        reasoning_effort
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("none" | "off" | "disabled")
    );
    let adaptive_should_think = adaptive_model
        && (adaptive_by_default || reasoning_effort.and_then(adaptive_effort).is_some());

    if !thinking_history_is_valid {
        if cannot_disable_thinking {
            return Err(ProxyError::InvalidRequest(
                "Anthropic model requires thinking, but the tool history has no signed thinking block to replay"
                    .to_string(),
            ));
        }
        if adaptive_should_think {
            result["thinking"] = json!({ "type": "disabled" });
        }
    } else if adaptive_should_think && (!explicitly_disabled || cannot_disable_thinking) {
        thinking_enabled = true;
        result["thinking"] = json!({ "type": "adaptive" });
        if let Some(effort) = reasoning_effort.and_then(adaptive_effort) {
            result["output_config"] = json!({ "effort": effort });
        } else if explicitly_disabled && cannot_disable_thinking {
            // Fable/Mythos cannot turn thinking off; `low` is the closest
            // safe rendering of an explicit `none`.
            result["output_config"] = json!({ "effort": "low" });
        }
    } else if explicitly_disabled {
        result["thinking"] = json!({ "type": "disabled" });
    } else if thinking_budget > 0 {
        thinking_enabled = true;
        // Anthropic requires max_tokens > budget_tokens >= 1024. Cap the
        // budget at half of max_tokens so a large derived budget cannot eat
        // the visible answer (never raise max_tokens: it may exceed the
        // model's ceiling). Below the 1024 floor, thinking is turned off.
        thinking_budget = thinking_budget.min(max_tokens / 2);
        if thinking_budget < 1024 {
            thinking_enabled = false;
        }
    }
    result["max_tokens"] = json!(max_tokens);

    if thinking_enabled && !adaptive_model {
        result["thinking"] = json!({
            "type": "enabled",
            "budget_tokens": thinking_budget
        });
    }

    if !thinking_enabled {
        if let Some(v) = &req.temperature {
            result["temperature"] = v.clone();
        }
        if let Some(v) = &req.top_p {
            result["top_p"] = v.clone();
        }
    }

    if let Some(v) = &req.stream {
        result["stream"] = v.clone();
    }

    let tools: Vec<Value> = req.tools.iter().filter_map(encode_tool).collect();
    let has_tools = !tools.is_empty();
    if has_tools {
        result["tools"] = json!(tools);
    }

    // tool_choice only goes out with tools: Anthropic 400s (non-retryably)
    // on "tool_choice may only be specified while providing tools", e.g.
    // when the only tools were unsupported hosted tools like web_search.
    if has_tools {
        if let Some(choice) = &req.tool_choice {
            let forced = matches!(choice, ToolChoice::Any | ToolChoice::Tool { .. });
            if thinking_enabled && forced {
                if cannot_disable_thinking {
                    return Err(ProxyError::InvalidRequest(
                        "Anthropic model requires adaptive thinking and cannot honor a forced tool_choice"
                            .to_string(),
                    ));
                }
                // Anthropic rejects forced tools while thinking. Keep the
                // caller's explicit constraint and disable thinking instead.
                result["thinking"] = json!({ "type": "disabled" });
                if let Some(obj) = result.as_object_mut() {
                    obj.remove("output_config");
                }
                if let Some(value) = &req.temperature {
                    result["temperature"] = value.clone();
                }
                if let Some(value) = &req.top_p {
                    result["top_p"] = value.clone();
                }
            }
            result["tool_choice"] = encode_tool_choice(choice);
        }

        if req
            .extra
            .get("parallel_tool_calls")
            .and_then(Value::as_bool)
            == Some(false)
        {
            if result.get("tool_choice").is_none() {
                result["tool_choice"] = json!({ "type": "auto" });
            }
            if let Some(tool_choice) = result.get_mut("tool_choice").and_then(Value::as_object_mut)
            {
                tool_choice.insert("disable_parallel_tool_use".to_string(), json!(true));
            }
        }
    }

    Ok(result)
}

/// Codex `reasoning.effort` → Anthropic adaptive-thinking effort.
fn adaptive_effort(effort: &str) -> Option<&'static str> {
    match effort.trim().to_ascii_lowercase().as_str() {
        "minimal" | "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" | "max" => Some("max"),
        _ => None,
    }
}

/// Anthropic 400s on a text block that is empty or whitespace-only (an
/// earlier turn may have recorded an empty text beside a tool call).
fn is_meaningful_text(text: &str) -> bool {
    !text.trim().is_empty()
}

fn system_texts(content: &MessageContent) -> Vec<String> {
    match content {
        MessageContent::Text(text) if is_meaningful_text(text) => vec![text.trim().to_string()],
        MessageContent::Blocks(blocks) => blocks
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } | ContentBlock::GenericText { text } => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .filter(|text| is_meaningful_text(text))
            .map(|text| text.trim().to_string())
            .collect(),
        _ => Vec::new(),
    }
}

fn encode_tool(tool: &Tool) -> Option<Value> {
    let name = tool.name.trim();
    if name.is_empty() {
        return None;
    }
    let mut out = json!({
        "name": name,
        "input_schema": Some(&tool.input_schema)
            .filter(|value| value.as_object().is_some_and(|object| !object.is_empty()))
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object", "properties": {} }))
    });
    if let Some(description) = tool.description.as_ref().and_then(Value::as_str) {
        out["description"] = json!(description);
    }
    if let Some(strict) = tool.strict.as_ref().and_then(Value::as_bool) {
        out["strict"] = json!(strict);
    }
    Some(out)
}

/// Shapes Anthropic does not know (OpenAI `allowed_tools`, hosted-tool
/// selectors, …) degrade to `auto` instead of causing a 400.
fn encode_tool_choice(choice: &ToolChoice) -> Value {
    match choice {
        ToolChoice::Any => json!({ "type": "any" }),
        ToolChoice::None => json!({ "type": "none" }),
        ToolChoice::Tool { name } => json!({ "type": "tool", "name": name }),
        ToolChoice::Auto | ToolChoice::Passthrough(_) => json!({ "type": "auto" }),
    }
}

/// Regroup flat messages (one per Responses item) into Anthropic messages:
/// blocks of consecutive same-role items merge into one message, tool calls
/// join the preceding assistant text, tool results lead their user turn, and
/// restored thinking goes before the assistant's other blocks.
fn encode_messages(messages: &[Message]) -> Result<Vec<Value>, ProxyError> {
    let mut out: Vec<Value> = Vec::new();

    for message in messages {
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
                if call.status.as_deref() == Some("incomplete") {
                    log::warn!(
                        "[Codex/Anthropic] Dropping incomplete historical tool call: type={}, call_id={id}",
                        match call.kind {
                            ToolCallKind::Function => "function_call",
                            ToolCallKind::Custom => "custom_tool_call",
                            ToolCallKind::ToolSearch => "tool_search_call",
                        }
                    );
                    continue;
                }
                let input = match call.kind {
                    ToolCallKind::Function => function_call_input(call)?,
                    ToolCallKind::Custom | ToolCallKind::ToolSearch => input.clone(),
                };
                push_block(
                    &mut out,
                    "assistant",
                    json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
                );
            }
            (
                false,
                [ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                    blocks,
                    item,
                    ..
                }],
            ) => {
                let content = match content {
                    Some(Value::String(text)) => json!(text),
                    Some(Value::Array(_)) => Value::Array(
                        blocks
                            .iter()
                            .flatten()
                            .map(|(block, raw)| {
                                request_block(block).unwrap_or_else(
                                    || json!({"type":"text","text":canonical_json_string(raw)}),
                                )
                            })
                            .collect(),
                    ),
                    Some(value) => json!(canonical_json_string(value)),
                    None => json!(item.as_ref().map(canonical_json_string).unwrap_or_default()),
                };
                let mut block = json!({
                    "type": "tool_result",
                    "tool_use_id": tool_use_id,
                    "content": content
                });
                if *is_error {
                    block["is_error"] = json!(true);
                }
                push_tool_result_block(&mut out, block);
            }
            (false, [ContentBlock::Thinking { source, .. }]) => {
                if let Some(block) = source {
                    push_assistant_thinking_block(&mut out, block.clone());
                }
            }
            // Bare items: text and images become user blocks whatever their
            // role; files and audio are not carried.
            (true, blocks) => {
                for block in blocks {
                    let block = match block {
                        ContentBlock::Text { text } if is_meaningful_text(text) => {
                            json!({ "type": "text", "text": text })
                        }
                        ContentBlock::Image { .. } => match request_block(block) {
                            Some(block) => block,
                            None => continue,
                        },
                        _ => continue,
                    };
                    push_block(&mut out, "user", block);
                }
            }
            (false, _) => {
                if matches!(message.role.as_str(), "system" | "developer") {
                    continue;
                }
                let role = if message.role == "assistant" {
                    "assistant"
                } else {
                    "user"
                };
                match &message.content {
                    MessageContent::Text(text) if is_meaningful_text(text) => {
                        push_block(&mut out, role, json!({ "type": "text", "text": text }));
                    }
                    MessageContent::Blocks(blocks) => {
                        for block in blocks {
                            let block = match block {
                                ContentBlock::Text { text } | ContentBlock::Refusal { text } => {
                                    if !is_meaningful_text(text) {
                                        continue;
                                    }
                                    json!({ "type": "text", "text": text })
                                }
                                ContentBlock::Image { .. } | ContentBlock::Document { .. } => {
                                    match request_block(block) {
                                        Some(block) => block,
                                        None => continue,
                                    }
                                }
                                _ => continue,
                            };
                            push_block(&mut out, role, block);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(out)
}

/// A function call's arguments, which Anthropic needs as a JSON object.
fn function_call_input(call: &ToolCallExt) -> Result<Value, ProxyError> {
    let name = call.original_name.as_deref().unwrap_or("");
    let args = call
        .raw_arguments
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or("");
    let input: Value = if args.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(args).map_err(|error| {
            ProxyError::InvalidRequest(format!(
                "Invalid function_call arguments for '{name}': {error}"
            ))
        })?
    };
    if !input.is_object() {
        return Err(ProxyError::InvalidRequest(format!(
            "Function call arguments for '{name}' must be a JSON object"
        )));
    }
    Ok(sanitize_anthropic_tool_use_input(name, input))
}

/// A text / image / document block of an Anthropic request; `None` when the
/// block cannot be represented (an image or file without a usable source).
fn request_block(block: &ContentBlock) -> Option<Value> {
    match block {
        ContentBlock::Text { text } => Some(json!({"type":"text","text":text})),
        ContentBlock::Image { source } => {
            let source = source.as_ref()?;
            match (source.kind.as_deref(), &source.url) {
                (Some("url"), Some(url)) => Some(json!({
                    "type": "image",
                    "source": { "type": "url", "url": url }
                })),
                (Some("base64"), _) => Some(json!({
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": source.media_type.as_deref().unwrap_or("image/png"),
                        "data": source.data.as_deref().unwrap_or("")
                    }
                })),
                _ => None,
            }
        }
        ContentBlock::Document { source, title } => {
            let source = source.as_ref()?;
            let mut block = match (source.kind.as_deref(), &source.url) {
                (Some("url"), Some(url)) => json!({
                    "type":"document",
                    "source":{"type":"url","url":url}
                }),
                (Some("base64"), _) => json!({
                    "type":"document",
                    "source":{
                        "type":"base64",
                        "media_type":source.media_type.as_deref().unwrap_or("application/pdf"),
                        "data":source.data.as_deref().unwrap_or("")
                    }
                }),
                _ => return None,
            };
            if let Some(title) = title {
                block["title"] = json!(title);
            }
            Some(block)
        }
        _ => None,
    }
}

//! OpenAI Responses encoding of the typed canonical model (CCS-201).

use super::chat::{function_tools, system_texts};
use super::model::{
    Block, BlockKind, CanonicalRequest, CanonicalResponse, Content, MediaSource, Message, Usage,
};
use super::{data_url, is_http_url, push_text_block};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::canonical_json_string;
use crate::proxy::providers::codex_responses_sse::response_object;
use crate::proxy::providers::reasoning_bridge::{
    block_from_openai_reasoning_item, openai_reasoning_item_from_block,
};
use crate::proxy::providers::transform::{clean_schema, supports_reasoning_effort};
use crate::proxy::providers::transform_codex_anthropic::{
    build_responses_usage_from_anthropic, map_anthropic_stop_reason_to_status,
    responses_reasoning_item_from_anthropic_block,
};
use crate::proxy::providers::transform_codex_chat::{
    response_tool_call_item_from_chat_name, response_tool_call_item_id_from_chat_name,
    CodexToolContext,
};
use crate::proxy::providers::transform_responses::{
    build_anthropic_usage_from_responses, map_responses_stop_reason,
    sanitize_anthropic_tool_use_input, validate_responses_terminal_status,
    TOOL_RESULT_ERROR_MARKER,
};
use serde_json::{json, Value};

/// Canonical request → OpenAI Responses request.
///
/// `cache_key`: optional `prompt_cache_key` for better cache routing.
/// `is_codex_oauth`: the target is the ChatGPT Plus/Pro reverse proxy
/// (`chatgpt.com/backend-api/codex`), which requires `store: false` and
/// `include` with `reasoning.encrypted_content` to keep multi-turn reasoning
/// without server-side state. `codex_fast_mode` (Codex OAuth only) injects
/// `service_tier = "priority"`.
pub(crate) fn encode_request(
    r: &CanonicalRequest,
    cache_key: Option<&str>,
    is_codex_oauth: bool,
    codex_fast_mode: bool,
) -> Value {
    let mut result = json!({});

    // Model mapping happens upstream (proxy::model_mapper); this is structural only.
    if let Some(model) = &r.model {
        result["model"] = json!(model);
    }

    // system → instructions
    let instructions = system_texts(r).join("\n\n");
    if !instructions.is_empty() {
        result["instructions"] = json!(instructions);
    }

    if let Some(messages) = &r.messages {
        result["input"] = json!(convert_messages_to_input(messages));
    }

    // max_tokens → max_output_tokens (for every model); stop_sequences are dropped.
    let passthrough = [
        ("max_tokens", "max_output_tokens"),
        ("temperature", "temperature"),
        ("top_p", "top_p"),
        ("stream", "stream"),
    ];
    for (from, to) in passthrough {
        if let Some(value) = r.field(from) {
            result[to] = value;
        }
    }

    if r.model.as_deref().is_some_and(supports_reasoning_effort) {
        if let Some(effort) = r.reasoning.openai_effort() {
            result["reasoning"] = json!({ "effort": effort });
        }
    }

    let tools: Vec<Value> = function_tools(r)
        .map(|tool| {
            json!({
                "type": "function",
                "name": tool.name.as_deref().unwrap_or(""),
                "description": tool.description_json(),
                "parameters": clean_schema(tool.schema())
            })
        })
        .collect();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }

    if let Some(choice) = &r.tool_choice {
        result["tool_choice"] = choice.choice.to_responses();
    }

    if let Some(key) = cache_key {
        result["prompt_cache_key"] = json!(key);
    }

    // Codex OAuth (ChatGPT Plus/Pro reverse proxy) follows the official
    // codex-rs `ResponsesApiRequest` (codex-rs/codex-api/src/common.rs): any
    // field outside it may be rejected with "Unsupported parameter", and its
    // required fields must be present.
    // - store must be false (no server-side persistence on consumer plans);
    // - include must contain "reasoning.encrypted_content", or multi-turn
    //   reasoning state is lost;
    // - max_output_tokens / temperature / top_p are removed (not in codex-rs);
    // - instructions / tools / parallel_tool_calls are required: defaults fill gaps;
    // - service_tier = "priority" only in FAST mode;
    // - stream is always true (codex-rs hardcodes it and the SSE layer only
    //   parses streamed responses).
    if is_codex_oauth {
        result["store"] = json!(false);
        if codex_fast_mode {
            result["service_tier"] = json!("priority");
        }

        const REASONING_MARKER: &str = "reasoning.encrypted_content";
        let mut includes: Vec<Value> = r
            .field("include")
            .and_then(|v| v.as_array().cloned())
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

    result
}

/// An image / document block's file name: `title`, else `filename`.
fn block_filename(block: &Block) -> &str {
    let title = match &block.kind {
        BlockKind::Document {
            title: Some(title), ..
        } => Some(title.as_str()),
        _ if block.extras.had("title") => block.extras.get("title").and_then(Value::as_str),
        _ => block.extras.get("filename").and_then(Value::as_str),
    };
    title.unwrap_or("document.pdf")
}

/// Image / document block → Responses `input_image` / `input_file` part
/// (http(s) URL or non-empty base64 sources only).
fn media_part(block: &Block, source: Option<&MediaSource>, image: bool) -> Option<Value> {
    let source = source?;
    let filename = block_filename(block);
    match source.kind.as_deref() {
        Some("url") => {
            let url = source.url.as_deref().filter(|u| is_http_url(u))?;
            return Some(if image {
                json!({"type":"input_image","image_url":url})
            } else {
                json!({"type":"input_file","file_url":url,"filename":filename})
            });
        }
        Some("base64") => {}
        None if image => {}
        _ => return None,
    }
    let data = source.data.as_deref().filter(|d| !d.is_empty())?;
    let default_type = if image {
        "image/png"
    } else {
        "application/pdf"
    };
    let data_url = data_url(source.media_type.as_deref().unwrap_or(default_type), data);
    Some(if image {
        json!({"type":"input_image","image_url":data_url})
    } else {
        json!({"type":"input_file","file_data":data_url,"filename":filename})
    })
}

/// An image or document block as a Responses content part.
fn block_media_part(block: &Block) -> Option<Option<Value>> {
    match &block.kind {
        BlockKind::Image { source } => Some(media_part(block, source.as_ref(), true)),
        BlockKind::Document { source, .. } => Some(media_part(block, source.as_ref(), false)),
        _ => None,
    }
}

fn tool_result_output(content: Option<&Content>, is_error: bool) -> Value {
    if let (Some(Content::Text(text)), false) = (content, is_error) {
        return json!(text);
    }
    let text_part = |text: &str| json!({"type":"input_text","text":text});
    let mut output = Vec::new();
    if is_error {
        output.push(text_part(TOOL_RESULT_ERROR_MARKER));
    }
    match content {
        Some(Content::Text(text)) => output.push(text_part(text)),
        Some(Content::Blocks(blocks)) => {
            for part in blocks {
                let converted = match &part.kind {
                    BlockKind::Text { text: Some(text) } => Some(text_part(text)),
                    BlockKind::Text { text: None } => continue,
                    _ => block_media_part(part).flatten(),
                };
                output
                    .push(converted.unwrap_or_else(|| {
                        text_part(&canonical_json_string(&part.to_anthropic()))
                    }));
            }
        }
        Some(Content::Other(value)) => output.push(text_part(&canonical_json_string(value))),
        None => {}
    }
    Value::Array(output)
}

/// Canonical messages → Responses `input` items:
/// - user/assistant text → a message item of that role;
/// - tool_use → a lifted `function_call` item, tool_result → `function_call_output`;
/// - bridge-owned thinking blocks → the original Responses reasoning item
///   (unrelated native thinking is dropped).
fn convert_messages_to_input(messages: &[Message]) -> Vec<Value> {
    let mut input = Vec::new();
    for msg in messages {
        let role = msg.role();
        let text_type = if role == "assistant" {
            "output_text"
        } else {
            "input_text"
        };
        let message_input_start = input.len();
        match &msg.content {
            Some(Content::Text(text)) => input.push(json!({
                "role": role,
                "content": [{ "type": text_type, "text": text }]
            })),
            Some(Content::Blocks(blocks)) => {
                let mut message_content = Vec::new();
                for block in blocks {
                    // Items lifted out of the message into their own input item.
                    let lifted = match &block.kind {
                        // Responses rejects Anthropic cache_control under
                        // input[].content[]: only type and text are copied.
                        BlockKind::Text { text } => {
                            if let Some(text) = text {
                                message_content.push(json!({ "type": text_type, "text": text }));
                            }
                            None
                        }
                        BlockKind::Image { .. } | BlockKind::Document { .. } => {
                            match block_media_part(block).flatten() {
                                Some(part) => message_content.push(part),
                                None => log::warn!(
                                    "[Responses] Unsupported or invalid Anthropic {} block",
                                    block.type_name().unwrap_or_default()
                                ),
                            }
                            None
                        }
                        BlockKind::ToolUse { id, name, input } => {
                            let arguments = input.clone().unwrap_or(json!({}));
                            Some(json!({
                                "type": "function_call",
                                "call_id": id.as_deref().unwrap_or(""),
                                "name": name.as_deref().unwrap_or(""),
                                "arguments": canonical_json_string(&arguments)
                            }))
                        }
                        BlockKind::ToolResult {
                            tool_use_id,
                            content,
                            is_error,
                        } => Some(json!({
                            "type": "function_call_output",
                            "call_id": tool_use_id.as_deref().unwrap_or(""),
                            "output": tool_result_output(content.as_ref(), *is_error == Some(true))
                        })),
                        BlockKind::Thinking { .. } | BlockKind::RedactedThinking { .. } => {
                            openai_reasoning_item_from_block(block)
                        }
                        BlockKind::Unknown => None,
                    };
                    if let Some(item) = lifted {
                        if !message_content.is_empty() {
                            let content = std::mem::take(&mut message_content);
                            input.push(json!({ "role": role, "content": content }));
                        }
                        input.push(item);
                    }
                }
                if !message_content.is_empty() {
                    input.push(json!({ "role": role, "content": message_content }));
                }
            }
            _ => input.push(json!({ "role": role })),
        }

        // A replayed reasoning item is only valid when the same assistant
        // generation also contains a following message/function call item;
        // reasoning-only incomplete turns otherwise brick the next request
        // with "reasoning item ... without its required following item".
        if role == "assistant" {
            let mut has_generated_follower = false;
            for index in (message_input_start..input.len()).rev() {
                let item_type = input[index].get("type").and_then(Value::as_str);
                let is_assistant_message =
                    input[index].get("role").and_then(Value::as_str) == Some("assistant");
                if item_type == Some("reasoning") {
                    if !has_generated_follower {
                        input.remove(index);
                    }
                } else if item_type == Some("function_call") || is_assistant_message {
                    has_generated_follower = true;
                }
            }
        }
    }
    input
}

/// OpenAI Responses response → canonical response.
pub(crate) fn decode_response(body: &Value) -> Result<CanonicalResponse, ProxyError> {
    // A Responses failure can arrive inside an HTTP 2xx response object. Reject it
    // before looking at `output`; otherwise `{status:"failed", output:[]}` becomes
    // a successful empty Anthropic `end_turn` and hides the upstream error.
    validate_responses_terminal_status(body)?;

    let output = body
        .get("output")
        .and_then(|o| o.as_array())
        .ok_or_else(|| ProxyError::TransformError("No output in response".to_string()))?;

    let mut content = Vec::new();
    let response_completed = body.get("status").and_then(Value::as_str) == Some("completed");
    let mut has_tool_use = false;
    for item in output {
        match item.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "message" => {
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
                    push_text_block(&mut content, text.and_then(Value::as_str));
                }
            }
            "function_call" => {
                has_tool_use = true;
                let call_id = item.get("call_id").and_then(|i| i.as_str()).unwrap_or("");
                let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args_str = item
                    .get("arguments")
                    .and_then(|a| a.as_str())
                    .unwrap_or("{}");
                let parsed = if args_str.trim().is_empty() {
                    Ok(json!({}))
                } else {
                    serde_json::from_str::<Value>(args_str).map_err(|e| e.to_string())
                };
                let input = match parsed {
                    Ok(input) if input.is_object() => {
                        sanitize_anthropic_tool_use_input(name, input)
                    }
                    // A truncated (incomplete) response may end mid-arguments.
                    Ok(_) if !response_completed => {
                        log::warn!(
                            "[Responses] Replacing incomplete function_call '{name}' non-object arguments with an empty object"
                        );
                        json!({})
                    }
                    Err(error) if !response_completed => {
                        log::warn!(
                            "[Responses] Replacing incomplete function_call '{name}' arguments with an empty object: {error}"
                        );
                        json!({})
                    }
                    Ok(_) => {
                        return Err(ProxyError::TransformError(format!(
                            "Function call arguments for '{name}' must be a JSON object"
                        )))
                    }
                    Err(error) => {
                        return Err(ProxyError::TransformError(format!(
                            "Invalid function_call arguments for '{name}': {error}"
                        )))
                    }
                };
                content.push(Block::tool_use(call_id, name, input));
            }
            "reasoning" => content.extend(block_from_openai_reasoning_item(item)),
            _ => {}
        }
    }

    // status → stop_reason
    let stop_reason = map_responses_stop_reason(
        body.get("status").and_then(|s| s.as_str()),
        has_tool_use,
        body.pointer("/incomplete_details/reason")
            .and_then(|r| r.as_str()),
    );
    let usage = build_anthropic_usage_from_responses(body.get("usage"));
    Ok(CanonicalResponse::message(
        body.get("id").and_then(|i| i.as_str()).unwrap_or(""),
        body.get("model").and_then(|m| m.as_str()).unwrap_or(""),
        content,
        stop_reason,
        Usage::from_anthropic(usage),
    ))
}

/// Canonical response → OpenAI Responses response (non-streaming).
pub(crate) fn encode_response(
    r: &CanonicalResponse,
    tool_context: &CodexToolContext,
) -> Result<Value, ProxyError> {
    if r.kind.as_deref() == Some("error") || r.extras.get("error").is_some() {
        let body = r.to_anthropic();
        let error = body.get("error").unwrap_or(&body);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .unwrap_or("Anthropic upstream returned an error envelope");
        let error_type = error.get("type").and_then(Value::as_str).unwrap_or("error");
        return Err(ProxyError::TransformError(format!(
            "Anthropic upstream {error_type}: {message}"
        )));
    }

    let response_id = match r.id.as_deref().unwrap_or("") {
        "" => "resp_ccswitch".to_string(),
        id if id.starts_with("resp_") => id.to_string(),
        id => format!("resp_{id}"),
    };
    let mut output: Vec<Value> = Vec::new();
    // Consecutive text blocks become one assistant message item.
    let mut text_parts: Vec<Value> = Vec::new();
    let flush_text = |output: &mut Vec<Value>, text_parts: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            let content = std::mem::take(text_parts);
            output.push(json!({
                "id": format!("{response_id}_msg_{}", output.len()),
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": content
            }));
        }
    };
    for block in r.blocks() {
        match &block.kind {
            BlockKind::Text { text: Some(text) } => {
                text_parts.push(json!({ "type": "output_text", "text": text, "annotations": [] }));
            }
            BlockKind::ToolUse { id, name, input } => {
                flush_text(&mut output, &mut text_parts);
                let call_id = id.as_deref().unwrap_or("");
                let name = name.as_deref().unwrap_or("");
                let input = input.clone().unwrap_or(json!({}));
                let arguments =
                    canonical_json_string(&sanitize_anthropic_tool_use_input(name, input));
                let item_id =
                    response_tool_call_item_id_from_chat_name(call_id, name, tool_context);
                output.push(response_tool_call_item_from_chat_name(
                    &item_id,
                    "completed",
                    call_id,
                    name,
                    &arguments,
                    None,
                    tool_context,
                ));
            }
            BlockKind::Thinking { .. } | BlockKind::RedactedThinking { .. } => {
                flush_text(&mut output, &mut text_parts);
                let item_id = format!("rs_{response_id}_{}", output.len());
                // The sealed envelope carries the exact Anthropic block.
                let block = block.to_anthropic();
                output.extend(responses_reasoning_item_from_anthropic_block(
                    &item_id, &block,
                ));
            }
            _ => {}
        }
    }
    flush_text(&mut output, &mut text_parts);

    let (status, incomplete_reason) = map_anthropic_stop_reason_to_status(r.stop_reason());
    let usage = r.usage.as_ref().map(Usage::to_anthropic);
    let mut result = response_object(
        &response_id,
        0,
        status,
        r.model.as_deref().unwrap_or(""),
        output,
        build_responses_usage_from_anthropic(usage.as_ref()),
    );
    if let Some(reason) = incomplete_reason {
        result["incomplete_details"] = json!({ "reason": reason });
    }
    Ok(result)
}

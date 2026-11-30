//! OpenAI Responses codec for the bridge IR (REF-04).
//!
//! Implemented: request decode (Codex client) and encode (Anthropic client →
//! Responses upstream),
//! response decode (Responses upstream → Anthropic client) and response
//! encode (any upstream → Codex client).

use super::ir::{
    ContentBlock, InputShape, MediaSource, Message, MessageContent, OutputItemIds, Request,
    Response, SystemSource, Tool, ToolCallExt, ToolCallKind, ToolChoice, ToolOutputKind, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::json_canonical::{canonical_json_string, canonicalize_tool_arguments};
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::codex_chat_common::{
    extract_reasoning_field_text, extract_reasoning_summary_text,
};
use crate::proxy::providers::reasoning_bridge::{
    anthropic_block_from_openai_reasoning_item, openai_reasoning_item_from_anthropic_block,
};
use crate::proxy::providers::transform::{clean_schema, supports_reasoning_effort};
use crate::proxy::providers::transform_codex_anthropic::decode_anthropic_thinking_block;
use crate::proxy::providers::transform_codex_anthropic::{
    build_responses_usage_from_anthropic, responses_reasoning_item_from_anthropic_block,
};
use crate::proxy::providers::transform_codex_chat::{
    build_codex_tool_context_from_request, chat_usage_to_responses_usage,
    response_tool_call_item_from_chat_name, response_tool_call_item_id_from_chat_name,
    CodexToolContext, TOOL_SEARCH_PROXY_NAME,
};
use crate::proxy::providers::transform_responses::{
    build_anthropic_usage_from_responses, sanitize_anthropic_tool_use_input,
    validate_responses_terminal_status, TOOL_RESULT_ERROR_MARKER,
};
use serde_json::{json, Value};

/// Decode a non-streaming Responses API response body.
///
/// A Responses failure can arrive inside an HTTP 2xx response object; it is
/// rejected before `output` is read, otherwise `{status:"failed", output:[]}`
/// would become a successful empty turn and hide the upstream error.
pub(crate) fn decode_response(body: &Value) -> Result<Response, ProxyError> {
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
            "message" => decode_message_item(item, &mut content),
            "function_call" => {
                content.push(decode_function_call(item, response_completed)?);
                has_tool_use = true;
            }
            "reasoning" => {
                if let Some(block) = decode_reasoning_item(item) {
                    content.push(block);
                }
            }
            _ => {}
        }
    }

    let stop_reason = StopReason::from_responses_status(
        body.get("status").and_then(|s| s.as_str()),
        has_tool_use,
        body.pointer("/incomplete_details/reason")
            .and_then(|r| r.as_str()),
    );

    Ok(Response {
        id: body.get("id").and_then(|i| i.as_str()).map(str::to_string),
        model: body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string(),
        created_at: None,
        content,
        stop_reason,
        usage: Usage::AnthropicJson(build_anthropic_usage_from_responses(body.get("usage"))),
        output_item_ids: OutputItemIds::Indexed,
    })
}

/// `output_text` and `refusal` parts become text blocks (empty ones dropped).
fn decode_message_item(item: &Value, content: &mut Vec<ContentBlock>) {
    let Some(parts) = item.get("content").and_then(|c| c.as_array()) else {
        return;
    };
    for part in parts {
        let field = match part.get("type").and_then(|t| t.as_str()).unwrap_or("") {
            "output_text" => "text",
            "refusal" => "refusal",
            _ => continue,
        };
        if let Some(text) = part.get(field).and_then(|t| t.as_str()) {
            if !text.is_empty() {
                content.push(ContentBlock::Text {
                    text: text.to_string(),
                });
            }
        }
    }
}

fn decode_function_call(
    item: &Value,
    response_completed: bool,
) -> Result<ContentBlock, ProxyError> {
    let call_id = item.get("call_id").and_then(|i| i.as_str()).unwrap_or("");
    let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let tool_use = |input: Value| ContentBlock::ToolUse {
        id: call_id.to_string(),
        name: name.to_string(),
        input,
        call: Default::default(),
    };
    let args_str = item
        .get("arguments")
        .and_then(|a| a.as_str())
        .unwrap_or("{}");
    let input: Value = if args_str.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str(args_str) {
            Ok(value) => value,
            Err(error) if !response_completed => {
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
    if !input.is_object() {
        if !response_completed {
            log::warn!(
                "[Responses] Replacing incomplete function_call '{name}' non-object arguments with an empty object"
            );
            return Ok(tool_use(json!({})));
        }
        return Err(ProxyError::TransformError(format!(
            "Function call arguments for '{name}' must be a JSON object"
        )));
    }
    Ok(tool_use(sanitize_anthropic_tool_use_input(name, input)))
}

/// A reasoning item becomes thinking (summary text, with the encrypted item
/// wrapped as its signature) or redacted thinking (encrypted, no summary).
fn decode_reasoning_item(item: &Value) -> Option<ContentBlock> {
    let block = anthropic_block_from_openai_reasoning_item(item)?;
    let field = |key: &str| block.get(key).and_then(Value::as_str).map(str::to_string);
    match block.get("type").and_then(Value::as_str) {
        Some("redacted_thinking") => Some(ContentBlock::RedactedThinking {
            data: field("data").unwrap_or_default(),
            source: None,
        }),
        Some("thinking") => Some(ContentBlock::Thinking {
            thinking: field("thinking").unwrap_or_default(),
            signature: field("signature"),
            source: None,
        }),
        _ => None,
    }
}

/// The Responses id for an IR response id (`resp_` prefixed; no id →
/// `resp_ccswitch`).
pub(crate) fn response_id(id: Option<&str>) -> String {
    match id {
        None => "resp_ccswitch".to_string(),
        Some(id) if id.starts_with("resp_") => id.to_string(),
        Some(id) => format!("resp_{id}"),
    }
}

/// Item ids of message / reasoning output items, see [`OutputItemIds`].
pub(crate) fn message_item_id(ids: OutputItemIds, response_id: &str, index: usize) -> String {
    match ids {
        OutputItemIds::Indexed => format!("{response_id}_msg_{index}"),
        OutputItemIds::PerResponse => format!("{response_id}_msg"),
    }
}

pub(crate) fn reasoning_item_id(ids: OutputItemIds, response_id: &str, index: usize) -> String {
    match ids {
        OutputItemIds::Indexed => format!("rs_{response_id}_{index}"),
        OutputItemIds::PerResponse => format!("rs_{response_id}"),
    }
}

/// The Responses tool-call arguments string of a tool-use block: the
/// upstream's raw arguments when the source kept them, else the parsed input
/// (with the Read tool's empty `pages` dropped).
pub(crate) fn tool_call_arguments(name: &str, input: &Value, call: &ToolCallExt) -> String {
    match &call.raw_arguments {
        Some(raw) => canonicalize_tool_arguments(Some(raw)),
        None => canonical_json_string(&sanitize_anthropic_tool_use_input(name, input.clone())),
    }
}

/// The Responses usage object of an IR usage.
pub(crate) fn encode_usage(usage: &Usage) -> Value {
    match usage {
        Usage::AnthropicJson(usage) => build_responses_usage_from_anthropic(Some(usage)),
        Usage::Counts(counts) => {
            build_responses_usage_from_anthropic(Some(&counts.to_anthropic_json()))
        }
        // OpenAI Chat totals and detail objects are kept verbatim.
        Usage::OpenAiChat { raw, .. } => chat_usage_to_responses_usage(raw.as_ref()),
    }
}

/// A reasoning output item for a thinking block. Thinking that came from
/// Anthropic is carried opaquely (`encrypted_content`; dropped when it has
/// no signature to replay); plain reasoning becomes a summary.
pub(crate) fn reasoning_output_item(item_id: &str, block: &ContentBlock) -> Option<Value> {
    match block {
        ContentBlock::Thinking {
            thinking,
            source: None,
            signature: None,
        } => Some(json!({
            "id": item_id,
            "type": "reasoning",
            "summary": [{ "type": "summary_text", "text": thinking }]
        })),
        _ => {
            responses_reasoning_item_from_anthropic_block(item_id, &anthropic_thinking_block(block))
        }
    }
}

/// Encode an IR response as a non-streaming Responses API response (Codex
/// client). `tool_context` maps upstream tool names back to the Codex tool
/// namespaces / custom tools of the original request.
pub(crate) fn encode_response(response: &Response, tool_context: &CodexToolContext) -> Value {
    let response_id = response_id(response.id.as_deref());
    let ids = response.output_item_ids;

    let mut output: Vec<Value> = Vec::new();
    let mut text_parts: Vec<Value> = Vec::new();
    let flush_text = |output: &mut Vec<Value>, text_parts: &mut Vec<Value>| {
        if !text_parts.is_empty() {
            let idx = output.len();
            output.push(json!({
                "id": message_item_id(ids, &response_id, idx),
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": std::mem::take(text_parts)
            }));
        }
    };

    for block in &response.content {
        match block {
            ContentBlock::Text { text } | ContentBlock::GenericText { text } => {
                text_parts.push(json!({
                    "type": "output_text",
                    "text": text,
                    "annotations": []
                }))
            }
            ContentBlock::Refusal { text } => text_parts.push(json!({
                "type": "refusal",
                "refusal": text
            })),
            ContentBlock::ToolUse {
                id,
                name,
                input,
                call,
            } => {
                flush_text(&mut output, &mut text_parts);
                let item_id = response_tool_call_item_id_from_chat_name(id, name, tool_context);
                output.push(response_tool_call_item_from_chat_name(
                    &item_id,
                    "completed",
                    id,
                    name,
                    &tool_call_arguments(name, input, call),
                    call.reasoning.as_deref(),
                    tool_context,
                ));
            }
            ContentBlock::Thinking { .. } | ContentBlock::RedactedThinking { .. } => {
                flush_text(&mut output, &mut text_parts);
                let idx = output.len();
                if let Some(item) =
                    reasoning_output_item(&reasoning_item_id(ids, &response_id, idx), block)
                {
                    output.push(item);
                }
            }
            ContentBlock::Image { .. }
            | ContentBlock::Document { .. }
            | ContentBlock::Audio { .. }
            | ContentBlock::ToolResult { .. }
            | ContentBlock::Unknown { .. } => {}
        }
    }
    flush_text(&mut output, &mut text_parts);

    let stop_reason = response.stop_reason;
    // pause_turn is unreachable on this path (Codex requests do not declare
    // Anthropic server-side tools); if it does occur, warn and complete.
    if stop_reason == Some(StopReason::PauseTurn) {
        log::warn!("[Codex] Received unexpected Anthropic stop_reason=pause_turn, treating it as completed");
    }
    let (status, incomplete_reason) = stop_reason
        .map(StopReason::responses_status)
        .unwrap_or(("completed", None));

    let mut result = json!({
        "id": response_id,
        "object": "response",
        "created_at": response.created_at.unwrap_or(0),
        "status": status,
        "model": response.model,
        "output": output,
        "usage": encode_usage(&response.usage)
    });
    if let Some(reason) = incomplete_reason {
        result["incomplete_details"] = json!({ "reason": reason });
    }
    result
}

/// The Anthropic block a reasoning item wraps: the source block verbatim
/// when the IR came from Anthropic, otherwise rebuilt from the IR fields.
fn anthropic_thinking_block(block: &ContentBlock) -> Value {
    match block {
        ContentBlock::Thinking {
            source: Some(source),
            ..
        }
        | ContentBlock::RedactedThinking {
            source: Some(source),
            ..
        } => source.clone(),
        other => super::anthropic::encode_block(other),
    }
}

/// Target-side options of a Responses request.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RequestOptions<'a> {
    /// `prompt_cache_key` to inject for cache routing.
    pub cache_key: Option<&'a str>,
    /// The upstream is the ChatGPT Plus/Pro reverse proxy
    /// (`chatgpt.com/backend-api/codex`), see [`apply_codex_oauth_contract`].
    pub codex_oauth: bool,
    /// Codex FAST mode (`service_tier: priority`); only with `codex_oauth`.
    pub codex_fast_mode: bool,
}

/// Encode an IR request as an OpenAI Responses request body.
pub(crate) fn encode_request(req: &Request, options: RequestOptions<'_>) -> Value {
    let mut result = json!({});

    // NOTE: model mapping happens upstream (proxy::model_mapper).
    if let Some(model) = &req.model {
        result["model"] = json!(model);
    }

    // system → instructions
    let instructions = req.system.join("\n\n");
    if !instructions.is_empty() {
        result["instructions"] = json!(instructions);
    }

    if req.input_shape == InputShape::Array {
        let mut input = Vec::new();
        for message in &req.messages {
            encode_input_message(message, &mut input);
        }
        result["input"] = json!(input);
    }

    // Responses uses max_output_tokens for every model.
    if let Some(v) = &req.max_tokens {
        result["max_output_tokens"] = v.clone();
    }
    if let Some(v) = &req.temperature {
        result["temperature"] = v.clone();
    }
    if let Some(v) = &req.top_p {
        result["top_p"] = v.clone();
    }
    if let Some(v) = &req.stream {
        result["stream"] = v.clone();
    }

    if let Some(model) = &req.model {
        if supports_reasoning_effort(model) {
            if let Some(effort) = req.reasoning_effort {
                result["reasoning"] = json!({ "effort": effort });
            }
        }
    }

    // stop_sequences are dropped (Responses has no equivalent).

    let tools: Vec<Value> = req
        .tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "name": t.name,
                "description": t.description,
                "parameters": clean_schema(t.input_schema.clone())
            })
        })
        .collect();
    if !tools.is_empty() {
        result["tools"] = json!(tools);
    }

    if let Some(choice) = &req.tool_choice {
        result["tool_choice"] = encode_tool_choice(choice, req.tool_choice_shorthand);
    }

    if let Some(key) = options.cache_key {
        result["prompt_cache_key"] = json!(key);
    }

    if options.codex_oauth {
        apply_codex_oauth_contract(&mut result, req.include.as_ref(), options.codex_fast_mode);
    }

    result
}

/// A bare string choice is forwarded as sent; Anthropic `any` is spelled
/// `required` and a forced tool becomes a function selector.
fn encode_tool_choice(choice: &ToolChoice, shorthand: bool) -> Value {
    match (choice, shorthand) {
        (ToolChoice::Any, true) => json!("any"),
        (ToolChoice::Any, false) => json!("required"),
        (ToolChoice::Auto, _) => json!("auto"),
        (ToolChoice::None, _) => json!("none"),
        (ToolChoice::Tool { name }, _) => json!({ "type": "function", "name": name }),
        (ToolChoice::Passthrough(value), _) => value.clone(),
    }
}

/// Codex OAuth (ChatGPT Plus/Pro reverse proxy) protocol contract, following
/// codex-rs `ResponsesApiRequest` (codex-rs/codex-api/src/common.rs): fields
/// outside it are rejected with "Unsupported parameter", required ones must
/// be present.
///
/// - `store: false` (the consumer backend keeps no server-side state);
/// - `include` must contain `reasoning.encrypted_content`, otherwise
///   multi-turn reasoning is lost;
/// - `max_output_tokens` / `temperature` / `top_p` are removed;
/// - `instructions` / `tools` / `parallel_tool_calls` get defaults;
/// - `service_tier: priority` only in FAST mode;
/// - `stream` is always true (codex-rs hard-codes it and the SSE layer only
///   handles streams).
fn apply_codex_oauth_contract(result: &mut Value, include: Option<&Value>, fast_mode: bool) {
    const REASONING_MARKER: &str = "reasoning.encrypted_content";

    result["store"] = json!(false);
    if fast_mode {
        result["service_tier"] = json!("priority");
    }

    let mut includes: Vec<Value> = include
        .and_then(|v| v.as_array())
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

/// One IR message → Responses `input` items:
/// - text / image / document blocks → a message item of the same role;
/// - tool_use → its own `function_call` item, tool_result → its own
///   `function_call_output` item (flushing the text gathered so far);
/// - thinking carrying a bridged Responses reasoning item → that item;
///   other thinking is dropped.
fn encode_input_message(message: &Message, input: &mut Vec<Value>) {
    let role = message.role.as_str();
    let text_type = if role == "assistant" {
        "output_text"
    } else {
        "input_text"
    };
    let start = input.len();

    match &message.content {
        MessageContent::Text(text) => input.push(json!({
            "role": role,
            "content": [{ "type": text_type, "text": text }]
        })),
        MessageContent::Blocks(blocks) => {
            let mut parts: Vec<Value> = Vec::new();
            let flush = |input: &mut Vec<Value>, parts: &mut Vec<Value>| {
                if !parts.is_empty() {
                    input.push(json!({ "role": role, "content": std::mem::take(parts) }));
                }
            };
            for block in blocks {
                match block {
                    // Anthropic cache_control is not accepted under
                    // input[].content[] and is not carried by the IR.
                    ContentBlock::Text { text } => {
                        parts.push(json!({ "type": text_type, "text": text }))
                    }
                    ContentBlock::Image { source } => match image_part(source.as_ref()) {
                        Some(part) => parts.push(part),
                        None => {
                            log::warn!("[Responses] Unsupported or invalid Anthropic image block")
                        }
                    },
                    ContentBlock::Document { source, title } => {
                        match document_part(source.as_ref(), title.as_deref()) {
                            Some(part) => parts.push(part),
                            None => log::warn!(
                                "[Responses] Unsupported or invalid Anthropic document block"
                            ),
                        }
                    }
                    ContentBlock::ToolUse {
                        id,
                        name,
                        input: args,
                        ..
                    } => {
                        flush(input, &mut parts);
                        input.push(json!({
                            "type": "function_call",
                            "call_id": id,
                            "name": name,
                            "arguments": canonical_json_string(args)
                        }));
                    }
                    ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        is_error,
                        blocks,
                        ..
                    } => {
                        flush(input, &mut parts);
                        input.push(json!({
                            "type": "function_call_output",
                            "call_id": tool_use_id,
                            "output": tool_output(content.as_ref(), blocks.as_deref(), *is_error)
                        }));
                    }
                    ContentBlock::Thinking { .. } | ContentBlock::RedactedThinking { .. } => {
                        if let Some(item) = openai_reasoning_item_from_anthropic_block(
                            &anthropic_thinking_block(block),
                        ) {
                            flush(input, &mut parts);
                            input.push(item);
                        }
                    }
                    ContentBlock::GenericText { .. }
                    | ContentBlock::Refusal { .. }
                    | ContentBlock::Audio { .. }
                    | ContentBlock::Unknown { .. } => {}
                }
            }
            flush(input, &mut parts);
        }
        MessageContent::Missing | MessageContent::Opaque(_) => input.push(json!({ "role": role })),
    }

    // A replayed reasoning item is only valid when the same assistant
    // generation also contains a following message/function call item.
    // Reasoning-only incomplete turns otherwise brick the next request with
    // "reasoning item ... without its required following item".
    if role == "assistant" {
        let mut has_generated_follower = false;
        for index in (start..input.len()).rev() {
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

fn is_http_url(url: &&String) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// An `input_image` part: an http(s) URL, or base64 data as a data URL.
fn image_part(source: Option<&MediaSource>) -> Option<Value> {
    let source = source?;
    match source.kind.as_deref() {
        Some("url") => source
            .url
            .as_ref()
            .filter(is_http_url)
            .map(|url| json!({"type":"input_image","image_url":url})),
        Some("base64") | None => {
            let data = source.data.as_deref().filter(|data| !data.is_empty())?;
            let media_type = source.media_type.as_deref().unwrap_or("image/png");
            Some(json!({
                "type":"input_image",
                "image_url":format!("data:{media_type};base64,{data}")
            }))
        }
        _ => None,
    }
}

/// An `input_file` part: an http(s) URL, or base64 data as a data URL.
fn document_part(source: Option<&MediaSource>, title: Option<&str>) -> Option<Value> {
    let source = source?;
    let filename = title.unwrap_or("document.pdf");
    match source.kind.as_deref() {
        Some("url") => source
            .url
            .as_ref()
            .filter(is_http_url)
            .map(|url| json!({"type":"input_file","file_url":url,"filename":filename})),
        Some("base64") => {
            let data = source.data.as_deref().filter(|data| !data.is_empty())?;
            let media_type = source.media_type.as_deref().unwrap_or("application/pdf");
            Some(json!({
                "type":"input_file",
                "file_data":format!("data:{media_type};base64,{data}"),
                "filename":filename
            }))
        }
        _ => None,
    }
}

/// A tool result's `output`: a plain string when it is one (and not an
/// error), otherwise a list of input parts, led by the error marker for
/// errors. Parts that cannot be carried are serialized as text.
fn tool_output(
    content: Option<&Value>,
    blocks: Option<&[(ContentBlock, Value)]>,
    is_error: bool,
) -> Value {
    if !is_error {
        if let Some(Value::String(text)) = content {
            return json!(text);
        }
    }

    let mut output = Vec::new();
    if is_error {
        output.push(json!({"type":"input_text","text":TOOL_RESULT_ERROR_MARKER}));
    }
    let as_text = |raw: &Value| json!({"type":"input_text","text":canonical_json_string(raw)});

    match (content, blocks) {
        (Some(Value::String(text)), _) => output.push(json!({"type":"input_text","text":text})),
        (Some(Value::Array(_)), Some(blocks)) => {
            for (block, raw) in blocks {
                let part = match block {
                    ContentBlock::Text { text } => Some(json!({"type":"input_text","text":text})),
                    ContentBlock::Image { source } => image_part(source.as_ref()),
                    ContentBlock::Document { source, title } => {
                        document_part(source.as_ref(), title.as_deref())
                    }
                    _ => None,
                };
                output.push(part.unwrap_or_else(|| as_text(raw)));
            }
        }
        (Some(value), _) => output.push(as_text(value)),
        (None, _) => {}
    }

    Value::Array(output)
}

/// Request parameters other targets forward verbatim when present (OpenAI
/// Chat accepts them as-is).
const PASSTHROUGH_FIELDS: &[&str] = &[
    "max_tokens",
    "max_completion_tokens",
    "frequency_penalty",
    "logit_bias",
    "logprobs",
    "metadata",
    "n",
    "parallel_tool_calls",
    "presence_penalty",
    "response_format",
    "seed",
    "service_tier",
    "stop",
    "stream_options",
    "top_logprobs",
    "user",
];

/// Decode an OpenAI Responses request body (Codex client).
///
/// `input` is a flat item list; each item becomes one IR message (tool calls,
/// tool outputs and reasoning items as single-block assistant / `tool`
/// messages) and targets regroup them. The Codex tool table (namespaces,
/// custom tools, tool search — including tools loaded by earlier
/// `tool_search_output` items) is resolved once here; tool-call and
/// tool-choice names are already the flat upstream names.
pub(crate) fn decode_request(body: &Value) -> Request {
    let tool_context = build_codex_tool_context_from_request(body);
    let mut extra = serde_json::Map::new();
    if let Some(model) = body.get("model").filter(|model| !model.is_string()) {
        extra.insert("model".to_string(), model.clone());
    }
    for key in PASSTHROUGH_FIELDS {
        if let Some(value) = body.get(*key) {
            extra.insert(key.to_string(), value.clone());
        }
    }

    let input = body.get("input");
    let (input_shape, messages) = match input {
        None => (InputShape::Absent, Vec::new()),
        Some(Value::String(text)) => (
            InputShape::String,
            vec![Message::new("user", MessageContent::Text(text.clone()))],
        ),
        Some(Value::Array(items)) => (
            InputShape::Array,
            items
                .iter()
                .map(|item| decode_input_item(item, &tool_context))
                .collect(),
        ),
        Some(item @ Value::Object(_)) => (
            InputShape::Object,
            vec![decode_input_item(item, &tool_context)],
        ),
        Some(_) => (InputShape::Other, Vec::new()),
    };

    Request {
        model: body
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
        system_source: match body.get("instructions") {
            None => SystemSource::Absent,
            Some(Value::String(text)) => SystemSource::Text(text.clone()),
            Some(Value::Array(parts)) => SystemSource::Blocks(
                parts
                    .iter()
                    .filter_map(|part| {
                        part.get("text")
                            .and_then(Value::as_str)
                            .or_else(|| part.as_str())
                    })
                    .map(str::to_string)
                    .collect(),
            ),
            Some(_) => SystemSource::Invalid,
        },
        messages,
        max_tokens: body.get("max_output_tokens").cloned(),
        temperature: body.get("temperature").cloned(),
        top_p: body.get("top_p").cloned(),
        stream: body.get("stream").cloned(),
        reasoning: body.get("reasoning").cloned(),
        tools: tool_context
            .chat_tools()
            .iter()
            .map(|chat_tool| {
                let function = chat_tool.get("function").unwrap_or(&Value::Null);
                Tool {
                    name: function
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    description: function.get("description").cloned(),
                    input_schema: function.get("parameters").cloned().unwrap_or(Value::Null),
                    strict: function.get("strict").cloned(),
                    chat_definition: Some(chat_tool.clone()),
                }
            })
            .collect(),
        tool_choice: body
            .get("tool_choice")
            .map(|choice| decode_tool_choice(choice, &tool_context)),
        tool_choice_shorthand: body.get("tool_choice").is_some_and(Value::is_string),
        codex_tools: Some(tool_context),
        include: body.get("include").cloned(),
        input_shape,
        extra,
        ..Request::default()
    }
}

fn decode_tool_choice(choice: &Value, tool_context: &CodexToolContext) -> ToolChoice {
    let name = |obj: &serde_json::Map<String, Value>| {
        obj.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match choice {
        Value::String(s) => match s.as_str() {
            "required" => ToolChoice::Any,
            "auto" => ToolChoice::Auto,
            "none" => ToolChoice::None,
            _ => ToolChoice::Passthrough(choice.clone()),
        },
        Value::Object(obj) => match obj.get("type").and_then(Value::as_str) {
            Some("function") => ToolChoice::Tool {
                name: tool_context.chat_name_for_response_function(
                    &name(obj),
                    obj.get("namespace").and_then(Value::as_str),
                ),
            },
            Some("custom") => ToolChoice::Tool { name: name(obj) },
            Some("tool_search") => ToolChoice::Tool {
                name: TOOL_SEARCH_PROXY_NAME.to_string(),
            },
            _ => ToolChoice::Passthrough(choice.clone()),
        },
        _ => ToolChoice::Passthrough(choice.clone()),
    }
}

fn decode_input_item(item: &Value, tool_context: &CodexToolContext) -> Message {
    let str_field = |key: &str| item.get(key).and_then(Value::as_str);
    let call_id = || {
        str_field("call_id")
            .or_else(|| str_field("id"))
            .unwrap_or("")
            .to_string()
    };
    let tool_call = |id: String, name: String, input: Value, call: ToolCallExt| {
        let call = ToolCallExt {
            status: str_field("status").map(str::to_string),
            reasoning: extract_reasoning_field_text(item),
            ..call
        };
        Message::new(
            "assistant",
            MessageContent::Blocks(vec![ContentBlock::ToolUse {
                id,
                name,
                input,
                call,
            }]),
        )
    };
    let tool_output = |kind: ToolOutputKind| {
        let (blocks, is_error) = match item.get("output") {
            Some(Value::Array(parts)) => {
                let mut is_error = false;
                let blocks = parts
                    .iter()
                    .filter_map(|part| {
                        let block = match part.get("type").and_then(Value::as_str) {
                            Some("input_text" | "output_text") => {
                                let text = part.get("text").and_then(Value::as_str)?;
                                if text == TOOL_RESULT_ERROR_MARKER {
                                    is_error = true;
                                    return None;
                                }
                                ContentBlock::Text {
                                    text: text.to_string(),
                                }
                            }
                            Some("input_image") => ContentBlock::Image {
                                source: Some(image_source(part)),
                            },
                            Some("input_file") => file_block(part),
                            _ => ContentBlock::Unknown { raw: part.clone() },
                        };
                        Some((block, part.clone()))
                    })
                    .collect();
                (Some(blocks), is_error)
            }
            _ => (None, false),
        };
        Message::new(
            "tool",
            MessageContent::Blocks(vec![ContentBlock::ToolResult {
                tool_use_id: str_field("call_id").unwrap_or("").to_string(),
                content: item.get("output").cloned(),
                is_error,
                blocks,
                kind,
                item: Some(item.clone()),
            }]),
        )
    };

    let mut message = match str_field("type") {
        Some("function_call") => {
            let name = str_field("name").unwrap_or("");
            let arguments = item.get("arguments").cloned();
            tool_call(
                call_id(),
                tool_context.chat_name_for_response_function(name, str_field("namespace")),
                arguments
                    .as_ref()
                    .and_then(Value::as_str)
                    .and_then(|args| serde_json::from_str(args).ok())
                    .unwrap_or_else(|| json!({})),
                ToolCallExt {
                    kind: ToolCallKind::Function,
                    raw_arguments: arguments,
                    original_name: Some(name.to_string()),
                    ..ToolCallExt::default()
                },
            )
        }
        Some("custom_tool_call") => tool_call(
            call_id(),
            str_field("name").unwrap_or("").to_string(),
            json!({ "input": item.get("input").cloned().unwrap_or_else(|| json!("")) }),
            ToolCallExt {
                kind: ToolCallKind::Custom,
                ..ToolCallExt::default()
            },
        ),
        Some("tool_search_call") => tool_call(
            call_id(),
            TOOL_SEARCH_PROXY_NAME.to_string(),
            item.get("arguments")
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({})),
            ToolCallExt {
                kind: ToolCallKind::ToolSearch,
                raw_arguments: item.get("arguments").cloned(),
                ..ToolCallExt::default()
            },
        ),
        Some("function_call_output") => tool_output(ToolOutputKind::Function),
        Some("custom_tool_call_output") => tool_output(ToolOutputKind::Custom),
        Some("tool_search_output") => tool_output(ToolOutputKind::ToolSearch),
        Some("reasoning") => Message::new(
            "assistant",
            MessageContent::Blocks(vec![ContentBlock::Thinking {
                thinking: extract_reasoning_summary_text(item).unwrap_or_default(),
                signature: None,
                // Anthropic thinking a previous turn carried in
                // `encrypted_content` (see `responses_reasoning_item_from_anthropic_block`).
                source: str_field("encrypted_content").and_then(decode_anthropic_thinking_block),
            }]),
        ),
        Some("input_text" | "input_image" | "input_file" | "input_audio") => {
            let mut message = Message::new(
                str_field("role").unwrap_or("user"),
                MessageContent::Blocks(decode_part(item).into_iter().collect()),
            );
            message.meta.bare = true;
            message
        }
        // A message item, or any other item carrying a role / content.
        _ => {
            let content = match item.get("content") {
                None => MessageContent::Missing,
                Some(Value::String(text)) => MessageContent::Text(text.clone()),
                Some(Value::Array(parts)) => {
                    MessageContent::Blocks(parts.iter().filter_map(decode_part).collect())
                }
                Some(other) => MessageContent::Opaque(other.clone()),
            };
            let mut message = Message::new(str_field("role").unwrap_or("user"), content);
            message.meta.reasoning = extract_reasoning_field_text(item);
            message
        }
    };
    message.meta.role_missing = item.get("role").is_none();
    message
}

/// One content part of a Responses message (or a bare content item).
fn decode_part(part: &Value) -> Option<ContentBlock> {
    let text = |key: &str| part.get(key).and_then(Value::as_str).map(str::to_string);
    match part.get("type").and_then(Value::as_str).unwrap_or("") {
        "input_text" | "output_text" => text("text").map(|text| ContentBlock::Text { text }),
        "text" => text("text").map(|text| ContentBlock::GenericText { text }),
        "refusal" => text("refusal").map(|text| ContentBlock::Refusal { text }),
        "input_image" => part.get("image_url").map(|_| ContentBlock::Image {
            source: Some(image_source(part)),
        }),
        "input_file" => Some(file_block(part)),
        "input_audio" => part
            .get("input_audio")
            .map(|input_audio| ContentBlock::Audio {
                input_audio: input_audio.clone(),
            }),
        _ => None,
    }
}

/// `data:<media type>;…,<data>` → (media type, data).
fn parse_data_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let media_type = meta.split(';').next().unwrap_or_default();
    Some((media_type.to_string(), data.to_string()))
}

/// An `input_image` part's `image_url` (a string or `{url}`): a data URL is
/// base64 data, an http(s) URL a URL source; anything else has no kind.
fn image_source(part: &Value) -> MediaSource {
    let image_url = part.get("image_url");
    let mut source = MediaSource {
        openai_part: image_url.cloned(),
        ..MediaSource::default()
    };
    let url = image_url.and_then(|v| v.as_str().or_else(|| v.get("url").and_then(Value::as_str)));
    if let Some(url) = url {
        if url.starts_with("data:") {
            if let Some((media_type, data)) = parse_data_url(url) {
                source.kind = Some("base64".to_string());
                source.media_type = Some(media_type);
                source.data = Some(data);
            }
        } else if url.starts_with("http://") || url.starts_with("https://") {
            source.kind = Some("url".to_string());
            source.url = Some(url.to_string());
        }
    }
    source
}

/// An `input_file` part: an http(s) `file_url`, else non-empty base64
/// `file_data`; the part itself is kept for targets that take file ids.
fn file_block(part: &Value) -> ContentBlock {
    let mut source = MediaSource {
        openai_part: Some(part.clone()),
        ..MediaSource::default()
    };
    if let Some(url) = part
        .get("file_url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
    {
        source.kind = Some("url".to_string());
        source.url = Some(url.to_string());
    } else if let Some((media_type, data)) = part
        .get("file_data")
        .and_then(Value::as_str)
        .and_then(parse_data_url)
        .filter(|(_, data)| !data.is_empty())
    {
        source.kind = Some("base64".to_string());
        source.media_type = Some(media_type);
        source.data = Some(data);
    }
    ContentBlock::Document {
        source: Some(source),
        title: part
            .get("filename")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
    }
}

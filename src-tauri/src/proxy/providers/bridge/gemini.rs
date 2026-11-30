//! Gemini `generateContent` codec for the bridge IR (REF-04).
//!
//! Implemented: request encode (with Gemini shadow replay) and response
//! decode (Gemini upstream → any client; the Anthropic client encodes it with
//! `anthropic::encode_response`). The decoder records the assistant turn in
//! the Gemini shadow store, because Gemini needs the verbatim parts (thought
//! signatures, tool-call ids) replayed on the next request; the encoder
//! replays them.

use super::ir::{
    ContentBlock, InputShape, MediaSource, Message, MessageContent, OutputItemIds, Request,
    Response, SystemSource, ToolChoice, Usage,
};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::bridge_common::StopReason;
use crate::proxy::providers::gemini_schema::build_gemini_function_declaration;
use crate::proxy::providers::gemini_shadow::{GeminiAssistantTurn, GeminiShadowStore};
use crate::proxy::providers::transform_gemini::{
    extract_tool_call_meta, gemini_usage_counts, is_synthesized_tool_call_id,
    rectify_tool_call_parts, synthesize_tool_call_id, AnthropicToolSchemaHints,
};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// Where the decoded turn is recorded for replay (all three must be known).
pub(crate) struct ShadowTarget<'a> {
    pub store: &'a GeminiShadowStore,
    pub provider_id: &'a str,
    pub session_id: &'a str,
}

/// Decode a non-streaming Gemini response body.
pub(crate) fn decode_response(
    body: &Value,
    shadow: Option<ShadowTarget<'_>>,
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> Result<Response, ProxyError> {
    let id = body
        .get("responseId")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let model = body
        .get("modelVersion")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let usage = Usage::Counts(gemini_usage_counts(body.get("usageMetadata")));

    if let Some(block_reason) = body
        .get("promptFeedback")
        .and_then(|value| value.get("blockReason"))
        .and_then(|value| value.as_str())
    {
        return Ok(Response {
            id: Some(id),
            model,
            created_at: None,
            output_item_ids: OutputItemIds::Indexed,
            content: vec![ContentBlock::Text {
                text: format!("Request blocked by Gemini safety filters: {block_reason}"),
            }],
            stop_reason: Some(StopReason::Refusal),
            usage,
        });
    }

    let candidate = body
        .get("candidates")
        .and_then(|value| value.as_array())
        .and_then(|value| value.first())
        .ok_or_else(|| {
            ProxyError::TransformError("No candidates in Gemini response".to_string())
        })?;

    let parts = candidate
        .get("content")
        .and_then(|value| value.get("parts"))
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let rectified_parts = rectified_parts_with_ids(parts, tool_schema_hints);

    let mut content = Vec::new();
    let mut has_tool_use = false;
    for part in &rectified_parts {
        if part.get("thought").and_then(|value| value.as_bool()) == Some(true) {
            continue;
        }
        if let Some(text) = part.get("text").and_then(|value| value.as_str()) {
            if !text.is_empty() {
                content.push(ContentBlock::Text {
                    text: text.to_string(),
                });
            }
            continue;
        }
        if let Some(function_call) = part.get("functionCall") {
            has_tool_use = true;
            content.push(ContentBlock::ToolUse {
                id: function_call
                    .get("id")
                    .and_then(|value| value.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(synthesize_tool_call_id),
                name: function_call
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                input: function_call
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
                call: Default::default(),
            });
        }
    }

    let stop_reason = StopReason::from_gemini_finish_reason(
        candidate
            .get("finishReason")
            .and_then(|value| value.as_str()),
        has_tool_use,
    )
    .unwrap_or_else(|other| {
        log::warn!("[Claude/Gemini] Unknown Gemini finishReason `{other}`, using end_turn");
        StopReason::EndTurn
    });

    if let (Some(shadow), Some(candidate_content)) = (shadow, candidate.get("content")) {
        let mut shadow_content = candidate_content.clone();
        if let Some(parts_value) = shadow_content.get_mut("parts") {
            *parts_value = json!(rectified_parts.clone());
        }
        shadow.store.record_assistant_turn(
            shadow.provider_id,
            shadow.session_id,
            shadow_content,
            extract_tool_call_meta(&rectified_parts),
        );
    }

    Ok(Response {
        id: Some(id),
        model,
        created_at: None,
        output_item_ids: OutputItemIds::Indexed,
        content,
        stop_reason: Some(stop_reason),
        usage,
    })
}

/// Rectify tool-call arguments against the request's tool schemas and give
/// every `functionCall` an id.
///
/// Ids are synthesized here, once, so the Anthropic-visible `tool_use` block,
/// the shadow store's `assistant_content` and its `tool_calls` metadata all
/// see the same id. Otherwise the client would receive id A while the shadow
/// stored id B, and the next round's `tool_result(tool_use_id=A)` would fail
/// to resolve (`Unable to resolve Gemini functionResponse.name`). The
/// streaming path has the same property via `tool_call_snapshots`.
fn rectified_parts_with_ids(
    parts: Vec<Value>,
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> Vec<Value> {
    let mut rectified_parts = parts;
    rectify_tool_call_parts(&mut rectified_parts, tool_schema_hints);
    for part in rectified_parts.iter_mut() {
        let Some(function_call) = part.get_mut("functionCall").and_then(|v| v.as_object_mut())
        else {
            continue;
        };
        let needs_synth = function_call
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.is_empty())
            .unwrap_or(true);
        if needs_synth {
            function_call.insert("id".to_string(), json!(synthesize_tool_call_id()));
        }
    }
    rectified_parts
}

/// Encode an IR request as a Gemini `generateContent` request body.
///
/// `shadow_turns` are the assistant turns this session already received from
/// Gemini (see `GeminiShadowStore`). Anthropic clients strip Gemini-only
/// state from the history they send back (thought signatures, tool-call ids
/// Gemini expects to see again), so the matching recorded turn is replayed
/// verbatim in place of the client's copy, and its tool names / signatures
/// are used to complete the remaining tool calls and results.
pub(crate) fn encode_request(
    req: &Request,
    shadow_turns: &[GeminiAssistantTurn],
) -> Result<Value, ProxyError> {
    let mut result = json!({});

    if let Some(system) = encode_system_instruction(req)? {
        result["systemInstruction"] = system;
    }

    if req.input_shape == InputShape::Array {
        result["contents"] = json!(encode_contents(&req.messages, shadow_turns)?);
    }

    let mut config = Map::new();
    for (key, value) in [
        ("maxOutputTokens", &req.max_tokens),
        ("temperature", &req.temperature),
        ("topP", &req.top_p),
        ("stopSequences", &req.stop_sequences),
    ] {
        if let Some(value) = value {
            config.insert(key.to_string(), value.clone());
        }
    }
    if !config.is_empty() {
        result["generationConfig"] = Value::Object(config);
    }

    let function_declarations: Vec<Value> = req
        .tools
        .iter()
        .map(|tool| {
            build_gemini_function_declaration(
                &tool.name,
                tool.description.as_ref().and_then(|value| value.as_str()),
                tool.input_schema.clone(),
            )
        })
        .collect();
    if !function_declarations.is_empty() {
        result["tools"] = json!([{ "functionDeclarations": function_declarations }]);
    }

    if let Some(tool_config) = encode_tool_choice(req)? {
        result["toolConfig"] = tool_config;
    }

    Ok(result)
}

/// The system prompt (verbatim — Gemini keeps the Claude Code billing
/// header) followed by every `system`-role message, joined by blank lines.
fn encode_system_instruction(req: &Request) -> Result<Option<Value>, ProxyError> {
    let invalid_system =
        || ProxyError::TransformError("Anthropic system must be a string or an array".to_string());
    let mut texts: Vec<String> = Vec::new();
    let mut extend = |segments: &[String]| {
        texts.extend(segments.iter().filter(|text| !text.is_empty()).cloned());
    };

    match &req.system_source {
        SystemSource::Absent => {}
        SystemSource::Text(text) => extend(std::slice::from_ref(text)),
        SystemSource::Blocks(segments) => extend(segments),
        SystemSource::Invalid => return Err(invalid_system()),
    }
    if req.input_shape == InputShape::Array {
        for message in req.messages.iter().filter(|m| m.role == "system") {
            match &message.content {
                MessageContent::Missing => {}
                MessageContent::Text(text) => extend(std::slice::from_ref(text)),
                MessageContent::Blocks(_) => {
                    extend(message.meta.system_texts.as_deref().unwrap_or_default())
                }
                MessageContent::Opaque(_) => return Err(invalid_system()),
            }
        }
    }

    if texts.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({ "parts": [{ "text": texts.join("\n\n") }] })))
}

/// Gemini accepts `auto` / `none` as bare strings; `any` and a forced tool
/// only in object form. Other choices are rejected (an object without a
/// type, or a non-string non-object choice, is ignored).
fn encode_tool_choice(req: &Request) -> Result<Option<Value>, ProxyError> {
    let Some(choice) = &req.tool_choice else {
        return Ok(None);
    };
    let mode = |config: Value| Ok(Some(json!({ "functionCallingConfig": config })));
    let unsupported_string = |choice: &str| {
        Err(ProxyError::TransformError(format!(
            "Unsupported Gemini tool_choice string: {choice}"
        )))
    };
    match choice {
        ToolChoice::Auto => mode(json!({ "mode": "AUTO" })),
        ToolChoice::None => mode(json!({ "mode": "NONE" })),
        ToolChoice::Any if req.tool_choice_shorthand => unsupported_string("any"),
        ToolChoice::Any => mode(json!({ "mode": "ANY" })),
        ToolChoice::Tool { name } => mode(json!({
            "mode": "ANY",
            "allowedFunctionNames": [name]
        })),
        ToolChoice::Passthrough(Value::String(other)) => unsupported_string(other),
        ToolChoice::Passthrough(Value::Object(object)) => {
            match object.get("type").and_then(|value| value.as_str()) {
                Some(other) => Err(ProxyError::TransformError(format!(
                    "Unsupported Gemini tool_choice type: {other}"
                ))),
                None => Ok(None),
            }
        }
        ToolChoice::Passthrough(_) => Ok(None),
    }
}

fn encode_contents(
    messages: &[Message],
    shadow_turns: &[GeminiAssistantTurn],
) -> Result<Vec<Value>, ProxyError> {
    let mut contents = Vec::new();
    let mut used_shadow_indices = HashSet::new();
    let total_assistant_messages = messages.iter().filter(|m| m.role == "assistant").count();
    let effective_shadow_turns = if shadow_turns.len() > total_assistant_messages {
        &shadow_turns[shadow_turns.len() - total_assistant_messages..]
    } else {
        shadow_turns
    };

    // Tool names resolve tool_result → functionResponse.name; thought
    // signatures are re-attached when replaying tool_use → functionCall.
    let mut tool_name_by_id = build_tool_name_map_from_shadow_turns(shadow_turns);
    let mut thought_signature_by_id = build_thought_signature_map_from_shadow_turns(shadow_turns);

    // Seed tool names from every tool_use in the history, so a tool_result
    // still resolves when the shadow store has aged out its turn (long
    // conversations, restarts, session churn).
    for message in messages.iter().filter(|m| m.role == "assistant") {
        for block in message.blocks() {
            if let ContentBlock::ToolUse { id, name, .. } = block {
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id
                        .entry(id.clone())
                        .or_insert_with(|| name.clone());
                }
            }
        }
    }

    let shadow_start_index = total_assistant_messages.saturating_sub(effective_shadow_turns.len());
    let mut assistant_seen_index = 0usize;

    for message in messages {
        let role = message.role.as_str();
        if role == "system" {
            continue;
        }
        let gemini_role = if role == "assistant" { "model" } else { "user" };

        let mut shadow_replay = None;
        if role == "assistant" {
            let positional_shadow_index = assistant_seen_index
                .checked_sub(shadow_start_index)
                .filter(|index| *index < effective_shadow_turns.len())
                .filter(|index| !used_shadow_indices.contains(index));
            let tool_use_match_index = find_matching_shadow_turn(message, effective_shadow_turns)
                .filter(|index| !used_shadow_indices.contains(index));
            assistant_seen_index += 1;

            if let Some(index) = tool_use_match_index.or(positional_shadow_index) {
                used_shadow_indices.insert(index);
                let shadow_turn = &effective_shadow_turns[index];
                merge_tool_names_from_shadow(shadow_turn, &mut tool_name_by_id);
                merge_thought_signatures_from_shadow(shadow_turn, &mut thought_signature_by_id);
                shadow_replay = shadow_parts(&shadow_turn.assistant_content);
            }
        }
        let parts = match shadow_replay {
            Some(parts) => parts,
            None => encode_parts(message, &mut tool_name_by_id, &thought_signature_by_id)?,
        };

        if role == "assistant" {
            merge_tool_names_from_parts(&parts, &mut tool_name_by_id);
        }

        contents.push(json!({ "role": gemini_role, "parts": parts }));
    }

    Ok(contents)
}

/// The shadow turn holding this assistant message's tool calls: by tool-call
/// id first (identical tool suffixes across servers, e.g. `server_a:search`
/// and `server_b:search`, would otherwise match the wrong turn and mis-route
/// replay state), then by (normalized) tool name.
fn find_matching_shadow_turn(
    message: &Message,
    shadow_turns: &[GeminiAssistantTurn],
) -> Option<usize> {
    let mut tool_use_ids = HashSet::new();
    let mut tool_use_names = HashSet::new();
    for block in message.blocks() {
        let ContentBlock::ToolUse { id, name, .. } = block else {
            continue;
        };
        if !id.is_empty() {
            tool_use_ids.insert(id.as_str());
        }
        if !name.is_empty() {
            tool_use_names.insert(name.as_str());
            tool_use_names.insert(normalize_tool_name(name));
        }
    }
    if tool_use_ids.is_empty() && tool_use_names.is_empty() {
        return None;
    }

    if !tool_use_ids.is_empty() {
        if let Some(index) = shadow_turns.iter().position(|turn| {
            turn.tool_calls.iter().any(|tool_call| {
                tool_call
                    .id
                    .as_deref()
                    .is_some_and(|id| tool_use_ids.contains(id))
            })
        }) {
            return Some(index);
        }
    }

    shadow_turns.iter().position(|turn| {
        turn.tool_calls.iter().any(|tool_call| {
            tool_use_names.contains(tool_call.name.as_str())
                || tool_use_names.contains(normalize_tool_name(&tool_call.name))
        })
    })
}

fn normalize_tool_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn encode_parts(
    message: &Message,
    tool_name_by_id: &mut HashMap<String, String>,
    thought_signature_by_id: &HashMap<String, String>,
) -> Result<Vec<Value>, ProxyError> {
    let blocks = match &message.content {
        MessageContent::Missing => return Ok(Vec::new()),
        MessageContent::Text(text) => return Ok(vec![json!({ "text": text })]),
        MessageContent::Opaque(_) => {
            return Err(ProxyError::TransformError(
                "Anthropic message content must be a string or array".to_string(),
            ))
        }
        MessageContent::Blocks(blocks) => blocks,
    };

    let mut parts = Vec::new();
    for block in blocks {
        match block {
            ContentBlock::Text { text } => parts.push(json!({ "text": text })),
            ContentBlock::Image { source } => {
                parts.push(inline_data(source.as_ref(), "image", "image/png")?)
            }
            ContentBlock::Document { source, .. } => {
                parts.push(inline_data(source.as_ref(), "document", "application/pdf")?)
            }
            ContentBlock::ToolUse {
                id, name, input, ..
            } => {
                if message.role != "assistant" {
                    return Err(ProxyError::TransformError(
                        "tool_use blocks are only valid in assistant messages".to_string(),
                    ));
                }
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id.insert(id.clone(), name.clone());
                }

                // A synthesized id is an internal proxy identifier — never
                // forward it to Gemini, which disambiguates a missing id by
                // call order, matching its own earlier response shape.
                let mut function_call = json!({ "name": name, "args": input });
                if !id.is_empty() && !is_synthesized_tool_call_id(id) {
                    function_call["id"] = json!(id);
                }
                // Gemini requires the thought_signature it attached to every
                // functionCall of a multi-turn tool exchange ("missing a
                // `thought_signature`"); Anthropic clients drop it.
                if let Some(signature) = thought_signature_by_id.get(id) {
                    function_call["thoughtSignature"] = json!(signature);
                }
                parts.push(json!({ "functionCall": function_call }));
            }
            ContentBlock::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let name = tool_name_by_id
                    .get(tool_use_id)
                    .cloned()
                    .or_else(|| {
                        // Last resort: a tool_use with this id elsewhere in
                        // the same message (non-standard client behaviour).
                        blocks.iter().find_map(|block| match block {
                            // A tool_use without a name cannot name the
                            // response; reject it like the pre-IR code did.
                            ContentBlock::ToolUse { id, name, .. }
                                if id == tool_use_id && !name.is_empty() =>
                            {
                                Some(name.clone())
                            }
                            _ => None,
                        })
                    })
                    .ok_or_else(|| {
                        ProxyError::TransformError(format!(
                            "Unable to resolve Gemini functionResponse.name for tool_use_id `{tool_use_id}`"
                        ))
                    })?;

                // See `tool_use` above: synthesized ids must not leak upstream.
                let mut function_response = json!({
                    "name": name,
                    "response": tool_result_response(content.as_ref())
                });
                if !tool_use_id.is_empty() && !is_synthesized_tool_call_id(tool_use_id) {
                    function_response["id"] = json!(tool_use_id);
                }
                parts.push(json!({ "functionResponse": function_response }));
            }
            _ => {}
        }
    }
    Ok(parts)
}

/// An `inlineData` part; Gemini Native only takes base64 sources.
fn inline_data(
    source: Option<&MediaSource>,
    what: &str,
    default_mime: &str,
) -> Result<Value, ProxyError> {
    let source = source
        .ok_or_else(|| ProxyError::TransformError(format!("Gemini {what} block missing source")))?;
    let kind = source.kind.as_deref().unwrap_or("");
    if kind != "base64" {
        return Err(ProxyError::TransformError(format!(
            "Gemini Native only supports base64 {what} sources, got `{kind}`"
        )));
    }
    Ok(json!({
        "inlineData": {
            "mimeType": source.media_type.as_deref().unwrap_or(default_mime),
            "data": source.data.as_deref().unwrap_or("")
        }
    }))
}

fn tool_result_response(content: Option<&Value>) -> Value {
    match content {
        Some(Value::String(text)) => json!({ "content": text }),
        Some(Value::Array(blocks)) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter(|block| block.get("type").and_then(|value| value.as_str()) == Some("text"))
                .filter_map(|block| block.get("text").and_then(|value| value.as_str()))
                .collect();

            if texts.is_empty() {
                json!({ "content": Value::Array(blocks.clone()) })
            } else {
                json!({ "content": texts.join("\n") })
            }
        }
        Some(value) => json!({ "content": value.clone() }),
        None => json!({ "content": "" }),
    }
}

/// The parts of a recorded turn, ready to replay. Synthesized ids are
/// stripped: the store keeps the Anthropic-facing id so a tool_result can
/// find the tool's name, but it must not reach Gemini as `functionCall.id`.
fn shadow_parts(content: &Value) -> Option<Vec<Value>> {
    let mut parts = content
        .get("parts")
        .and_then(|value| value.as_array())
        .cloned()
        .or_else(|| content.as_array().cloned())?;
    for part in &mut parts {
        let Some(function_call) = part.get_mut("functionCall").and_then(|v| v.as_object_mut())
        else {
            continue;
        };
        let drop_id = function_call
            .get("id")
            .and_then(|v| v.as_str())
            .map(|id| id.is_empty() || is_synthesized_tool_call_id(id))
            .unwrap_or(true);
        if drop_id {
            function_call.remove("id");
        }
    }
    Some(parts)
}

fn merge_tool_names_from_shadow(
    turn: &GeminiAssistantTurn,
    tool_name_by_id: &mut HashMap<String, String>,
) {
    for tool_call in &turn.tool_calls {
        if let Some(id) = &tool_call.id {
            tool_name_by_id.insert(id.clone(), tool_call.name.clone());
        }
    }
    if let Some(parts) = shadow_parts(&turn.assistant_content) {
        merge_tool_names_from_parts(&parts, tool_name_by_id);
    }
}

fn build_tool_name_map_from_shadow_turns(
    shadow_turns: &[GeminiAssistantTurn],
) -> HashMap<String, String> {
    let mut tool_name_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_tool_names_from_shadow(turn, &mut tool_name_by_id);
    }
    tool_name_by_id
}

fn build_thought_signature_map_from_shadow_turns(
    shadow_turns: &[GeminiAssistantTurn],
) -> HashMap<String, String> {
    let mut thought_signature_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_thought_signatures_from_shadow(turn, &mut thought_signature_by_id);
    }
    thought_signature_by_id
}

fn merge_thought_signatures_from_shadow(
    turn: &GeminiAssistantTurn,
    thought_signature_by_id: &mut HashMap<String, String>,
) {
    for tool_call in &turn.tool_calls {
        if let (Some(id), Some(sig)) = (&tool_call.id, &tool_call.thought_signature) {
            thought_signature_by_id.insert(id.clone(), sig.clone());
        }
    }
}

fn merge_tool_names_from_parts(parts: &[Value], tool_name_by_id: &mut HashMap<String, String>) {
    for part in parts {
        let Some(function_call) = part.get("functionCall") else {
            continue;
        };
        let Some(id) = function_call.get("id").and_then(|value| value.as_str()) else {
            continue;
        };
        let Some(name) = function_call.get("name").and_then(|value| value.as_str()) else {
            continue;
        };
        if !id.is_empty() && !name.is_empty() {
            tool_name_by_id.insert(id.to_string(), name.to_string());
        }
    }
}

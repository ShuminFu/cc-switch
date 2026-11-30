//! Gemini Native encoding of the typed canonical model (CCS-201).

use super::chat::function_tools;
use super::model::{
    Block, BlockKind, CanonicalRequest, CanonicalResponse, Content, Message, Usage,
};
use super::{push_text_block, CanonicalUsage, StopReason};
use crate::proxy::error::ProxyError;
use crate::proxy::providers::gemini_schema::build_gemini_function_declaration;
use crate::proxy::providers::gemini_shadow::{
    GeminiAssistantTurn, GeminiShadowStore, GeminiToolCallMeta,
};
use crate::proxy::providers::transform_gemini::{
    function_call_meta, is_synthesized_tool_call_id, rectify_tool_call_parts,
    synthesize_tool_call_id, AnthropicToolSchemaHints,
};

/// Shadow store and its provider / session scope.
pub(crate) type ShadowScope<'a> = (
    Option<&'a GeminiShadowStore>,
    Option<&'a str>,
    Option<&'a str>,
);
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Canonical request → Gemini `generateContent` request. With a shadow store
/// (and its provider/session scope), recorded assistant turns are replayed
/// verbatim and their thought signatures re-attached.
pub(crate) fn encode_request(
    r: &CanonicalRequest,
    shadow_store: Option<&GeminiShadowStore>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
) -> Result<Value, ProxyError> {
    let mut result = json!({});
    let shadow_turns = shadow_store
        .zip(provider_id)
        .zip(session_id)
        .and_then(|((store, provider_id), session_id)| store.get_session(provider_id, session_id))
        .map(|snapshot| snapshot.turns)
        .unwrap_or_default();

    let messages = r.messages.as_deref();
    if let Some(system) = build_system_instruction(r.system.as_ref(), messages)? {
        result["systemInstruction"] = system;
    }
    if let Some(messages) = messages {
        result["contents"] = json!(convert_messages_to_contents(messages, &shadow_turns)?);
    }

    let mut config = json!({});
    let fields = [
        ("max_tokens", "maxOutputTokens"),
        ("temperature", "temperature"),
        ("top_p", "topP"),
        ("stop_sequences", "stopSequences"),
    ];
    for (from, to) in fields {
        if let Some(value) = r.field(from) {
            config[to] = value;
        }
    }
    if config.as_object().is_some_and(|c| !c.is_empty()) {
        result["generationConfig"] = config;
    }

    let function_declarations: Vec<Value> = function_tools(r)
        .map(|tool| {
            build_gemini_function_declaration(
                tool.name.as_deref().unwrap_or(""),
                tool.description.as_deref(),
                tool.schema(),
            )
        })
        .collect();
    if !function_declarations.is_empty() {
        result["tools"] = json!([{ "functionDeclarations": function_declarations }]);
    }

    let tool_choice = r.tool_choice.as_ref().map(|c| c.choice.to_gemini());
    if let Some(tool_config) = tool_choice.transpose()?.flatten() {
        result["toolConfig"] = tool_config;
    }

    Ok(result)
}

fn build_system_instruction(
    system: Option<&Content>,
    messages: Option<&[Message]>,
) -> Result<Option<Value>, ProxyError> {
    let mut texts = Vec::new();
    if let Some(system) = system {
        collect_system_texts(system, &mut texts)?;
    }
    for message in messages.unwrap_or_default() {
        if message.role.as_deref() != Some("system") {
            continue;
        }
        if let Some(content) = &message.content {
            collect_system_texts(content, &mut texts)?;
        }
    }
    if texts.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({
        "parts": [{ "text": texts.join("\n\n") }]
    })))
}

fn collect_system_texts(content: &Content, texts: &mut Vec<String>) -> Result<(), ProxyError> {
    match content {
        Content::Text(text) if !text.is_empty() => texts.push(text.clone()),
        Content::Text(_) => {}
        Content::Blocks(blocks) => texts.extend(
            blocks
                .iter()
                .filter_map(Block::text_field)
                .filter(|text| !text.is_empty())
                .map(ToString::to_string),
        ),
        Content::Other(_) => {
            return Err(ProxyError::TransformError(
                "Anthropic system must be a string or an array".to_string(),
            ))
        }
    }
    Ok(())
}

fn is_assistant(message: &Message) -> bool {
    message.role.as_deref() == Some("assistant")
}

fn convert_messages_to_contents(
    messages: &[Message],
    shadow_turns: &[GeminiAssistantTurn],
) -> Result<Vec<Value>, ProxyError> {
    let mut contents = Vec::new();
    let mut used_shadow_indices = HashSet::new();
    let total_assistant_messages = messages.iter().filter(|m| is_assistant(m)).count();
    let effective_shadow_turns = if shadow_turns.len() > total_assistant_messages {
        &shadow_turns[shadow_turns.len() - total_assistant_messages..]
    } else {
        shadow_turns
    };

    // Tool names and thought signatures from the shadow store resolve
    // tool_result → functionResponse names and are re-attached when replaying
    // tool_use → functionCall.
    let mut tool_name_by_id = HashMap::new();
    let mut thought_signature_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_tool_names_from_shadow(turn, &mut tool_name_by_id);
        merge_thought_signatures_from_shadow(turn, &mut thought_signature_by_id);
    }

    // Seed tool_name_by_id with every tool_use id of the request history, so
    // tool_result blocks resolve their function name even when the shadow
    // store has aged out the turn (long conversations, restarts, churn).
    for message in messages.iter().filter(|m| is_assistant(m)) {
        for (id, name) in tool_uses(message) {
            if !id.is_empty() && !name.is_empty() {
                tool_name_by_id
                    .entry(id.to_string())
                    .or_insert_with(|| name.to_string());
            }
        }
    }

    let shadow_start_index = total_assistant_messages.saturating_sub(effective_shadow_turns.len());
    let mut assistant_seen_index = 0usize;

    for message in messages {
        let role = message.role();
        if role == "system" {
            continue;
        }
        let gemini_role = if role == "assistant" { "model" } else { "user" };

        let mut replayed_parts = None;
        if role == "assistant" {
            let positional_shadow_index = assistant_seen_index
                .checked_sub(shadow_start_index)
                .filter(|index| *index < effective_shadow_turns.len())
                .filter(|index| !used_shadow_indices.contains(index));
            let tool_use_match_index =
                find_matching_shadow_turn_for_assistant_message(message, effective_shadow_turns)
                    .filter(|index| !used_shadow_indices.contains(index));
            assistant_seen_index += 1;
            if let Some(index) = tool_use_match_index.or(positional_shadow_index) {
                used_shadow_indices.insert(index);
                let shadow_turn = &effective_shadow_turns[index];
                merge_tool_names_from_shadow(shadow_turn, &mut tool_name_by_id);
                merge_thought_signatures_from_shadow(shadow_turn, &mut thought_signature_by_id);
                replayed_parts = shadow_parts(&shadow_turn.assistant_content);
            }
        }
        let parts = match replayed_parts {
            Some(parts) => parts,
            None => convert_message_content_to_parts(
                message.content.as_ref(),
                role,
                &mut tool_name_by_id,
                &thought_signature_by_id,
            )?,
        };

        if role == "assistant" {
            merge_tool_names_from_parts(&parts, &mut tool_name_by_id);
        }

        contents.push(json!({
            "role": gemini_role,
            "parts": parts
        }));
    }

    Ok(contents)
}

fn find_matching_shadow_turn_for_assistant_message(
    message: &Message,
    shadow_turns: &[GeminiAssistantTurn],
) -> Option<usize> {
    let (tool_use_ids, tool_use_names) = extract_assistant_tool_use_keys(message);
    if tool_use_ids.is_empty() && tool_use_names.is_empty() {
        return None;
    }

    // Prefer an exact tool-call id match. With identical tool suffixes across
    // servers (`server_a:search` / `server_b:search`) the normalized-name
    // clause below could match an earlier turn whose id is wrong for this
    // message and mis-route replay state; names are only the fallback.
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

    shadow_turns.iter().enumerate().find_map(|(index, turn)| {
        turn.tool_calls
            .iter()
            .any(|tool_call| {
                tool_use_names.contains(tool_call.name.as_str())
                    || tool_use_names.contains(normalize_tool_name(&tool_call.name))
            })
            .then_some(index)
    })
}

/// `(id, name)` of every `tool_use` block of a message.
fn tool_uses(message: &Message) -> impl Iterator<Item = (&str, &str)> {
    message
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::ToolUse { id, name, .. } => {
                Some((id.as_deref().unwrap_or(""), name.as_deref().unwrap_or("")))
            }
            _ => None,
        })
}

fn extract_assistant_tool_use_keys(message: &Message) -> (HashSet<String>, HashSet<String>) {
    let mut tool_use_ids = HashSet::new();
    let mut tool_use_names = HashSet::new();
    for (id, name) in tool_uses(message) {
        if !id.is_empty() {
            tool_use_ids.insert(id.to_string());
        }
        if !name.is_empty() {
            tool_use_names.insert(name.to_string());
            tool_use_names.insert(normalize_tool_name(name).to_string());
        }
    }
    (tool_use_ids, tool_use_names)
}

fn normalize_tool_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn convert_message_content_to_parts(
    content: Option<&Content>,
    role: &str,
    tool_name_by_id: &mut HashMap<String, String>,
    thought_signature_by_id: &HashMap<String, String>,
) -> Result<Vec<Value>, ProxyError> {
    let blocks = match content {
        None => return Ok(Vec::new()),
        Some(Content::Text(text)) => return Ok(vec![json!({ "text": text })]),
        Some(Content::Other(_)) => {
            return Err(ProxyError::TransformError(
                "Anthropic message content must be a string or array".to_string(),
            ))
        }
        Some(Content::Blocks(blocks)) => blocks,
    };

    let mut parts = Vec::new();
    for block in blocks {
        match &block.kind {
            BlockKind::Text { text: Some(text) } => parts.push(json!({ "text": text })),
            BlockKind::Image { source } | BlockKind::Document { source, .. } => {
                let kind = block.type_name().unwrap_or_default();
                let source = source.as_ref().ok_or_else(|| {
                    ProxyError::TransformError(format!("Gemini {kind} block missing source"))
                })?;
                let source_type = source.kind.as_deref().unwrap_or("");
                if source_type != "base64" {
                    return Err(ProxyError::TransformError(format!(
                        "Gemini Native only supports base64 {kind} sources, got `{source_type}`"
                    )));
                }
                let default_mime = if kind == "image" {
                    "image/png"
                } else {
                    "application/pdf"
                };
                parts.push(json!({
                    "inlineData": {
                        "mimeType": source.media_type.as_deref().unwrap_or(default_mime),
                        "data": source.data.as_deref().unwrap_or("")
                    }
                }));
            }
            BlockKind::ToolUse { id, name, input } => {
                if role != "assistant" {
                    return Err(ProxyError::TransformError(
                        "tool_use blocks are only valid in assistant messages".to_string(),
                    ));
                }
                let id = id.as_deref().unwrap_or("");
                let name = name.as_deref().unwrap_or("");
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id.insert(id.to_string(), name.to_string());
                }

                // A synthesized id is an internal proxy identifier: never
                // forward it. Gemini disambiguates a missing id by call order,
                // matching its own earlier response shape.
                let mut function_call = json!({
                    "name": name,
                    "args": input.clone().unwrap_or_else(|| json!({}))
                });
                if !id.is_empty() && !is_synthesized_tool_call_id(id) {
                    function_call["id"] = json!(id);
                }

                // Re-attach the thought_signature Gemini associated with this
                // functionCall: the Anthropic format drops it, but Gemini
                // requires it on every functionCall of a multi-turn tool-use
                // exchange ("missing a `thought_signature`").
                if let Some(sig) = thought_signature_by_id.get(id) {
                    function_call["thoughtSignature"] = json!(sig);
                }

                parts.push(json!({ "functionCall": function_call }));
            }
            BlockKind::ToolResult {
                tool_use_id,
                content,
                ..
            } => {
                let tool_use_id = tool_use_id.as_deref().unwrap_or("");
                let name = tool_name_by_id
                    .get(tool_use_id)
                    .cloned()
                    .or_else(|| {
                        // Last resort: a tool_use with this id elsewhere in the
                        // same content (non-standard clients, re-ordered history).
                        blocks.iter().find_map(|b| match &b.kind {
                            BlockKind::ToolUse {
                                id: Some(id),
                                name: Some(name),
                                ..
                            } if id == tool_use_id => Some(name.clone()),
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
                    "response": normalize_tool_result_response(content.as_ref())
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

fn normalize_tool_result_response(content: Option<&Content>) -> Value {
    match content {
        Some(Content::Text(text)) => json!({ "content": text }),
        Some(content @ Content::Blocks(blocks)) => {
            let texts: Vec<&str> = blocks
                .iter()
                .filter_map(|block| match &block.kind {
                    BlockKind::Text { text } => text.as_deref(),
                    _ => None,
                })
                .collect();
            if texts.is_empty() {
                json!({ "content": content.to_anthropic() })
            } else {
                json!({ "content": texts.join("\n") })
            }
        }
        Some(Content::Other(value)) => json!({ "content": value }),
        None => json!({ "content": "" }),
    }
}

/// A recorded assistant turn's Gemini parts, with empty or synthesized
/// `functionCall.id`s stripped (the shadow keeps the Anthropic-facing id so a
/// tool_result can find its tool name, but it must not leak upstream).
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
        let id = function_call.get("id").and_then(Value::as_str);
        let name = function_call.get("name").and_then(Value::as_str);
        if let (Some(id), Some(name)) = (id, name) {
            if !id.is_empty() && !name.is_empty() {
                tool_name_by_id.insert(id.to_string(), name.to_string());
            }
        }
    }
}

/// Gemini `GenerateContentResponse` → canonical response. With a shadow
/// store scope, the assistant turn (rectified parts, tool-call metadata) is
/// recorded for replay on the next request.
pub(crate) fn decode_response(
    body: &Value,
    (shadow_store, provider_id, session_id): ShadowScope,
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> Result<CanonicalResponse, ProxyError> {
    let response_id = body.get("responseId").and_then(Value::as_str).unwrap_or("");
    let model = body
        .get("modelVersion")
        .and_then(Value::as_str)
        .unwrap_or("");
    let usage = body.get("usageMetadata").map(CanonicalUsage::from_gemini);
    let usage = Usage::from(usage.unwrap_or_default());
    if let Some(block_reason) = body
        .get("promptFeedback")
        .and_then(|value| value.get("blockReason"))
        .and_then(|value| value.as_str())
    {
        let text = format!("Request blocked by Gemini safety filters: {block_reason}");
        let content = vec![Block::text(text)];
        let refusal = Some(StopReason::Refusal.as_anthropic());
        return Ok(CanonicalResponse::message(
            response_id,
            model,
            content,
            refusal,
            usage,
        ));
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

    let mut rectified_parts = parts.clone();
    rectify_tool_call_parts(&mut rectified_parts, tool_schema_hints);

    // Pre-pass: for every `functionCall` that lacks an id (or carries an
    // empty-string id), synthesize one and write it back into
    // `rectified_parts`. Three independent readers — the
    // Anthropic-visible `content[tool_use]` block below, the shadow
    // store's `assistant_content` (cloned from `rectified_parts` further
    // down), and `extract_tool_call_meta(&rectified_parts)` that populates
    // `shadow_turn.tool_calls` — must all see the same id. Otherwise the
    // client would receive id A while the shadow stored id B, and the
    // next round's `tool_result(tool_use_id=A)` would fail to resolve
    // through `tool_name_by_id` (which is built from the shadow), raising
    // `Unable to resolve Gemini functionResponse.name`. Streaming path
    // already has this single-source-of-truth property via
    // `tool_call_snapshots`.
    for part in rectified_parts.iter_mut() {
        let Some(function_call) = part.get_mut("functionCall").and_then(|v| v.as_object_mut())
        else {
            continue;
        };
        let has_id = function_call
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if !has_id {
            function_call.insert("id".to_string(), json!(synthesize_tool_call_id()));
        }
    }

    let mut content = Vec::new();
    let mut has_tool_use = false;

    for part in &rectified_parts {
        if part.get("thought").and_then(|value| value.as_bool()) == Some(true) {
            continue;
        }

        if let Some(text) = part.get("text").and_then(|value| value.as_str()) {
            push_text_block(&mut content, Some(text));
            continue;
        }

        if let Some(function_call) = part.get("functionCall") {
            has_tool_use = true;
            let id = function_call
                .get("id")
                .and_then(|value| value.as_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(synthesize_tool_call_id);
            content.push(Block::tool_use(
                id,
                function_call
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or(""),
                function_call
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            ));
        }
    }

    let finish_reason = candidate.get("finishReason").and_then(Value::as_str);
    let stop_reason = StopReason::from_gemini_finish(finish_reason, has_tool_use, false);
    let stop_reason = Some(stop_reason.as_anthropic());

    let anthropic_response =
        CanonicalResponse::message(response_id, model, content, stop_reason, usage);

    if let (Some(store), Some(provider_id), Some(session_id), Some(content)) = (
        shadow_store,
        provider_id,
        session_id,
        candidate.get("content"),
    ) {
        let mut shadow_content = content.clone();
        if let Some(parts_value) = shadow_content.get_mut("parts") {
            *parts_value = json!(rectified_parts.clone());
        }
        store.record_assistant_turn(
            provider_id,
            session_id,
            shadow_content,
            extract_tool_call_meta(&rectified_parts),
        );
    }

    Ok(anthropic_response)
}

fn extract_tool_call_meta(parts: &[Value]) -> Vec<GeminiToolCallMeta> {
    // Ensure every surfaced tool call carries a distinguishing id: Gemini 2.x
    // may omit `id` on parallel calls, and downstream merge/replay logic must
    // not collapse distinct calls onto a single empty-string key.
    parts
        .iter()
        .filter_map(function_call_meta)
        .map(|mut meta| {
            meta.id.get_or_insert_with(synthesize_tool_call_id);
            meta
        })
        .collect()
}

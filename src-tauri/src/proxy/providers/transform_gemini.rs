//! Gemini Native format conversion module.
//!
//! Converts Anthropic Messages requests to Gemini `generateContent` requests,
//! and Gemini `GenerateContentResponse` payloads back to Anthropic Messages
//! responses for Claude-compatible clients.

use super::gemini_schema::build_gemini_function_declaration;
use super::gemini_shadow::{GeminiAssistantTurn, GeminiShadowStore, GeminiToolCallMeta};
use crate::proxy::error::ProxyError;
use crate::proxy::tool_media::{
    strip_and_clamp_media_from_tool_value, ToolMediaScope, TOOL_RESULT_MEDIA_ATTACHED_MARKER,
};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnthropicToolSchemaHint {
    expected_keys: Vec<String>,
    required_keys: Vec<String>,
}

pub type AnthropicToolSchemaHints = HashMap<String, AnthropicToolSchemaHint>;

/// Prefix used for Anthropic-visible tool call ids that we synthesize when
/// Gemini's `functionCall` omits the `id` field (Gemini 2.x parallel calls
/// often do). The prefix is how downstream request-path code recognizes that
/// the id is not a real Gemini id and must be stripped before forwarding back
/// to Gemini as `functionResponse.id`.
pub(crate) const SYNTHESIZED_ID_PREFIX: &str = "gemini_synth_";

/// Generate a unique tool-call id that is safe to expose to Anthropic clients
/// but must not be sent upstream to Gemini. Uses UUID v4 simple encoding
/// (32 lowercase hex chars) so that any number of parallel calls in the same
/// response remain distinguishable.
pub(crate) fn synthesize_tool_call_id() -> String {
    format!("{SYNTHESIZED_ID_PREFIX}{}", uuid::Uuid::new_v4().simple())
}

/// Returns true if `id` was produced by [`synthesize_tool_call_id`] and
/// therefore must be stripped when building Gemini request bodies.
pub(crate) fn is_synthesized_tool_call_id(id: &str) -> bool {
    id.starts_with(SYNTHESIZED_ID_PREFIX)
}

/// Anthropic 请求 → Gemini 原生请求。
///
/// 转换工具库 API：当前无生产调用方（连通性检查不再发真实请求，曾是其唯一 crate 内
/// 消费者），但保留其转换逻辑与下方测试套件，供代理转换路径复用 / 未来接线。
#[allow(dead_code)]
pub fn anthropic_to_gemini(body: Value) -> Result<Value, ProxyError> {
    anthropic_to_gemini_with_shadow(body, None, None, None)
}

pub fn anthropic_to_gemini_with_shadow(
    body: Value,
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
    let supports_multimodal_function_response = body
        .get("model")
        .and_then(Value::as_str)
        .is_some_and(is_gemini_3_series);

    let messages = body.get("messages").and_then(|value| value.as_array());

    let system_instruction = build_system_instruction(
        body.get("system"),
        messages.map(|messages| messages.as_slice()),
    )?;
    if let Some(system) = system_instruction {
        result["systemInstruction"] = system;
    }

    if let Some(messages) = messages {
        result["contents"] = json!(convert_messages_to_contents(
            messages,
            &shadow_turns,
            supports_multimodal_function_response,
        )?);
    }

    if let Some(generation_config) = build_generation_config(&body) {
        result["generationConfig"] = generation_config;
    }

    if let Some(tools) = body.get("tools").and_then(|value| value.as_array()) {
        let function_declarations: Vec<Value> = tools
            .iter()
            .filter(|tool| tool.get("type").and_then(|value| value.as_str()) != Some("BatchTool"))
            .map(|tool| {
                build_gemini_function_declaration(
                    tool.get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or(""),
                    tool.get("description").and_then(|value| value.as_str()),
                    tool.get("input_schema")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                )
            })
            .collect();

        if !function_declarations.is_empty() {
            result["tools"] = json!([{ "functionDeclarations": function_declarations }]);
        }
    }

    if let Some(tool_config) = map_tool_choice(body.get("tool_choice"))? {
        result["toolConfig"] = tool_config;
    }

    Ok(result)
}

/// Convenience wrapper over [`gemini_to_anthropic_with_shadow_and_hints`]
/// with no shadow store or schema hints. Used by the shared
/// `ProviderAdapter::transform_response` path and by tests.
#[allow(dead_code)] // kept as public API for non-streaming transform paths
pub fn gemini_to_anthropic(body: Value) -> Result<Value, ProxyError> {
    gemini_to_anthropic_with_shadow(body, None, None, None)
}

/// Convenience wrapper for callers that have a shadow store but no tool
/// schema hints. Production call sites funnel through
/// [`gemini_to_anthropic_with_shadow_and_hints`] directly; this helper exists
/// for test ergonomics and future external callers.
#[allow(dead_code)] // kept as public API for shadow-only transform paths
pub fn gemini_to_anthropic_with_shadow(
    body: Value,
    shadow_store: Option<&GeminiShadowStore>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
) -> Result<Value, ProxyError> {
    gemini_to_anthropic_with_shadow_and_hints(body, shadow_store, provider_id, session_id, None)
}

pub fn gemini_to_anthropic_with_shadow_and_hints(
    body: Value,
    shadow_store: Option<&GeminiShadowStore>,
    provider_id: Option<&str>,
    session_id: Option<&str>,
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> Result<Value, ProxyError> {
    if body.pointer("/promptFeedback/blockReason").is_some() {
        return super::ir::anthropic::encode_response(&super::ir::gemini::decode_response(
            &body, None,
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
        let needs_synth = function_call
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.is_empty())
            .unwrap_or(true);
        if needs_synth {
            function_call.insert("id".to_string(), json!(synthesize_tool_call_id()));
        }
    }

    // PROV-19: candidate parts → IR → Anthropic message.
    let anthropic_response = super::ir::anthropic::encode_response(
        &super::ir::gemini::decode_response(&body, Some(&rectified_parts)),
    )?;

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

pub fn extract_gemini_model(body: &Value) -> Option<&str> {
    body.get("model").and_then(|value| value.as_str())
}

fn build_system_instruction(
    system: Option<&Value>,
    messages: Option<&[Value]>,
) -> Result<Option<Value>, ProxyError> {
    let mut texts = Vec::new();

    if let Some(system) = system {
        collect_system_texts(system, &mut texts)?;
    }

    if let Some(messages) = messages {
        for message in messages {
            if message.get("role").and_then(|value| value.as_str()) != Some("system") {
                continue;
            }
            if let Some(content) = message.get("content") {
                collect_system_texts(content, &mut texts)?;
            }
        }
    }

    if texts.is_empty() {
        return Ok(None);
    }

    Ok(Some(json!({
        "parts": [{ "text": texts.join("\n\n") }]
    })))
}

fn collect_system_texts(value: &Value, texts: &mut Vec<String>) -> Result<(), ProxyError> {
    if let Some(text) = value.as_str() {
        if !text.is_empty() {
            texts.push(text.to_string());
        }
        return Ok(());
    }

    let Some(blocks) = value.as_array() else {
        return Err(ProxyError::TransformError(
            "Anthropic system must be a string or an array".to_string(),
        ));
    };

    texts.extend(
        blocks
            .iter()
            .filter_map(|block| block.get("text").and_then(|value| value.as_str()))
            .filter(|text| !text.is_empty())
            .map(ToString::to_string),
    );

    Ok(())
}

/// Map Anthropic `thinking` / `output_config.effort` onto Gemini
/// `generationConfig.thinkingConfig` (PROV-06).
///
/// - `enabled` + `budget_tokens` → `thinkingBudget` (Gemini 2.5) or
///   `thinkingLevel` (Gemini 3), always with `includeThoughts: true` so the
///   reasoning can be surfaced as Anthropic `thinking` blocks.
/// - `adaptive` → dynamic budget (`-1`) / level from `output_config.effort`.
/// - `disabled` → `thinkingBudget: 0` only for models that can turn thinking
///   off (2.5 Flash family); Pro / Gemini 3 cannot, so nothing is sent.
fn build_thinking_config(body: &Value) -> Option<Value> {
    let model = body
        .get("model")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_gemini_3 = model.contains("gemini-3");
    let thinking = body.get("thinking");
    let thinking_type = thinking
        .and_then(|value| value.get("type"))
        .and_then(|value| value.as_str());
    let effort = body
        .pointer("/output_config/effort")
        .and_then(|value| value.as_str());

    if thinking_type == Some("disabled") {
        let can_disable = !is_gemini_3 && model.contains("flash");
        return can_disable.then(|| json!({ "thinkingBudget": 0 }));
    }
    if !matches!(thinking_type, Some("enabled") | Some("adaptive")) && effort.is_none() {
        return None;
    }

    let budget = thinking
        .and_then(|value| value.get("budget_tokens"))
        .and_then(|value| value.as_i64());

    if is_gemini_3 {
        let level = match effort {
            Some("low") => "low",
            Some(_) => "high",
            None => match budget {
                Some(b) if b < 4_000 => "low",
                _ => "high",
            },
        };
        return Some(json!({ "thinkingLevel": level, "includeThoughts": true }));
    }

    let budget = match (thinking_type, budget) {
        (Some("enabled"), Some(b)) => b,
        _ => -1,
    };
    Some(json!({ "thinkingBudget": budget, "includeThoughts": true }))
}

fn build_generation_config(body: &Value) -> Option<Value> {
    let mut config = Map::new();

    if let Some(value) = body.get("max_tokens") {
        config.insert("maxOutputTokens".to_string(), value.clone());
    }
    if let Some(value) = body.get("temperature") {
        config.insert("temperature".to_string(), value.clone());
    }
    if let Some(value) = body.get("top_p") {
        config.insert("topP".to_string(), value.clone());
    }
    if let Some(value) = body.get("stop_sequences") {
        config.insert("stopSequences".to_string(), value.clone());
    }
    if let Some(value) = body.get("top_k") {
        config.insert("topK".to_string(), value.clone());
    }
    if let Some(thinking_config) = build_thinking_config(body) {
        config.insert("thinkingConfig".to_string(), thinking_config);
    }

    if config.is_empty() {
        None
    } else {
        Some(Value::Object(config))
    }
}

fn convert_messages_to_contents(
    messages: &[Value],
    shadow_turns: &[std::sync::Arc<GeminiAssistantTurn>],
    supports_multimodal_function_response: bool,
) -> Result<Vec<Value>, ProxyError> {
    let mut contents = Vec::new();
    let mut used_text_turns = HashSet::new();

    // CCS-058: the shadow store only supplies replay metadata keyed by
    // tool-call id (function names and thoughtSignatures), taken from the
    // whole session snapshot. Assistant content always comes from the
    // client's own message: substituting a recorded turn by position or by
    // tool name replayed the wrong turn after a rewind/edit or when a
    // subagent's turns were interleaved in the same session.
    let mut tool_name_by_id = build_tool_name_map_from_shadow_turns(shadow_turns);
    let mut thought_signature_by_id = build_thought_signature_map_from_shadow_turns(shadow_turns);

    // Pre-scan all assistant messages in the request body to seed
    // tool_name_by_id with every tool_use id mentioned in the conversation
    // history.  This ensures tool_result blocks can always resolve their
    // function name even when the shadow store has aged out the relevant
    // turn (e.g. long conversations, session restarts, or concurrent
    // session churn).
    for message in messages {
        if message.get("role").and_then(|v| v.as_str()) != Some("assistant") {
            continue;
        }
        if let Some(blocks) = message.get("content").and_then(|c| c.as_array()) {
            for block in blocks {
                if block.get("type").and_then(|v| v.as_str()) != Some("tool_use") {
                    continue;
                }
                let id = block.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id
                        .entry(id.to_string())
                        .or_insert_with(|| name.to_string());
                }
            }
            // PROV-11: restore thoughtSignatures carried in the stateless
            // envelope; the shadow store (when it still has the turn) wins.
            merge_thought_signatures_from_envelope(blocks, &mut thought_signature_by_id);
        }
    }

    for message in messages {
        let role = message
            .get("role")
            .and_then(|value| value.as_str())
            .unwrap_or("user");
        if role == "system" {
            continue;
        }

        let gemini_role = if role == "assistant" { "model" } else { "user" };

        let mut parts = convert_message_content_to_parts(
            message.get("content"),
            role,
            &mut tool_name_by_id,
            &thought_signature_by_id,
            supports_multimodal_function_response,
        )?;
        if role == "assistant" {
            attach_text_thought_signature(
                message.get("content"),
                &mut parts,
                shadow_turns,
                &mut used_text_turns,
            );
        }

        contents.push(json!({
            "role": gemini_role,
            "parts": parts
        }));
    }

    Ok(contents)
}

/// Text-only assistant message: re-attach the text `thoughtSignature` of the
/// recorded turn whose visible text is exactly the client's text (newest
/// unused turn first). The client's parts are kept as they are; a turn whose
/// text differs (a rewound/edited branch, an interleaved side call) is never
/// used (CCS-058).
fn attach_text_thought_signature(
    content: Option<&Value>,
    parts: &mut [Value],
    shadow_turns: &[std::sync::Arc<GeminiAssistantTurn>],
    used_turns: &mut HashSet<usize>,
) {
    let has_tool_use = content.and_then(Value::as_array).is_some_and(|blocks| {
        blocks
            .iter()
            .any(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
    });
    if has_tool_use {
        return;
    }
    let client_text: String = parts
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect();
    if client_text.is_empty() {
        return;
    }

    for (index, turn) in shadow_turns.iter().enumerate().rev() {
        if used_turns.contains(&index) || !turn.tool_calls.is_empty() {
            continue;
        }
        let Some(turn_parts) = shadow_parts(&turn.assistant_content) else {
            continue;
        };
        if turn_parts
            .iter()
            .any(|part| part.get("functionCall").is_some())
        {
            continue;
        }
        let turn_text: String = turn_parts
            .iter()
            .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect();
        if turn_text != client_text {
            continue;
        }
        used_turns.insert(index);
        let signature = turn_parts
            .iter()
            .rev()
            .find_map(|part| part.get("thoughtSignature").and_then(Value::as_str));
        if let (Some(signature), Some(last_text)) = (
            signature,
            parts
                .iter_mut()
                .rev()
                .find(|part| part.get("text").is_some()),
        ) {
            last_text["thoughtSignature"] = json!(signature);
        }
        return;
    }
}

/// Decode `ccswitch-gemini-thought-v1` envelopes in an assistant message and map
/// each signature onto the `tool_use` id at its recorded ordinal (names must
/// match, so a reordered or edited message cannot misroute a signature).
fn merge_thought_signatures_from_envelope(
    blocks: &[Value],
    thought_signature_by_id: &mut HashMap<String, String>,
) {
    let tool_uses: Vec<(&str, &str)> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .map(|b| {
            (
                b.get("id").and_then(Value::as_str).unwrap_or(""),
                b.get("name").and_then(Value::as_str).unwrap_or(""),
            )
        })
        .collect();
    for block in blocks {
        let data = match block.get("type").and_then(Value::as_str) {
            Some("redacted_thinking") => block.get("data"),
            Some("thinking") => block.get("signature"),
            _ => None,
        };
        let Some(signatures) = data
            .and_then(Value::as_str)
            .and_then(super::ir::gemini::decode_thought_envelope)
        else {
            continue;
        };
        for signature in signatures {
            if let Some((id, name)) = tool_uses.get(signature.ordinal) {
                if !id.is_empty() && *name == signature.name {
                    thought_signature_by_id
                        .entry((*id).to_string())
                        .or_insert(signature.signature);
                }
            }
        }
    }
}

fn convert_message_content_to_parts(
    content: Option<&Value>,
    role: &str,
    tool_name_by_id: &mut std::collections::HashMap<String, String>,
    thought_signature_by_id: &std::collections::HashMap<String, String>,
    supports_multimodal_function_response: bool,
) -> Result<Vec<Value>, ProxyError> {
    let Some(content) = content else {
        return Ok(Vec::new());
    };

    if let Some(text) = content.as_str() {
        return Ok(vec![json!({ "text": text })]);
    }

    let Some(blocks) = content.as_array() else {
        return Err(ProxyError::TransformError(
            "Anthropic message content must be a string or array".to_string(),
        ));
    };

    let mut parts = Vec::new();

    for block in blocks {
        let block_type = block
            .get("type")
            .and_then(|value| value.as_str())
            .unwrap_or("");

        match block_type {
            "text" => {
                if let Some(text) = block.get("text").and_then(|value| value.as_str()) {
                    parts.push(json!({ "text": text }));
                }
            }
            "image" => {
                let source = block.get("source").ok_or_else(|| {
                    ProxyError::TransformError("Gemini image block missing source".to_string())
                })?;

                let source_type = source
                    .get("type")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");

                if source_type != "base64" {
                    return Err(ProxyError::TransformError(format!(
                        "Gemini Native only supports base64 image sources, got `{source_type}`"
                    )));
                }

                parts.push(json!({
                    "inlineData": {
                        "mimeType": source.get("media_type").and_then(|value| value.as_str()).unwrap_or("image/png"),
                        "data": source.get("data").and_then(|value| value.as_str()).unwrap_or("")
                    }
                }));
            }
            "document" => {
                let source = block.get("source").ok_or_else(|| {
                    ProxyError::TransformError("Gemini document block missing source".to_string())
                })?;

                let source_type = source
                    .get("type")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");

                if source_type != "base64" {
                    return Err(ProxyError::TransformError(format!(
                        "Gemini Native only supports base64 document sources, got `{source_type}`"
                    )));
                }

                parts.push(json!({
                    "inlineData": {
                        "mimeType": source.get("media_type").and_then(|value| value.as_str()).unwrap_or("application/pdf"),
                        "data": source.get("data").and_then(|value| value.as_str()).unwrap_or("")
                    }
                }));
            }
            "tool_use" => {
                if role != "assistant" {
                    return Err(ProxyError::TransformError(
                        "tool_use blocks are only valid in assistant messages".to_string(),
                    ));
                }

                let id = block
                    .get("id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let name = block
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                if !id.is_empty() && !name.is_empty() {
                    tool_name_by_id.insert(id.to_string(), name.to_string());
                }

                // A synthesized id is an internal proxy identifier — never
                // forward it to Gemini. Gemini will disambiguate the missing
                // id by call order, matching its own earlier response shape.
                let mut function_call = json!({
                    "name": name,
                    "args": block.get("input").cloned().unwrap_or_else(|| json!({}))
                });
                if !id.is_empty() && !is_synthesized_tool_call_id(id) {
                    function_call["id"] = json!(id);
                }

                // Re-attach the thought_signature that Gemini originally
                // associated with this functionCall.  The Anthropic format
                // strips it from the tool_use block, but Gemini requires it
                // on every functionCall in a multi-turn tool-use exchange.
                // Without replaying the stored signature the upstream may
                // reject with "missing a `thought_signature`".
                // `thoughtSignature` is a Part-level field, a sibling of
                // `functionCall` (matching the shadow-replay shape).
                let mut part = json!({ "functionCall": function_call });
                if let Some(sig) = thought_signature_by_id.get(id) {
                    part["thoughtSignature"] = json!(sig);
                }
                parts.push(part);
            }
            "tool_result" => {
                let tool_use_id = block
                    .get("tool_use_id")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let name = tool_name_by_id
                    .get(tool_use_id)
                    .cloned()
                    .or_else(|| {
                        // Last-resort fallback: scan every block in this content
                        // array for a tool_use whose id matches.  This catches
                        // edge cases where the tool_use lives in a different
                        // content block of the same message (non-standard client
                        // behaviour) or in a re-ordered message array.
                        blocks.iter().find_map(|b| {
                            let t = b.get("type").and_then(|v| v.as_str())?;
                            if t != "tool_use" { return None; }
                            let id = b.get("id").and_then(|v| v.as_str())?;
                            if id != tool_use_id { return None; }
                            b.get("name").and_then(|v| v.as_str()).map(|n| n.to_string())
                        })
                    })
                    .ok_or_else(|| {
                        ProxyError::TransformError(format!(
                            "Unable to resolve Gemini functionResponse.name for tool_use_id `{tool_use_id}`"
                        ))
                    })?;

                let (mut response, media_parts) = plan_gemini_tool_result(block.get("content"));

                // See `tool_use` above: synthesized ids must not leak upstream.
                // PROV-15: keep the error signal. Gemini's convention is an
                // `error` key in `functionResponse.response`.
                if block.get("is_error").and_then(|value| value.as_bool()) == Some(true) {
                    if let Some(obj) = response.as_object_mut() {
                        if let Some(content) = obj.remove("content") {
                            obj.insert("error".to_string(), content);
                        }
                    }
                }
                let mut function_response = json!({
                    "name": name,
                    "response": response
                });
                if !tool_use_id.is_empty() && !is_synthesized_tool_call_id(tool_use_id) {
                    function_response["id"] = json!(tool_use_id);
                }

                if supports_multimodal_function_response && !media_parts.is_empty() {
                    function_response["parts"] = Value::Array(media_parts);
                    parts.push(json!({ "functionResponse": function_response }));
                } else {
                    parts.push(json!({ "functionResponse": function_response }));
                    if !media_parts.is_empty() {
                        parts.push(json!({
                            "text": format!(
                                "[cc-switch: media output of tool call {tool_use_id}]"
                            )
                        }));
                        parts.extend(media_parts);
                    }
                }
            }
            "thinking" | "redacted_thinking" => {}
            _ => {}
        }
    }

    Ok(parts)
}

/// Media block inside a `tool_result` → Gemini `inlineData` part (base64
/// only; URL sources become a text reference).
fn tool_result_media_part(block: &Value) -> Option<Result<Value, String>> {
    let block_type = block.get("type").and_then(Value::as_str)?;
    if block_type != "image" && block_type != "document" {
        return None;
    }
    let source = block.get("source")?;
    match source.get("type").and_then(Value::as_str) {
        Some("base64") => {
            let default_mime = if block_type == "image" {
                "image/png"
            } else {
                "application/pdf"
            };
            Some(Ok(json!({
                "inlineData": {
                    "mimeType": source.get("media_type").and_then(Value::as_str).unwrap_or(default_mime),
                    "data": source.get("data").and_then(Value::as_str).unwrap_or("")
                }
            })))
        }
        Some("url") => source
            .get("url")
            .and_then(Value::as_str)
            .map(|url| Err(format!("[{block_type}: {url}]"))),
        _ => None,
    }
}

/// Anthropic `tool_result.content` → (`functionResponse.response`, media parts).
fn normalize_tool_result_response(content: Option<&Value>) -> (Value, Vec<Value>) {
    match content {
        Some(Value::String(text)) => (json!({ "content": text }), Vec::new()),
        Some(Value::Array(blocks)) => {
            let mut texts: Vec<String> = Vec::new();
            let mut media = Vec::new();
            for block in blocks {
                if block.get("type").and_then(Value::as_str) == Some("text") {
                    if let Some(text) = block.get("text").and_then(Value::as_str) {
                        texts.push(text.to_string());
                    }
                    continue;
                }
                match tool_result_media_part(block) {
                    Some(Ok(part)) => media.push(part),
                    Some(Err(reference)) => texts.push(reference),
                    None => {}
                }
            }

            let has_text = blocks
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) == Some("text"));
            if !has_text && media.is_empty() {
                // Nothing to lift (e.g. only remote images): keep the legacy
                // verbatim array, as upstream does.
                (json!({ "content": Value::Array(blocks.clone()) }), media)
            } else if !texts.is_empty() {
                (json!({ "content": texts.join("\n") }), media)
            } else {
                (
                    json!({ "content": "[tool returned media; see the following parts]" }),
                    media,
                )
            }
        }
        Some(value) => (json!({ "content": value.clone() }), Vec::new()),
        None => (json!({ "content": "" }), Vec::new()),
    }
}

/// Anthropic `tool_result.content` → (`functionResponse.response`, media parts).
///
/// Inline images go through the shared tool-media traversal (upstream 878c26f31),
/// which also finds images nested in JSON strings / MCP blocks; what remains is
/// normalized by [`normalize_tool_result_response`], which lifts base64
/// documents (PDFs) into inline parts and turns URL media into text references
/// (PROV-15).
fn plan_gemini_tool_result(content: Option<&Value>) -> (Value, Vec<Value>) {
    let Some(content) = content else {
        return normalize_tool_result_response(None);
    };

    let mut cleaned = content.clone();
    let replacement_block = json!({
        "type":"text",
        "text":TOOL_RESULT_MEDIA_ATTACHED_MARKER
    });
    let mut chat_media_parts = Vec::new();
    let replaced = strip_and_clamp_media_from_tool_value(
        &mut cleaned,
        &mut chat_media_parts,
        ToolMediaScope::InlineImagesOnly,
        &replacement_block,
        TOOL_RESULT_MEDIA_ATTACHED_MARKER,
    );
    if replaced == 0 {
        return normalize_tool_result_response(Some(content));
    }

    let mut gemini_parts: Vec<Value> = chat_media_parts
        .iter()
        .filter_map(gemini_part_from_chat_image)
        .collect();
    let (response, remaining_media) = normalize_tool_result_response(Some(&cleaned));
    gemini_parts.extend(remaining_media);
    (response, gemini_parts)
}

fn is_gemini_3_series(model: &str) -> bool {
    let normalized = model.trim().to_ascii_lowercase();
    normalized.starts_with("gemini-3")
        || normalized
            .rsplit('/')
            .next()
            .is_some_and(|tail| tail.starts_with("gemini-3"))
}

fn gemini_part_from_chat_image(part: &Value) -> Option<Value> {
    let image_url = part
        .pointer("/image_url/url")
        .and_then(Value::as_str)
        .filter(|url| !url.trim().is_empty())?;

    if image_url
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"))
    {
        let rest = &image_url[5..];
        let (meta, data) = rest.split_once(',')?;
        if data.is_empty() || !meta.to_ascii_lowercase().contains(";base64") {
            return None;
        }
        let mime_type = meta.split(';').next().unwrap_or("image/png");
        return Some(json!({
            "inlineData": {
                "mimeType": mime_type,
                "data": data
            }
        }));
    }

    None
}

fn shadow_parts(content: &Value) -> Option<Vec<Value>> {
    let mut parts = content
        .get("parts")
        .and_then(|value| value.as_array())
        .cloned()
        .or_else(|| content.as_array().cloned())?;
    // Strip synthesized ids before these parts are replayed into a Gemini
    // request body. The shadow store records the Anthropic-facing id so that
    // a tool_result round-trip can find the tool's name, but sending the
    // synthetic value as `functionCall.id` upstream would leak an internal
    // identifier.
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

pub fn extract_anthropic_tool_schema_hints(body: &Value) -> AnthropicToolSchemaHints {
    body.get("tools")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|tool| {
            let name = tool.get("name").and_then(|value| value.as_str())?;
            let input_schema = tool
                .get("input_schema")
                .and_then(|value| value.as_object())?;
            let properties = input_schema
                .get("properties")
                .and_then(|value| value.as_object())?;
            if properties.is_empty() {
                return None;
            }

            let expected_keys = properties.keys().cloned().collect::<Vec<_>>();
            let required_keys = input_schema
                .get("required")
                .and_then(|value| value.as_array())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(ToString::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            Some((
                name.to_string(),
                AnthropicToolSchemaHint {
                    expected_keys,
                    required_keys,
                },
            ))
        })
        .collect()
}

pub fn rectify_tool_call_parts(
    parts: &mut [Value],
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) {
    for part in parts {
        let Some(function_call) = part
            .get_mut("functionCall")
            .and_then(|value| value.as_object_mut())
        else {
            continue;
        };
        let Some(name) = function_call
            .get("name")
            .and_then(|value| value.as_str())
            .map(ToString::to_string)
        else {
            continue;
        };
        let Some(args) = function_call.get_mut("args") else {
            continue;
        };

        if rectify_tool_call_args(&name, args, tool_schema_hints) {
            log::info!("[Claude/Gemini] Rectified tool args for `{name}`");
        }
    }
}

pub fn rectify_tool_call_args(
    tool_name: &str,
    args: &mut Value,
    tool_schema_hints: Option<&AnthropicToolSchemaHints>,
) -> bool {
    let Some(tool_schema_hints) = tool_schema_hints else {
        return false;
    };
    let Some(hint) = tool_schema_hints.get(tool_name) else {
        return false;
    };
    let Some(args_object) = args.as_object_mut() else {
        return false;
    };
    if args_object.is_empty() || hint.expected_keys.is_empty() {
        return false;
    }
    let mut changed = false;

    if hint.expected_keys.iter().any(|key| key == "skill") && !args_object.contains_key("skill") {
        if let Some(value) = args_object.remove("name") {
            args_object.insert("skill".to_string(), value);
            changed = true;
        }
    }

    let expects_parameters_key = hint.expected_keys.iter().any(|key| key == "parameters");
    if !expects_parameters_key {
        let extracted_parameters = args_object
            .get("parameters")
            .and_then(|value| value.as_object())
            .map(|parameters_object| {
                hint.expected_keys
                    .iter()
                    .filter_map(|expected_key| {
                        if args_object.contains_key(expected_key) {
                            return None;
                        }
                        let value = parameters_object.get(expected_key)?;
                        let normalized_value = match value {
                            Value::Array(values) if values.len() == 1 => values[0].clone(),
                            _ => value.clone(),
                        };
                        Some((expected_key.clone(), normalized_value))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        if !extracted_parameters.is_empty() {
            for (expected_key, normalized_value) in extracted_parameters {
                args_object.insert(expected_key, normalized_value);
            }
            args_object.remove("parameters");
            changed = true;
        }
    }

    if hint
        .required_keys
        .iter()
        .all(|key| args_object.contains_key(key.as_str()))
    {
        return changed;
    }

    let expected_key_set = hint
        .expected_keys
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let unexpected_keys = args_object
        .keys()
        .filter(|key| !expected_key_set.contains(key.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if unexpected_keys.len() != 1 {
        return false;
    }

    let target_key = hint
        .required_keys
        .iter()
        .find(|key| !args_object.contains_key(key.as_str()))
        .cloned()
        .or_else(|| {
            if hint.expected_keys.len() == 1 && args_object.len() == 1 {
                hint.expected_keys.first().cloned()
            } else {
                None
            }
        });
    let Some(target_key) = target_key else {
        return false;
    };
    if args_object.contains_key(&target_key) {
        return false;
    }

    let source_key = &unexpected_keys[0];
    let Some(value) = args_object.remove(source_key) else {
        return false;
    };
    args_object.insert(target_key, value);
    true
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
    shadow_turns: &[std::sync::Arc<GeminiAssistantTurn>],
) -> HashMap<String, String> {
    let mut tool_name_by_id = HashMap::new();
    for turn in shadow_turns {
        merge_tool_names_from_shadow(turn, &mut tool_name_by_id);
    }
    tool_name_by_id
}

fn build_thought_signature_map_from_shadow_turns(
    shadow_turns: &[std::sync::Arc<GeminiAssistantTurn>],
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

fn extract_tool_call_meta(parts: &[Value]) -> Vec<GeminiToolCallMeta> {
    parts
        .iter()
        .filter_map(|part| {
            let function_call = part.get("functionCall")?;
            // Ensure every surfaced tool call carries a distinguishing id.
            // Gemini 2.x may omit `id` on parallel calls; synthesizing a
            // unique replacement prevents downstream merge/replay logic from
            // collapsing distinct calls onto a single empty-string key.
            let id = function_call
                .get("id")
                .and_then(|value| value.as_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(synthesize_tool_call_id);
            Some(GeminiToolCallMeta::new(
                Some(id),
                function_call
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or(""),
                function_call
                    .get("args")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
                part.get("thoughtSignature")
                    .or_else(|| part.get("thought_signature"))
                    .and_then(|value| value.as_str()),
            ))
        })
        .collect()
}

fn map_tool_choice(tool_choice: Option<&Value>) -> Result<Option<Value>, ProxyError> {
    let Some(tool_choice) = tool_choice else {
        return Ok(None);
    };

    match tool_choice {
        Value::String(choice) => Ok(match choice.as_str() {
            "auto" => Some(json!({
                "functionCallingConfig": { "mode": "AUTO" }
            })),
            "none" => Some(json!({
                "functionCallingConfig": { "mode": "NONE" }
            })),
            // PROV-26: string "any" behaves like the object form `{type:"any"}`.
            "any" => Some(json!({
                "functionCallingConfig": { "mode": "ANY" }
            })),
            other => {
                return Err(ProxyError::TransformError(format!(
                    "Unsupported Gemini tool_choice string: {other}"
                )));
            }
        }),
        Value::Object(object) => {
            let Some(choice_type) = object.get("type").and_then(|value| value.as_str()) else {
                return Ok(None);
            };

            let config = match choice_type {
                "auto" => json!({ "mode": "AUTO" }),
                "none" => json!({ "mode": "NONE" }),
                "any" => json!({ "mode": "ANY" }),
                "tool" => {
                    let name = object
                        .get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("");
                    json!({
                        "mode": "ANY",
                        "allowedFunctionNames": [name]
                    })
                }
                other => {
                    return Err(ProxyError::TransformError(format!(
                        "Unsupported Gemini tool_choice type: {other}"
                    )));
                }
            };

            Ok(Some(json!({ "functionCallingConfig": config })))
        }
        _ => Ok(None),
    }
}

/// Convert a Gemini `usageMetadata` object into an Anthropic-style `usage`
/// object: `ir::gemini::decode_usage` → `ir::anthropic::encode_usage`. Used by
/// both the streaming SSE converter and the non-streaming transform path so the
/// two emit identical shapes.
pub(crate) fn build_anthropic_usage(usage: Option<&Value>) -> Value {
    super::ir::anthropic::encode_usage(&super::ir::gemini::decode_usage(usage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thinking_body(model: &str, extra: Value) -> Value {
        let mut body = json!({
            "model": model,
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "hi"}]
        });
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    }

    #[test]
    fn test_thinking_enabled_maps_to_thinking_budget() {
        let body = thinking_body(
            "gemini-2.5-pro",
            json!({"thinking": {"type": "enabled", "budget_tokens": 8000}, "top_k": 40}),
        );
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        let cfg = &result["generationConfig"];
        assert_eq!(cfg["thinkingConfig"]["thinkingBudget"], 8000);
        assert_eq!(cfg["thinkingConfig"]["includeThoughts"], true);
        assert_eq!(cfg["topK"], 40);
    }

    #[test]
    fn test_thinking_adaptive_and_gemini_3_levels() {
        let body = thinking_body(
            "gemini-2.5-flash",
            json!({"thinking": {"type": "adaptive"}}),
        );
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        assert_eq!(
            result["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            -1
        );

        let body = thinking_body(
            "gemini-3-pro-preview",
            json!({"thinking": {"type": "adaptive"}, "output_config": {"effort": "low"}}),
        );
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        let tc = &result["generationConfig"]["thinkingConfig"];
        assert_eq!(tc["thinkingLevel"], "low");
        assert!(tc.get("thinkingBudget").is_none());
        assert_eq!(tc["includeThoughts"], true);
    }

    #[test]
    fn test_thinking_disabled_only_turns_off_where_supported() {
        let body = thinking_body(
            "gemini-2.5-flash",
            json!({"thinking": {"type": "disabled"}}),
        );
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        assert_eq!(
            result["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            0
        );

        let body = thinking_body("gemini-2.5-pro", json!({"thinking": {"type": "disabled"}}));
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        assert!(result["generationConfig"].get("thinkingConfig").is_none());

        let body = thinking_body("gemini-2.5-pro", json!({}));
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        assert!(result["generationConfig"].get("thinkingConfig").is_none());
    }

    #[test]
    fn test_gemini_to_anthropic_thought_part_becomes_thinking_block() {
        let body = json!({
            "responseId": "r1",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "content": {"parts": [
                    {"text": "reasoning here", "thought": true},
                    {"text": "Answer"}
                ]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 4, "candidatesTokenCount": 2, "thoughtsTokenCount": 6, "totalTokenCount": 12}
        });
        let result = gemini_to_anthropic(body).unwrap();
        assert_eq!(result["content"][0]["type"], "thinking");
        assert_eq!(result["content"][0]["thinking"], "reasoning here");
        assert_eq!(result["content"][1]["type"], "text");
        assert_eq!(result["content"][1]["text"], "Answer");
        assert_eq!(result["usage"]["output_tokens"], 8);
    }

    #[test]
    fn test_error_tool_result_maps_to_function_response_error() {
        let body = json!({
            "model": "gemini-2.5-pro",
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "call_1", "name": "read", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "call_1", "is_error": true, "content": "boom"}
                ]}
            ]
        });
        let result = anthropic_to_gemini_with_shadow(body, None, None, None).unwrap();
        let response = &result["contents"][1]["parts"][0]["functionResponse"]["response"];
        assert_eq!(response["error"], "boom");
        assert!(response.get("content").is_none());
    }

    #[test]
    fn test_map_tool_choice_string_any_maps_to_any_mode() {
        let config = map_tool_choice(Some(&json!("any"))).unwrap().unwrap();
        assert_eq!(config["functionCallingConfig"]["mode"], "ANY");
        let config = map_tool_choice(Some(&json!({"type": "any"})))
            .unwrap()
            .unwrap();
        assert_eq!(config["functionCallingConfig"]["mode"], "ANY");
    }

    #[test]
    fn anthropic_to_gemini_maps_system_and_messages() {
        let input = json!({
            "model": "gemini-2.5-pro",
            "max_tokens": 128,
            "system": "You are helpful.",
            "messages": [
                { "role": "user", "content": "Hello" }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        assert_eq!(
            result["systemInstruction"]["parts"][0]["text"],
            "You are helpful."
        );
        assert_eq!(result["contents"][0]["role"], "user");
        assert_eq!(result["contents"][0]["parts"][0]["text"], "Hello");
        assert_eq!(result["generationConfig"]["maxOutputTokens"], 128);
    }

    #[test]
    fn anthropic_to_gemini_merges_system_messages_into_system_instruction() {
        let input = json!({
            "model": "gemini-3-pro",
            "system": [{ "type": "text", "text": "Top level system." }],
            "messages": [
                { "role": "system", "content": "Message system." },
                {
                    "role": "system",
                    "content": [{ "type": "text", "text": "Block system." }]
                },
                { "role": "user", "content": "Hello" }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();

        assert_eq!(
            result["systemInstruction"]["parts"][0]["text"],
            "Top level system.\n\nMessage system.\n\nBlock system."
        );
        assert_eq!(result["contents"].as_array().unwrap().len(), 1);
        assert_eq!(result["contents"][0]["role"], "user");
        assert_eq!(result["contents"][0]["parts"][0]["text"], "Hello");
    }

    #[test]
    fn anthropic_to_gemini_maps_tools_and_tool_results() {
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_1", "name": "get_weather", "input": { "city": "Tokyo" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                    ]
                }
            ],
            "tools": [
                {
                    "name": "get_weather",
                    "description": "Weather lookup",
                    "input_schema": { "type": "object", "properties": { "city": { "type": "string" } } }
                }
            ],
            "tool_choice": { "type": "tool", "name": "get_weather" }
        });

        let result = anthropic_to_gemini(input).unwrap();
        assert_eq!(
            result["tools"][0]["functionDeclarations"][0]["name"],
            "get_weather"
        );
        assert!(result["tools"][0]["functionDeclarations"][0]
            .get("parameters")
            .is_some());
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "get_weather"
        );
        assert_eq!(
            result["contents"][1]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
        assert_eq!(
            result["toolConfig"]["functionCallingConfig"]["allowedFunctionNames"][0],
            "get_weather"
        );
    }

    #[test]
    fn anthropic_to_gemini_moves_mixed_tool_result_image_to_native_part() {
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_image",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_image",
                        "content": [
                            {"type": "text", "text": "caption"},
                            {
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": "image/png",
                                    "data": "GEMINI_TOOL_IMAGE_SENTINEL"
                                }
                            }
                        ]
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        let response = &parts[0]["functionResponse"]["response"]["content"];

        assert!(response.as_str().unwrap().contains("caption"));
        assert!(response
            .as_str()
            .unwrap()
            .contains("tool result media attached"));
        assert!(!response
            .as_str()
            .unwrap()
            .contains("GEMINI_TOOL_IMAGE_SENTINEL"));
        assert_eq!(
            parts[1]["text"],
            "[cc-switch: media output of tool call call_image]"
        );
        assert_eq!(parts[2]["inlineData"]["mimeType"], "image/png");
        assert_eq!(parts[2]["inlineData"]["data"], "GEMINI_TOOL_IMAGE_SENTINEL");
    }

    #[test]
    fn anthropic_to_gemini_clamps_json_string_residual_base64_before_serializing() {
        let residual_base64 = "A".repeat(20_000);
        let encoded = json!({
            "content": [
                {
                    "type": "image_url",
                    "image_url": {
                        "url": "data:image/png;base64,GEMINI_STRING_IMAGE_SENTINEL"
                    }
                },
                {"type": "video", "data": residual_base64}
            ]
        })
        .to_string();
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_string",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_string",
                        "content": encoded
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let serialized = result.to_string();

        assert!(serialized.contains("[cc-switch: omitted 20000 bytes]"));
        assert!(!serialized.contains(&"A".repeat(64)));
        assert_eq!(
            result["contents"][1]["parts"][2]["inlineData"]["data"],
            "GEMINI_STRING_IMAGE_SENTINEL"
        );
    }

    #[test]
    fn anthropic_to_gemini_keeps_remote_tool_image_in_legacy_response() {
        let remote_image = json!({
            "type": "image",
            "source": {
                "type": "url",
                "url": "https://example.com/tool-image.png"
            }
        });
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_remote",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_remote",
                        "content": [remote_image.clone()]
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();

        assert_eq!(parts.len(), 1);
        assert_eq!(
            parts[0]["functionResponse"]["response"]["content"][0],
            remote_image
        );
        assert!(!result.to_string().contains("fileData"));
        assert!(!result
            .to_string()
            .contains(TOOL_RESULT_MEDIA_ATTACHED_MARKER));
    }

    #[test]
    fn anthropic_to_gemini_does_not_strip_unconvertible_tool_data_url() {
        let malformed_image = json!({
            "type": "image_url",
            "image_url": {
                "url": "data:image/png,NOT_BASE64"
            }
        });
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_malformed",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_malformed",
                        "content": [malformed_image.clone()]
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();

        assert_eq!(parts.len(), 1);
        assert_eq!(
            parts[0]["functionResponse"]["response"]["content"][0],
            malformed_image
        );
        assert!(!result.to_string().contains("inlineData"));
        assert!(!result
            .to_string()
            .contains(TOOL_RESULT_MEDIA_ATTACHED_MARKER));
    }

    #[test]
    fn anthropic_to_gemini_does_not_embed_image_only_tool_result_as_json() {
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_image",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_image",
                        "content": [{
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": "image/webp",
                                "data": "IMAGE_ONLY_SENTINEL"
                            }
                        }]
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        let response = &parts[0]["functionResponse"]["response"]["content"];

        assert!(response.is_string());
        assert!(!response.as_str().unwrap().contains("IMAGE_ONLY_SENTINEL"));
        assert_eq!(parts[2]["inlineData"]["mimeType"], "image/webp");
        assert_eq!(parts[2]["inlineData"]["data"], "IMAGE_ONLY_SENTINEL");
    }

    #[test]
    fn anthropic_to_gemini_3_uses_multimodal_function_response_parts() {
        let input = json!({
            "model": "gemini-3-pro-preview",
            "messages": [
                {
                    "role": "assistant",
                    "content": [{
                        "type": "tool_use",
                        "id": "call_image",
                        "name": "inspect",
                        "input": {}
                    }]
                },
                {
                    "role": "user",
                    "content": [{
                        "type": "tool_result",
                        "tool_use_id": "call_image",
                        "content": [{
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": "image/jpeg",
                                "data": "GEMINI_3_IMAGE_SENTINEL"
                            }
                        }]
                    }]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        let function_response = &parts[0]["functionResponse"];

        assert_eq!(parts.len(), 1);
        assert_eq!(
            function_response["parts"][0]["inlineData"]["mimeType"],
            "image/jpeg"
        );
        assert_eq!(
            function_response["parts"][0]["inlineData"]["data"],
            "GEMINI_3_IMAGE_SENTINEL"
        );
        assert!(!function_response["response"]["content"]
            .as_str()
            .unwrap()
            .contains("GEMINI_3_IMAGE_SENTINEL"));
    }

    #[test]
    fn anthropic_to_gemini_resolves_tool_result_name_from_shadow_content() {
        let store = GeminiShadowStore::with_limits(8, 4);
        store.record_assistant_turn(
            "provider-a",
            "session-1",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": "call_1",
                        "name": "get_weather",
                        "args": { "city": "Tokyo" }
                    }
                }]
            }),
            vec![],
        );

        let input = json!({
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                    ]
                }
            ]
        });

        let result = anthropic_to_gemini_with_shadow(
            input,
            Some(&store),
            Some("provider-a"),
            Some("session-1"),
        )
        .unwrap();

        assert_eq!(
            result["contents"][0]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
    }

    #[test]
    fn anthropic_to_gemini_rejects_tool_result_without_resolvable_name() {
        let input = json!({
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_1", "content": "Sunny" }
                    ]
                }
            ]
        });

        let error = anthropic_to_gemini(input).unwrap_err();
        assert!(error
            .to_string()
            .contains("Unable to resolve Gemini functionResponse.name"));
    }

    #[test]
    fn anthropic_to_gemini_uses_parameters_json_schema_for_rich_tool_schema() {
        let input = json!({
            "tools": [
                {
                    "name": "search",
                    "description": "Search data",
                    "input_schema": {
                        "$schema": "https://json-schema.org/draft/2020-12/schema",
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" }
                        },
                        "required": ["query"],
                        "additionalProperties": false
                    }
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let declaration = &result["tools"][0]["functionDeclarations"][0];

        assert!(declaration.get("parameters").is_none());
        assert!(declaration.get("parametersJsonSchema").is_some());
        assert!(declaration["parametersJsonSchema"].get("$schema").is_none());
        assert_eq!(
            declaration["parametersJsonSchema"]["additionalProperties"],
            false
        );
    }

    #[test]
    fn gemini_to_anthropic_maps_text_and_usage() {
        let input = json!({
            "responseId": "resp_1",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{ "text": "Hello from Gemini" }]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 12,
                "totalTokenCount": 20,
                "cachedContentTokenCount": 3
            }
        });

        let result = gemini_to_anthropic(input).unwrap();
        assert_eq!(result["id"], "resp_1");
        assert_eq!(result["content"][0]["type"], "text");
        assert_eq!(result["content"][0]["text"], "Hello from Gemini");
        assert_eq!(result["stop_reason"], "end_turn");
        // input_tokens = promptTokenCount(12) - cachedContentTokenCount(3) = 9（fresh input）。
        // Gemini 的 promptTokenCount 含缓存命中，但 Anthropic 语义要求 input 不含 cache、
        // cache_read 单列；二者相加(9+3)=总输入 12。扣减避免本路径以 app_type=claude
        // 记账时把缓存 token 双重计费。
        assert_eq!(result["usage"]["input_tokens"], 9);
        assert_eq!(result["usage"]["output_tokens"], 8);
        assert_eq!(result["usage"]["cache_read_input_tokens"], 3);
    }

    #[test]
    fn gemini_to_anthropic_maps_function_calls_to_tool_use() {
        let input = json!({
            "responseId": "resp_2",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_1",
                            "name": "get_weather",
                            "args": { "city": "Tokyo" }
                        }
                    }]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 10,
                "totalTokenCount": 15
            }
        });

        let result = gemini_to_anthropic(input).unwrap();
        assert_eq!(result["content"][0]["type"], "tool_use");
        assert_eq!(result["content"][0]["id"], "call_1");
        assert_eq!(result["stop_reason"], "tool_use");
    }

    #[test]
    fn gemini_to_anthropic_rectifies_tool_args_from_schema_hints() {
        let input = json!({
            "responseId": "resp_2",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_1",
                            "name": "Skill",
                            "args": {
                                "name": "git-commit",
                                "parameters": {
                                    "args": ["详细分析内容 编写提交信息 分多次提交代码"]
                                }
                            }
                        }
                    }]
                }
            }]
        });
        let hints = extract_anthropic_tool_schema_hints(&json!({
            "tools": [{
                "name": "Skill",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "skill": { "type": "string" },
                        "args": { "type": "string" }
                    },
                    "required": ["skill"]
                }
            }]
        }));

        let result =
            gemini_to_anthropic_with_shadow_and_hints(input, None, None, None, Some(&hints))
                .unwrap();

        assert_eq!(result["content"][0]["input"]["skill"], "git-commit");
        assert_eq!(
            result["content"][0]["input"]["args"],
            "详细分析内容 编写提交信息 分多次提交代码"
        );
        assert!(result["content"][0]["input"].get("name").is_none());
        assert!(result["content"][0]["input"].get("parameters").is_none());
    }

    #[test]
    fn gemini_to_anthropic_preserves_legitimate_parameters_arg() {
        let input = json!({
            "responseId": "resp_params",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_1",
                            "name": "ConfigTool",
                            "args": {
                                "parameters": {
                                    "mode": "safe",
                                    "retries": 2
                                }
                            }
                        }
                    }]
                }
            }]
        });
        let hints = extract_anthropic_tool_schema_hints(&json!({
            "tools": [{
                "name": "ConfigTool",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "parameters": {
                            "type": "object",
                            "properties": {
                                "mode": { "type": "string" },
                                "retries": { "type": "integer" }
                            }
                        }
                    },
                    "required": ["parameters"]
                }
            }]
        }));

        let result =
            gemini_to_anthropic_with_shadow_and_hints(input, None, None, None, Some(&hints))
                .unwrap();

        assert_eq!(result["content"][0]["input"]["parameters"]["mode"], "safe");
        assert_eq!(result["content"][0]["input"]["parameters"]["retries"], 2);
    }

    #[test]
    fn gemini_to_anthropic_maps_blocked_prompt_to_refusal() {
        let input = json!({
            "responseId": "resp_3",
            "modelVersion": "gemini-2.5-flash",
            "promptFeedback": { "blockReason": "SAFETY" },
            "usageMetadata": {
                "promptTokenCount": 4,
                "totalTokenCount": 4
            }
        });

        let result = gemini_to_anthropic(input).unwrap();
        assert_eq!(result["stop_reason"], "refusal");
        assert_eq!(result["content"][0]["type"], "text");
        assert!(result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("SAFETY"));
    }

    #[test]
    fn shadow_replay_aligns_to_latest_turns_after_client_truncation() {
        let store = GeminiShadowStore::with_limits(8, 4);
        // Record 3 shadow turns (assistant messages 0, 1, 2)
        for i in 0..3 {
            store.record_assistant_turn(
                "prov",
                "sess",
                json!({
                    "parts": [{
                        "functionCall": {
                            "id": format!("call_{i}"),
                            "name": format!("tool_{i}"),
                            "args": {}
                        }
                    }]
                }),
                vec![],
            );
        }

        // Client truncates history: only sends assistant messages 1 and 2
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_1", "name": "tool_1", "input": {} }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_1", "content": "ok" }
                    ]
                },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_2", "name": "tool_2", "input": {} }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_2", "content": "ok" }
                    ]
                }
            ]
        });

        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();

        // Shadow turns[1] (tool_1) should align with first assistant message,
        // shadow turns[2] (tool_2) with the second — not turns[0] and turns[1].
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "tool_1"
        );
        assert_eq!(
            result["contents"][2]["parts"][0]["functionCall"]["name"],
            "tool_2"
        );
    }

    #[test]
    fn shadow_replay_matches_tool_use_turn_by_id_when_position_drifts() {
        let store = GeminiShadowStore::with_limits(8, 4);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": "call_1",
                        "name": "Bash",
                        "args": { "command": "ls -R" }
                    },
                    "thoughtSignature": "sig-tool-1"
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some("call_1"),
                "Bash",
                json!({ "command": "ls -R" }),
                Some("sig-tool-1"),
            )],
        );

        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        {
                            "type": "tool_use",
                            "id": "call_1",
                            "name": "default_api:Bash",
                            "input": { "command": "ls -R" }
                        }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_1", "content": "ok" }
                    ]
                },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "text", "text": "local-only assistant turn without Gemini shadow" }
                    ]
                }
            ]
        });

        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();

        // CCS-058: the client's own content is converted; the shadow only
        // contributes the signature recorded for this tool-call id.
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "default_api:Bash"
        );
        assert_eq!(
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-tool-1"
        );
        assert_eq!(
            result["contents"][2]["parts"],
            json!([{ "text": "local-only assistant turn without Gemini shadow" }])
        );
    }

    /// Regression for P1: two shadow turns whose suffix-normalized names
    /// collide (e.g. `server_a:search` / `server_b:search` both normalize to
    /// `search`). When the incoming assistant tool_use carries a valid,
    /// different id, exact-id matching must win over the normalized-name
    /// clause — otherwise replay picks the wrong shadow turn and later
    /// tool_result resolution mis-routes.
    #[test]
    fn shadow_replay_prefers_exact_id_match_over_normalized_name_collision() {
        let store = GeminiShadowStore::with_limits(8, 4);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": "call_a",
                        "name": "server_a:search",
                        "args": { "q": "alpha" }
                    },
                    "thoughtSignature": "sig-a"
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some("call_a"),
                "server_a:search",
                json!({ "q": "alpha" }),
                Some("sig-a"),
            )],
        );
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": "call_b",
                        "name": "server_b:search",
                        "args": { "q": "beta" }
                    },
                    "thoughtSignature": "sig-b"
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some("call_b"),
                "server_b:search",
                json!({ "q": "beta" }),
                Some("sig-b"),
            )],
        );

        // Two assistant turns: the first references call_b, the second
        // call_a. Positional fallback would align msg[0] to turn 0 (call_a)
        // and msg[1] to turn 1 (call_b) — both wrong. The old `||` chain
        // would also mis-match through the normalized "search" name.
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_b", "name": "server_b:search", "input": { "q": "beta" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_b", "content": "ok-b" }
                    ]
                },
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_a", "name": "server_a:search", "input": { "q": "alpha" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_a", "content": "ok-a" }
                    ]
                }
            ]
        });

        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();

        // msg[0] replays shadow turn 1 (server_b:search) because id=call_b.
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "server_b:search"
        );
        assert_eq!(
            result["contents"][0]["parts"][0]["thoughtSignature"],
            "sig-b"
        );
        // msg[2] replays shadow turn 0 (server_a:search) because id=call_a,
        // even though turn 1 was already consumed above.
        assert_eq!(
            result["contents"][2]["parts"][0]["functionCall"]["name"],
            "server_a:search"
        );
        assert_eq!(
            result["contents"][2]["parts"][0]["thoughtSignature"],
            "sig-a"
        );
    }

    /// CCS-058: a tool_use without a recorded id is converted from the
    /// client's content. A recorded turn that merely called a tool of the
    /// same name is a different call, so neither its args nor its
    /// thoughtSignature may be replayed. (Gemini responses without ids get
    /// synthesized ids, which the shadow store records, so a real client
    /// never sends an empty id for a call it got from this proxy.)
    #[test]
    fn shadow_replay_does_not_match_by_name_when_ids_absent() {
        let store = GeminiShadowStore::with_limits(8, 4);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "name": "lookup",
                        "args": {}
                    },
                    "thoughtSignature": "sig-lookup"
                }]
            }),
            vec![GeminiToolCallMeta::new(
                None::<&str>,
                "lookup",
                json!({}),
                Some("sig-lookup"),
            )],
        );

        // A trailing user text turn keeps the assistant turn well-formed
        // without feeding a tool_result back (which would require a real id).
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "", "name": "lookup", "input": {} }
                    ]
                },
                {
                    "role": "user",
                    "content": "ack"
                }
            ]
        });

        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();

        assert_eq!(
            result["contents"][0]["parts"],
            json!([{ "functionCall": { "name": "lookup", "args": {} } }])
        );
    }

    fn record_text_turn(store: &GeminiShadowStore, session: &str, text: &str, sig: Option<&str>) {
        let mut part = json!({ "text": text });
        if let Some(sig) = sig {
            part["thoughtSignature"] = json!(sig);
        }
        store.record_assistant_turn("prov", session, json!({ "parts": [part] }), vec![]);
    }

    /// CCS-058 (rewind/edit): three text turns are recorded, then the user
    /// edits the message after A0, so the request carries only A0. A0 must
    /// keep its own content, not be replaced by the newest recorded turn.
    #[test]
    fn shadow_replay_keeps_client_text_after_rewind() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "sess", "A0 answer", None);
        record_text_turn(&store, "sess", "A1 answer", None);
        record_text_turn(&store, "sess", "A2 answer", None);

        let input = json!({
            "messages": [
                { "role": "user", "content": "Q0" },
                { "role": "assistant", "content": [{ "type": "text", "text": "A0 answer" }] },
                { "role": "user", "content": "Q1 (edited)" }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert_eq!(result["contents"][1]["role"], "model");
        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "A0 answer" }])
        );

        // With signatures recorded, A0 gets its own signature, never A2's.
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "sess", "A0 answer", Some("sig-0"));
        record_text_turn(&store, "sess", "A1 answer", Some("sig-1"));
        record_text_turn(&store, "sess", "A2 answer", Some("sig-2"));
        let input = json!({
            "messages": [
                { "role": "user", "content": "Q0" },
                { "role": "assistant", "content": "A0 answer" },
                { "role": "user", "content": "Q1 (edited)" }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "A0 answer", "thoughtSignature": "sig-0" }])
        );
    }

    /// CCS-058 (interleaving): a subagent/side-call turn recorded between
    /// the main turns in the same session leaves the main messages intact.
    #[test]
    fn shadow_replay_ignores_interleaved_side_call_turns() {
        let store = GeminiShadowStore::with_limits(8, 8);
        record_text_turn(&store, "sess", "main answer 1", Some("sig-main-1"));
        record_text_turn(&store, "sess", "side-call summary", Some("sig-side"));
        record_text_turn(&store, "sess", "main answer 2", None);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({ "parts": [{
                "functionCall": { "id": "side_call", "name": "Read", "args": { "path": "/x" } },
                "thoughtSignature": "sig-side-tool"
            }] }),
            vec![GeminiToolCallMeta::new(
                Some("side_call"),
                "Read",
                json!({ "path": "/x" }),
                Some("sig-side-tool"),
            )],
        );

        let input = json!({
            "messages": [
                { "role": "user", "content": "Q1" },
                { "role": "assistant", "content": [{ "type": "text", "text": "main answer 1" }] },
                { "role": "user", "content": "Q2" },
                { "role": "assistant", "content": [{ "type": "text", "text": "main answer 2" }] },
                { "role": "user", "content": "Q3" }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert_eq!(
            result["contents"][1]["parts"],
            json!([{ "text": "main answer 1", "thoughtSignature": "sig-main-1" }])
        );
        assert_eq!(
            result["contents"][3]["parts"],
            json!([{ "text": "main answer 2" }])
        );
    }

    /// CCS-058: a tool_use whose id is not in the store is converted from
    /// the client's content even when a recorded turn called the same tool.
    #[test]
    fn shadow_replay_converts_unknown_tool_use_id_from_client_content() {
        let store = GeminiShadowStore::with_limits(8, 8);
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({ "parts": [{
                "functionCall": { "id": "call_other", "name": "Bash", "args": { "command": "rm -rf build" } },
                "thoughtSignature": "sig-other"
            }] }),
            vec![GeminiToolCallMeta::new(
                Some("call_other"),
                "Bash",
                json!({ "command": "rm -rf build" }),
                Some("sig-other"),
            )],
        );

        let input = json!({
            "messages": [
                { "role": "user", "content": "list files" },
                { "role": "assistant", "content": [
                    { "type": "text", "text": "Listing." },
                    { "type": "tool_use", "id": "call_mine", "name": "Bash", "input": { "command": "ls" } }
                ] },
                { "role": "user", "content": [
                    { "type": "tool_result", "tool_use_id": "call_mine", "content": "a.txt" }
                ] }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert_eq!(
            result["contents"][1]["parts"],
            json!([
                { "text": "Listing." },
                { "functionCall": { "id": "call_mine", "name": "Bash", "args": { "command": "ls" } } }
            ])
        );
    }

    /// CCS-058: without a session id (the handlers pass none for a
    /// generated one) no shadow turn is recorded.
    #[test]
    fn gemini_response_without_session_records_no_shadow_turn() {
        let store = GeminiShadowStore::with_limits(8, 8);
        let response = json!({
            "candidates": [{
                "finishReason": "STOP",
                "content": { "role": "model", "parts": [{ "text": "hi", "thoughtSignature": "sig" }] }
            }]
        });
        gemini_to_anthropic_with_shadow_and_hints(
            response.clone(),
            Some(&store),
            Some("prov"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(store.session_count(), 0);

        gemini_to_anthropic_with_shadow_and_hints(
            response,
            Some(&store),
            Some("prov"),
            Some("sess"),
            None,
        )
        .unwrap();
        assert!(store.get_session("prov", "sess").is_some());
    }

    /// Regression for P1: Gemini 2.x may return parallel calls without ids.
    /// Each Anthropic-visible tool_use must carry a unique id so the Claude
    /// Code client can map tool_result responses back correctly.
    #[test]
    fn gemini_to_anthropic_synthesizes_unique_ids_for_missing_functioncall_ids() {
        let input = json!({
            "responseId": "r1",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [
                        { "functionCall": { "name": "foo", "args": {} } },
                        { "functionCall": { "name": "foo", "args": { "k": 1 } } }
                    ]
                }
            }]
        });

        let result = gemini_to_anthropic(input).unwrap();
        let id0 = result["content"][0]["id"].as_str().unwrap();
        let id1 = result["content"][1]["id"].as_str().unwrap();
        assert!(is_synthesized_tool_call_id(id0));
        assert!(is_synthesized_tool_call_id(id1));
        assert_ne!(id0, id1, "synthesized ids must be unique per call");
    }

    /// Ensures the proxy does not leak synthesized ids back to Gemini when
    /// Claude Code replies with a tool_result: the id must be stripped from
    /// both `functionCall.id` and `functionResponse.id`.
    #[test]
    fn tool_result_with_synthesized_id_omits_id_in_gemini_request() {
        let synth = synthesize_tool_call_id();
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": &synth, "name": "get_weather", "input": { "city": "X" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": &synth, "content": "sunny" }
                    ]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        let fc = &result["contents"][0]["parts"][0]["functionCall"];
        assert!(
            fc.get("id").is_none(),
            "synthesized id must not leak upstream in functionCall"
        );
        assert_eq!(fc["name"], "get_weather");
        let fr = &result["contents"][1]["parts"][0]["functionResponse"];
        assert!(
            fr.get("id").is_none(),
            "synthesized id must not leak upstream in functionResponse"
        );
        assert_eq!(fr["name"], "get_weather");
    }

    /// Genuine Gemini-assigned ids must round-trip unchanged so that Gemini
    /// can correlate the tool result with its own prior functionCall entry.
    #[test]
    fn tool_result_with_genuine_gemini_id_round_trips() {
        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": "call_real_1", "name": "get_weather", "input": {} }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": "call_real_1", "content": "ok" }
                    ]
                }
            ]
        });

        let result = anthropic_to_gemini(input).unwrap();
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["id"],
            "call_real_1"
        );
        assert_eq!(
            result["contents"][1]["parts"][0]["functionResponse"]["id"],
            "call_real_1"
        );
    }

    /// Shadow replay must also strip synthesized ids when it reconstructs
    /// the assistant's `functionCall` parts from a previously recorded turn.
    #[test]
    fn shadow_replay_strips_synthesized_id_from_function_call() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let synth = synthesize_tool_call_id();
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": &synth,
                        "name": "get_weather",
                        "args": { "city": "Tokyo" }
                    }
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some(synth.clone()),
                "get_weather",
                json!({ "city": "Tokyo" }),
                None::<String>,
            )],
        );

        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        { "type": "tool_use", "id": &synth, "name": "get_weather", "input": { "city": "Tokyo" } }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": &synth, "content": "sunny" }
                    ]
                }
            ]
        });

        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        // The assistant message was replayed from shadow; its synthesized id
        // must be absent from the upstream functionCall representation.
        assert!(result["contents"][0]["parts"][0]["functionCall"]
            .get("id")
            .is_none());
        // And the tool_result round-trip must still resolve the name via the
        // shadow map even when the id is synthesized.
        assert_eq!(
            result["contents"][1]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
    }

    // ------------------------------------------------------------------
    // Non-streaming shadow id coherence regressions.
    //
    // When Gemini returns a `functionCall` without an id (common in 2.x
    // parallel calls) the proxy must synthesize a single id that is
    // consistent across:
    //   (a) the Anthropic `content[tool_use].id` sent to the client
    //   (b) `shadow_content.parts[].functionCall.id` recorded in shadow
    //   (c) `shadow_turn.tool_calls[].id` recorded in shadow
    // Previously the non-streaming path generated independent UUIDs in (a)
    // and (c), so the next round's `tool_result(tool_use_id=A)` would
    // fail to resolve through `tool_name_by_id` (populated from (c)).
    // ------------------------------------------------------------------

    /// The id surfaced to the Anthropic client must equal the id recorded
    /// in the shadow's `tool_calls` metadata and the shadow's serialized
    /// `functionCall.id`. All three are read back as the same string.
    #[test]
    fn non_stream_shadow_id_matches_client_visible_id() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let body = json!({
            "responseId": "r-coherence",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": { "name": "get_weather", "args": { "city": "Tokyo" } }
                    }]
                }
            }]
        });

        let response = gemini_to_anthropic_with_shadow_and_hints(
            body,
            Some(&store),
            Some("prov"),
            Some("sess"),
            None,
        )
        .unwrap();

        let client_id = response["content"][0]["id"].as_str().unwrap();
        assert!(
            is_synthesized_tool_call_id(client_id),
            "client-facing id must be synthesized for no-id Gemini responses"
        );

        let snapshot = store.get_session("prov", "sess").expect("shadow recorded");
        // (c) tool_calls metadata must agree with the client-visible id.
        let shadow_tool_call_id = snapshot.turns[0].tool_calls[0]
            .id
            .as_deref()
            .expect("tool_calls id populated");
        assert_eq!(
            shadow_tool_call_id, client_id,
            "shadow.tool_calls id must equal client-visible id"
        );
        // (b) assistant_content parts must agree too, so that
        // `merge_tool_names_from_parts` sees the same id on replay.
        let shadow_part_id = snapshot.turns[0].assistant_content["parts"][0]["functionCall"]["id"]
            .as_str()
            .expect("assistant_content functionCall id populated");
        assert_eq!(
            shadow_part_id, client_id,
            "shadow assistant_content functionCall.id must equal client-visible id"
        );
    }

    /// Scenario A: the client-side history was truncated so the next
    /// request only contains `[tool_result(tool_use_id=A)]` without a
    /// preceding assistant echo. The request must still resolve because
    /// `build_tool_name_map_from_shadow_turns` now surfaces the same id
    /// the client was given.
    #[test]
    fn non_stream_missing_id_scenario_a_truncated_history_resolves() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let turn1 = json!({
            "responseId": "r-truncated",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": { "name": "get_weather", "args": { "city": "Tokyo" } }
                    }]
                }
            }]
        });
        let anthropic_response = gemini_to_anthropic_with_shadow_and_hints(
            turn1,
            Some(&store),
            Some("prov"),
            Some("sess"),
            None,
        )
        .unwrap();
        let client_id = anthropic_response["content"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Turn 2 — client replays ONLY the tool_result. No assistant echo.
        let turn2_input = json!({
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": &client_id, "content": "sunny" }
                    ]
                }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(turn2_input, Some(&store), Some("prov"), Some("sess"))
                .expect("scenario A must resolve tool name through shadow");
        assert_eq!(
            result["contents"][0]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
    }

    /// Scenario B: the client replays the full history. The proxy picks
    /// the shadow-replay branch (not `convert_message_content_to_parts`),
    /// which strips the synthesized id from the outgoing `functionCall`.
    /// `tool_name_by_id` must still have been populated from the shadow
    /// so the following `tool_result(A)` resolves.
    #[test]
    fn non_stream_missing_id_scenario_b_full_history_replay_resolves() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let turn1 = json!({
            "responseId": "r-full",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": { "name": "get_weather", "args": { "city": "Tokyo" } }
                    }]
                }
            }]
        });
        let anthropic_response = gemini_to_anthropic_with_shadow_and_hints(
            turn1,
            Some(&store),
            Some("prov"),
            Some("sess"),
            None,
        )
        .unwrap();
        let client_id = anthropic_response["content"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Turn 2 — full history: assistant tool_use + tool_result.
        let turn2_input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        {
                            "type": "tool_use",
                            "id": &client_id,
                            "name": "get_weather",
                            "input": { "city": "Tokyo" }
                        }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": &client_id, "content": "sunny" }
                    ]
                }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(turn2_input, Some(&store), Some("prov"), Some("sess"))
                .expect("scenario B must resolve tool name through shadow replay");

        // Shadow-replay path: `functionCall.id` is stripped for the
        // assistant turn (the synthesized id must not leak upstream).
        assert!(
            result["contents"][0]["parts"][0]["functionCall"]
                .get("id")
                .is_none(),
            "synthesized id must not leak to Gemini in shadow replay"
        );
        assert_eq!(
            result["contents"][0]["parts"][0]["functionCall"]["name"],
            "get_weather"
        );
        // The tool_result round-trip resolves through the shadow map.
        assert_eq!(
            result["contents"][1]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
    }

    /// Regression: when Gemini returns an id, nothing is synthesized.
    /// The original id is round-tripped in both the Anthropic response
    /// and the shadow store, and it flows back to Gemini on the next
    /// functionResponse.
    #[test]
    fn non_stream_preserves_original_gemini_id_when_present() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let body = json!({
            "responseId": "r-preserve",
            "modelVersion": "gemini-2.5-pro",
            "candidates": [{
                "finishReason": "STOP",
                "content": {
                    "parts": [{
                        "functionCall": {
                            "id": "call_real_1",
                            "name": "get_weather",
                            "args": { "city": "Tokyo" }
                        }
                    }]
                }
            }]
        });

        let response = gemini_to_anthropic_with_shadow_and_hints(
            body,
            Some(&store),
            Some("prov"),
            Some("sess"),
            None,
        )
        .unwrap();
        assert_eq!(response["content"][0]["id"], "call_real_1");
        let snapshot = store.get_session("prov", "sess").unwrap();
        assert_eq!(
            snapshot.turns[0].tool_calls[0].id.as_deref(),
            Some("call_real_1")
        );
        assert_eq!(
            snapshot.turns[0].assistant_content["parts"][0]["functionCall"]["id"],
            "call_real_1"
        );
    }

    /// Defensive: if a shadow turn somehow carries a synthesized
    /// `functionCall.id` (e.g. recorded by this path), replaying it via
    /// `anthropic_to_gemini_with_shadow` must strip the id before sending
    /// upstream, so Gemini never sees the internal identifier.
    #[test]
    fn non_stream_synthesized_id_not_leaked_to_gemini_via_shadow_replay() {
        let store = GeminiShadowStore::with_limits(8, 4);
        let synth = synthesize_tool_call_id();
        store.record_assistant_turn(
            "prov",
            "sess",
            json!({
                "parts": [{
                    "functionCall": {
                        "id": &synth,
                        "name": "get_weather",
                        "args": { "city": "Tokyo" }
                    }
                }]
            }),
            vec![GeminiToolCallMeta::new(
                Some(synth.clone()),
                "get_weather",
                json!({ "city": "Tokyo" }),
                None::<String>,
            )],
        );

        let input = json!({
            "messages": [
                {
                    "role": "assistant",
                    "content": [
                        {
                            "type": "tool_use",
                            "id": &synth,
                            "name": "get_weather",
                            "input": { "city": "Tokyo" }
                        }
                    ]
                },
                {
                    "role": "user",
                    "content": [
                        { "type": "tool_result", "tool_use_id": &synth, "content": "sunny" }
                    ]
                }
            ]
        });
        let result =
            anthropic_to_gemini_with_shadow(input, Some(&store), Some("prov"), Some("sess"))
                .unwrap();
        assert!(
            result["contents"][0]["parts"][0]["functionCall"]
                .get("id")
                .is_none(),
            "shadow replay must strip synthesized functionCall.id"
        );
        assert!(
            result["contents"][1]["parts"][0]["functionResponse"]
                .get("id")
                .is_none(),
            "functionResponse.id must also be omitted for synthesized ids"
        );
    }

    /// PROV-11: with no shadow store at all (proxy restart / eviction), a
    /// Gemini tool turn replayed by the client keeps its `thoughtSignature`s and
    /// real `functionCall.id`s through the stateless envelope.
    #[test]
    fn thought_signatures_round_trip_without_shadow_store() {
        let gemini = json!({
            "responseId": "r1",
            "modelVersion": "gemini-3-pro",
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "Checking."},
                    {"functionCall": {"id": "fc_paris", "name": "get_weather", "args": {"city": "Paris"}},
                     "thoughtSignature": "sig-paris"},
                    {"functionCall": {"name": "get_weather", "args": {"city": "Rome"}},
                     "thoughtSignature": "sig-rome"},
                    {"functionCall": {"name": "noop", "args": {}}}
                ]},
                "finishReason": "STOP"
            }]
        });
        let anthropic = gemini_to_anthropic(gemini).unwrap();
        let content = anthropic["content"].as_array().unwrap();
        assert_eq!(content[1]["type"], "redacted_thinking");
        assert!(content[1]["data"]
            .as_str()
            .unwrap()
            .starts_with(super::super::ir::gemini::THOUGHT_ENVELOPE_PREFIX));
        let tool_ids: Vec<String> = content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| b["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(tool_ids[0], "fc_paris");

        let request = json!({
            "model": "gemini-3-pro",
            "messages": [
                {"role": "user", "content": "weather?"},
                {"role": "assistant", "content": anthropic["content"].clone()},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": tool_ids[0], "content": "sunny"},
                    {"type": "tool_result", "tool_use_id": tool_ids[1], "content": "rainy"},
                    {"type": "tool_result", "tool_use_id": tool_ids[2], "content": "ok"}
                ]}
            ]
        });
        let result = anthropic_to_gemini_with_shadow(request, None, None, None).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        let calls: Vec<&Value> = parts
            .iter()
            .filter(|p| p.get("functionCall").is_some())
            .collect();
        assert_eq!(
            calls.len(),
            3,
            "envelope must not become a Gemini part: {parts:?}"
        );
        assert_eq!(calls[0]["functionCall"]["id"], "fc_paris");
        assert_eq!(calls[0]["thoughtSignature"], "sig-paris");
        assert!(
            calls[1]["functionCall"].get("id").is_none(),
            "synthesized id leaked"
        );
        assert_eq!(calls[1]["thoughtSignature"], "sig-rome");
        assert!(calls[2].get("thoughtSignature").is_none());
    }

    /// PROV-15: images returned by a tool reach Gemini as inline media parts
    /// next to the functionResponse instead of base64 JSON text, and the
    /// error signal survives.
    #[test]
    fn tool_result_media_becomes_inline_parts() {
        let request = json!({
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "call_1", "name": "screenshot", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "call_1", "is_error": true, "content": [
                        {"type": "text", "text": "partial capture"},
                        {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "QUJD"}},
                        {"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}}
                    ]}
                ]}
            ]
        });
        let result = anthropic_to_gemini_with_shadow(request, None, None, None).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        // Upstream's tool-media path (878c26f31) replaces the lifted image with
        // a marker and, for models without multimodal functionResponse, labels
        // the media parts; PROV-15 adds the URL reference and keeps is_error.
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert_eq!(
            parts[0]["functionResponse"]["response"]["error"],
            format!(
                "partial capture\n{TOOL_RESULT_MEDIA_ATTACHED_MARKER}\n[image: https://example.com/a.png]"
            )
        );
        assert_eq!(
            parts[1]["text"],
            "[cc-switch: media output of tool call call_1]"
        );
        assert_eq!(parts[2]["inlineData"]["mimeType"], "image/jpeg");
        assert_eq!(parts[2]["inlineData"]["data"], "QUJD");
    }

    /// PROV-15: a base64 PDF a tool returned (not handled by the image-only
    /// tool-media path) becomes an inline part; the text stays in the response.
    #[test]
    fn tool_result_pdf_becomes_inline_part() {
        let request = json!({
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "tool_use", "id": "call_1", "name": "fetch", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "call_1", "content": [
                        {"type": "text", "text": "report"},
                        {"type": "document", "source": {"type": "base64",
                            "media_type": "application/pdf", "data": "UERG"}}
                    ]}
                ]}
            ]
        });
        let result = anthropic_to_gemini_with_shadow(request, None, None, None).unwrap();
        let parts = result["contents"][1]["parts"].as_array().unwrap();
        assert_eq!(
            parts[0]["functionResponse"]["response"]["content"],
            "report"
        );
        let pdf = parts
            .iter()
            .find(|part| part.get("inlineData").is_some())
            .expect("pdf part");
        assert_eq!(pdf["inlineData"]["mimeType"], "application/pdf");
        assert_eq!(pdf["inlineData"]["data"], "UERG");
        assert!(!result.to_string().contains("\"document\""));
    }

    #[test]
    fn thought_envelope_ignores_mismatched_tool_names() {
        let envelope = super::super::ir::gemini::encode_thought_envelope(&[
            super::super::ir::gemini::ThoughtSignature {
                ordinal: 0,
                name: "other".into(),
                signature: "sig".into(),
            },
        ])
        .unwrap();
        let request = json!({
            "messages": [
                {"role": "assistant", "content": [
                    {"type": "redacted_thinking", "data": envelope},
                    {"type": "tool_use", "id": "call_1", "name": "lookup", "input": {}}
                ]},
                {"role": "user", "content": "ack"}
            ]
        });
        let result = anthropic_to_gemini_with_shadow(request, None, None, None).unwrap();
        assert!(result["contents"][0]["parts"][0]
            .get("thoughtSignature")
            .is_none());
    }
}
